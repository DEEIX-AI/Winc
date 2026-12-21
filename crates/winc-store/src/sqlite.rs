//! Small, parameterized SQLite interface. No SQL contains user values.
#![allow(unsafe_code)] // SQLite's C interface is confined to this module.

use std::{
    ffi::{CStr, CString},
    path::Path,
    ptr,
};

use libsqlite3_sys as sql;

use crate::Error;

pub(crate) fn private_file(path: &Path) -> Result<(), Error> {
    let parent = path
        .parent()
        .ok_or_else(|| Error("Missing database directory".into()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|e| Error(format!("Cannot create storage directory: {e}")))?;
        let meta = std::fs::symlink_metadata(parent)
            .map_err(|e| Error(format!("Cannot inspect storage directory: {e}")))?;
        // SAFETY: geteuid has no arguments and cannot fail.
        let owner = unsafe { libc::geteuid() };
        if !meta.is_dir() || meta.mode() & 0o022 != 0 || meta.uid() != owner {
            return Err(Error(
                "Storage directory must be owned by the current user and not writable by others"
                    .into(),
            ));
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|e| Error(format!("Cannot open private database: {e}")))?;
        if !file.metadata().map_err(|e| Error(e.to_string()))?.is_file() {
            return Err(Error("Database is not a regular file".into()));
        }
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| Error(format!("Cannot restrict database permissions: {e}")))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(parent).map_err(|e| Error(e.to_string()))?;
        if std::fs::symlink_metadata(path).is_ok_and(|m| !m.is_file()) {
            return Err(Error("Database is not a regular file".into()));
        }
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(path)
            .map_err(|e| Error(format!("Cannot open private database: {e}")))?;
    }
    Ok(())
}

