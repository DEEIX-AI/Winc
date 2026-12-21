//! Local, authenticated encrypted records backed by SQLite.
//!
//! The caller supplies a key from a system credential store. Namespaces, record
//! IDs and revision numbers are public. Store sensitive metadata in the value.
//! Values are encrypted with AES-256-GCM using a fresh random nonce per write.
//! The namespace, ID and revision are authenticated with each value.

mod crypto;
mod sqlite;

use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crypto::Cipher;

/// A storage error. Error messages never include record contents or keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// A decrypted record. Its value is erased when dropped.
pub struct Record {
    /// Public identifier chosen by the caller.
    pub id: String,
    /// Revision to pass back when updating or deleting this record.
    pub revision: u64,
    /// Sensitive bytes owned by the caller.
    pub value: Zeroizing<Vec<u8>>,
}

/// An encrypted local database. Connections are short-lived and writes are
/// transactional, so separate windows and processes can use the same store.
pub struct Store {
    path: PathBuf,
    cipher: Cipher,
}

impl Store {
    /// Open or initialize a store. The key provider receives true when the
    /// database already has a key. Never create a replacement key in that case.
    /// The provider runs under a SQLite write lock during initialization.
    ///
    /// # Errors
    /// Returns an error if the directory, database, key or authentication is invalid.
    pub fn open(
        path: &Path,
        key_provider: impl FnOnce(bool) -> Result<[u8; 32], Error>,
    ) -> Result<Self, Error> {
        sqlite::private_file(path)?;
        let db = sqlite::Connection::open(path)?;
        db.execute("BEGIN IMMEDIATE", &[])?;
        db.execute("CREATE TABLE IF NOT EXISTS vault_meta (id INTEGER PRIMARY KEY CHECK (id = 1), verifier BLOB NOT NULL)", &[])?;
        db.execute("CREATE TABLE IF NOT EXISTS records (namespace TEXT NOT NULL, id TEXT NOT NULL, revision INTEGER NOT NULL, value BLOB NOT NULL, PRIMARY KEY (namespace, id))", &[])?;
        let verifier = db.query("SELECT verifier FROM vault_meta WHERE id = 1", &[])?;
        let initialized = !verifier.is_empty();
        if !initialized && !db.query("SELECT 1 FROM records LIMIT 1", &[])?.is_empty() {
            return Err(Error("The database has records but no key verifier".into()));
        }
        let key = Zeroizing::new(key_provider(initialized)?);
        let cipher = Cipher::new(&key)?;
        if initialized {
            let sealed = verifier[0][0].blob()?;
            if cipher.open(b"winc-store-v1", sealed)?.as_slice() != b"winc-store-v1" {
                return Err(Error("The database key is invalid".into()));
            }
        } else {
            let sealed = cipher.seal(b"winc-store-v1", b"winc-store-v1")?;
            db.execute(
                "INSERT INTO vault_meta (id, verifier) VALUES (1, ?1)",
                &[sqlite::Value::Blob(&sealed)],
            )?;
        }
        db.execute("COMMIT", &[])?;
        Ok(Self {
            path: path.to_owned(),
            cipher,
        })
    }

    /// Read a record from a namespace.
    ///
    /// # Errors
    /// Returns an error for database or authentication failures.
    pub fn get(&self, namespace: &str, id: &str) -> Result<Option<Record>, Error> {
        let db = sqlite::Connection::open(&self.path)?;
        let rows = db.query(
            "SELECT id, revision, value FROM records WHERE namespace = ?1 AND id = ?2",
            &[sqlite::Value::Text(namespace), sqlite::Value::Text(id)],
        )?;
        rows.into_iter()
            .next()
            .map(|row| self.decrypt_row(namespace, &row))
            .transpose()
    }

