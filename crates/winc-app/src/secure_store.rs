//! Application access to the shared encrypted local store.

use std::path::Path;
use std::sync::Mutex;

use sha2::{Digest, Sha256};
use winc_store::{Error, Store};
use zeroize::Zeroizing;

use crate::credentials;

// Serialize key creation in this process as well as the database's write lock.
static INITIALIZE: Mutex<()> = Mutex::new(());

/// Open the local store beside the application state. No key is written to disk
/// outside the operating system's credential store.
pub(crate) fn open(state_path: &Path) -> Result<Store, Error> {
    let directory = state_path
        .parent()
        .ok_or_else(|| Error("Missing state directory".into()))?;
    let path = directory.join("storage").join("vault.sqlite3");
    let name = format!("{:x}", Sha256::digest(path.to_string_lossy().as_bytes()));
    let _lock = INITIALIZE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Store::open(&path, |initialized| {
        if let Some(key) = credentials::find_store_key(&name).map(Zeroizing::new) {
            return decode_key(&key).ok_or_else(|| Error("Invalid local storage key".into()));
        }
        if initialized {
            return Err(Error("The local storage key is unavailable".into()));
        }
        let key = Zeroizing::new(winc_store::random_key()?);
        let mut encoded = Zeroizing::new(String::with_capacity(64));
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in key.iter().copied() {
            encoded.push(HEX[(byte >> 4) as usize] as char);
            encoded.push(HEX[(byte & 15) as usize] as char);
        }
        if !credentials::save_store_key(&name, &encoded) {
            return Err(Error("The system credential store is unavailable".into()));
        }
        // Confirm the entry before committing the database verifier.
        if credentials::find_store_key(&name)
            .map(Zeroizing::new)
            .as_deref()
            .map(String::as_str)
            != Some(encoded.as_str())
        {
            return Err(Error(
                "The system credential store could not be verified".into(),
            ));
        }
        Ok(*key)
    })
}

fn decode_key(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut key = [0; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_same_store_with_the_system_key_provider() {
        let dir = std::env::temp_dir().join(format!(
            "winc-vault-test-{}",
            winc_store::random_id().unwrap()
        ));
        let path = dir.join("state.json");
        let store = open(&path).unwrap();
        store.put("test", "record", None, b"private").unwrap();
        let other = open(&path).unwrap();
        assert_eq!(
            other
                .get("test", "record")
                .unwrap()
                .unwrap()
                .value
                .as_slice(),
            b"private"
        );
        drop((store, other));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_invalid_key_encodings() {
        assert!(decode_key("short").is_none());
        assert!(decode_key(&"z".repeat(64)).is_none());
        assert_eq!(decode_key(&"2a".repeat(32)), Some([42; 32]));
    }
}