pub(crate) enum Value<'a> {
    Text(&'a str),
    Blob(&'a [u8]),
    Integer(i64),
}

pub(crate) enum Cell {
    Text(String),
    Blob(Vec<u8>),
    Integer(i64),
    Null,
}

impl Cell {
    pub(crate) fn text(&self) -> Result<&str, Error> {
        match self {
            Self::Text(v) => Ok(v),
            _ => Err(Error("Invalid text column".into())),
        }
    }
    pub(crate) fn blob(&self) -> Result<&[u8], Error> {
        match self {
            Self::Blob(v) => Ok(v),
            _ => Err(Error("Invalid blob column".into())),
        }
    }
    pub(crate) fn integer(&self) -> Result<i64, Error> {
        match self {
            Self::Integer(v) => Ok(*v),
            _ => Err(Error("Invalid integer column".into())),
        }
    }
}

pub(crate) struct Connection(*mut sql::sqlite3);

// This is Unix-only, so Windows extended path prefixes cannot occur.
#[cfg(unix)]
#[allow(clippy::disallowed_methods)]
fn canonical_parent(path: &Path) -> Option<std::path::PathBuf> {
    path.parent()?.canonicalize().ok()
}

impl Connection {
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        // NOFOLLOW also rejects symlinks in parent paths. Resolve platform
        // aliases such as macOS /var while retaining it on the database file.
        #[cfg(unix)]
        let resolved = canonical_parent(path)
            .zip(path.file_name())
            .map(|(parent, name)| parent.join(name))
            .ok_or_else(|| Error("Cannot resolve database directory".into()))?;
        #[cfg(unix)]
        let path = resolved.as_path();
        let path = CString::new(
            path.to_str()
                .ok_or_else(|| Error("Invalid database path".into()))?,
        )
        .map_err(|_| Error("Invalid database path".into()))?;
        let mut handle = ptr::null_mut();
        // SAFETY: SQLite receives a NUL-terminated path and a valid output pointer.
        let status = unsafe {
            sql::sqlite3_open_v2(
                path.as_ptr(),
                &mut handle,
                sql::SQLITE_OPEN_READWRITE | sql::SQLITE_OPEN_FULLMUTEX | sql::SQLITE_OPEN_NOFOLLOW,
                ptr::null(),
            )
        };
        let db = Self(handle);
        if status != sql::SQLITE_OK {
            return Err(db.error());
        }
        // SAFETY: A successful open returns a live SQLite connection.
        unsafe {
            sql::sqlite3_busy_timeout(handle, 5000);
        }
        db.query("PRAGMA trusted_schema = OFF", &[])?;
        db.query("PRAGMA secure_delete = ON", &[])?;
        Ok(db)
    }

    fn error(&self) -> Error {
        if self.0.is_null() {
            return Error("Cannot open database".into());
        }
        // SAFETY: The connection is live and SQLite owns the error string.
        let message = unsafe { CStr::from_ptr(sql::sqlite3_errmsg(self.0)) }.to_string_lossy();
        Error(format!("Database error: {message}"))
    }

    fn prepare(&self, query: &str, values: &[Value<'_>]) -> Result<Statement<'_>, Error> {
        let query = CString::new(query).map_err(|_| Error("Invalid query".into()))?;
        let mut stmt = ptr::null_mut();
        // SAFETY: The connection, query and output pointer remain valid for this call.
        if unsafe {
            sql::sqlite3_prepare_v2(self.0, query.as_ptr(), -1, &mut stmt, ptr::null_mut())
        } != sql::SQLITE_OK
        {
            return Err(self.error());
        }
        let statement = Statement { stmt, db: self };
        for (i, value) in values.iter().enumerate() {
            let i = (i + 1) as i32;
            let status = match value {
                // SAFETY: The statement is live and TRANSIENT copies the string.
                Value::Text(s) => unsafe {
                    sql::sqlite3_bind_text(
                        stmt,
                        i,
                        s.as_ptr().cast(),
                        i32::try_from(s.len()).map_err(|_| Error("Value too large".into()))?,
                        sql::SQLITE_TRANSIENT(),
                    )
                },
                // SAFETY: The statement is live and TRANSIENT copies the bytes.
                Value::Blob(b) => unsafe {
                    sql::sqlite3_bind_blob(
                        stmt,
                        i,
                        b.as_ptr().cast(),
                        i32::try_from(b.len()).map_err(|_| Error("Value too large".into()))?,
                        sql::SQLITE_TRANSIENT(),
                    )
                },
                // SAFETY: The statement is live and the integer is passed by value.
                Value::Integer(n) => unsafe { sql::sqlite3_bind_int64(stmt, i, *n) },
            };
            if status != sql::SQLITE_OK {
                return Err(self.error());
            }
        }
        Ok(statement)
    }

    pub(crate) fn execute(&self, query: &str, values: &[Value<'_>]) -> Result<usize, Error> {
        let stmt = self.prepare(query, values)?;
        // SAFETY: The prepared statement and connection are live.
        let status = unsafe { sql::sqlite3_step(stmt.stmt) };
        if status != sql::SQLITE_DONE {
            return Err(self.error());
        }
        // SAFETY: The connection is live and the statement has completed.
        Ok(unsafe { sql::sqlite3_changes(self.0) } as usize)
    }

    pub(crate) fn query(&self, query: &str, values: &[Value<'_>]) -> Result<Vec<Vec<Cell>>, Error> {
        let stmt = self.prepare(query, values)?;
        let mut rows = Vec::new();
        loop {
            // SAFETY: The prepared statement is live.
            match unsafe { sql::sqlite3_step(stmt.stmt) } {
                sql::SQLITE_DONE => return Ok(rows),
                sql::SQLITE_ROW => {
                    // SAFETY: The statement currently points to a row.
                    let count = unsafe { sql::sqlite3_column_count(stmt.stmt) };
                    let mut row = Vec::new();
                    for i in 0..count {
                        // SAFETY: The column index is within the current row.
                        let cell = match unsafe { sql::sqlite3_column_type(stmt.stmt, i) } {
                            kind @ (sql::SQLITE_TEXT | sql::SQLITE_BLOB) => {
                                // SAFETY: The column is text or a blob in the current row.
                                let ptr =
                                    unsafe { sql::sqlite3_column_blob(stmt.stmt, i) }.cast::<u8>();
                                // SAFETY: This reports the length of the current blob buffer.
                                let len =
                                    unsafe { sql::sqlite3_column_bytes(stmt.stmt, i) } as usize;
                                let bytes = if len == 0 {
                                    Vec::new()
                                } else if ptr.is_null() {
                                    return Err(self.error());
                                } else {
                                    // SAFETY: SQLite owns this non-null buffer until the next step.
                                    unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
                                };
                                if kind == sql::SQLITE_TEXT {
                                    Cell::Text(
                                        String::from_utf8(bytes)
                                            .map_err(|_| Error("Invalid database text".into()))?,
                                    )
                                } else {
                                    Cell::Blob(bytes)
                                }
                            }
                            sql::SQLITE_INTEGER => {
                                // SAFETY: The column is an integer in the current row.
                                Cell::Integer(unsafe { sql::sqlite3_column_int64(stmt.stmt, i) })
                            }
                            _ => Cell::Null,
                        };
                        row.push(cell);
                    }
                    rows.push(row);
                }
                _ => return Err(self.error()),
            }
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Statements borrow the connection and are finalized before it is dropped.
            unsafe {
                sql::sqlite3_close(self.0);
            }
        }
    }
}

struct Statement<'a> {
    stmt: *mut sql::sqlite3_stmt,
    db: &'a Connection,
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        let _ = self.db;
        // SAFETY: This statement is owned by self and is finalized exactly once.
        unsafe {
            sql::sqlite3_finalize(self.stmt);
        }
    }
}