    /// Read all records in a namespace. Ordering is by public identifier.
    ///
    /// # Errors
    /// Returns an error if any record cannot be authenticated.
    pub fn list(&self, namespace: &str) -> Result<Vec<Record>, Error> {
        let db = sqlite::Connection::open(&self.path)?;
        let rows = db.query(
            "SELECT id, revision, value FROM records WHERE namespace = ?1 ORDER BY id",
            &[sqlite::Value::Text(namespace)],
        )?;
        rows.iter()
            .map(|row| self.decrypt_row(namespace, row))
            .collect()
    }

    fn decrypt_row(&self, namespace: &str, row: &[sqlite::Cell]) -> Result<Record, Error> {
        let id = row[0].text()?.to_owned();
        let revision = u64::try_from(row[1].integer()?)
            .map_err(|_| Error("Invalid record revision".into()))?;
        let value = self
            .cipher
            .open(&crypto::aad(namespace, &id, revision), row[2].blob()?)?;
        Ok(Record {
            id,
            revision,
            value,
        })
    }

    /// Create a record with None, or update a record with its current revision.
    /// Returns the new revision. Concurrent modifications fail without overwriting.
    ///
    /// # Errors
    /// Returns an error if the revision is stale or the write fails.
    pub fn put(
        &self,
        namespace: &str,
        id: &str,
        expected: Option<u64>,
        value: &[u8],
    ) -> Result<u64, Error> {
        let revision = expected
            .unwrap_or(0)
            .checked_add(1)
            .filter(|r| *r <= i64::MAX as u64)
            .ok_or_else(|| Error("Record revision overflow".into()))?;
        let sealed = self
            .cipher
            .seal(&crypto::aad(namespace, id, revision), value)?;
        let db = sqlite::Connection::open(&self.path)?;
        let changed = match expected {
            None => db.execute("INSERT OR IGNORE INTO records (namespace, id, revision, value) VALUES (?1, ?2, ?3, ?4)", &[
                sqlite::Value::Text(namespace), sqlite::Value::Text(id),
                sqlite::Value::Integer(revision as i64), sqlite::Value::Blob(&sealed),
            ])?,
            Some(previous) => {
                let previous = i64::try_from(previous).map_err(|_| Error("Invalid record revision".into()))?;
                db.execute("UPDATE records SET revision = ?3, value = ?4 WHERE namespace = ?1 AND id = ?2 AND revision = ?5", &[
                    sqlite::Value::Text(namespace), sqlite::Value::Text(id),
                    sqlite::Value::Integer(revision as i64), sqlite::Value::Blob(&sealed),
                    sqlite::Value::Integer(previous),
                ])?
            }
        };
        if changed != 1 {
            return Err(Error("The record was changed in another window".into()));
        }
        Ok(revision)
    }

    /// Delete a record only if its revision still matches.
    ///
    /// # Errors
    /// Returns an error if the record changed or the deletion failed.
    pub fn delete(&self, namespace: &str, id: &str, revision: u64) -> Result<(), Error> {
        let revision =
            i64::try_from(revision).map_err(|_| Error("Invalid record revision".into()))?;
        let db = sqlite::Connection::open(&self.path)?;
        if db.execute(
            "DELETE FROM records WHERE namespace = ?1 AND id = ?2 AND revision = ?3",
            &[
                sqlite::Value::Text(namespace),
                sqlite::Value::Text(id),
                sqlite::Value::Integer(revision),
            ],
        )? != 1
        {
            return Err(Error("The record was changed in another window".into()));
        }
        Ok(())
    }
}

/// Generate a cryptographically random 128-bit public record identifier.
///
/// # Errors
/// Returns an error if the operating system random source fails.
pub fn random_id() -> Result<String, Error> {
    Ok(crypto::random::<16>()?
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Generate a new encryption key for storage in the system credential store.
///
/// # Errors
/// Returns an error if the operating system random source fails.
pub fn random_key() -> Result<[u8; 32], Error> {
    crypto::random()
}

#[cfg(test)]
mod tests;
