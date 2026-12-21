use super::*;

struct TestStore(PathBuf);

impl TestStore {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("winc-store-test-{}", random_id().unwrap()));
        Self(dir.join("vault.sqlite3"))
    }

    fn open(&self) -> Store {
        Store::open(&self.0, |_| Ok([42; 32])).unwrap()
    }
}

impl Drop for TestStore {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

#[test]
fn encrypted_records_round_trip_and_are_shared() {
    let temp = TestStore::new();
    let first = temp.open();
    let revision = first
        .put("ai", "opaque-id", None, b"private conversation")
        .unwrap();
    let second = temp.open();
    let record = second.get("ai", "opaque-id").unwrap().unwrap();
    assert_eq!(record.value.as_slice(), b"private conversation");
    assert_eq!(record.revision, revision);
    assert_eq!(second.list("other").unwrap().len(), 0);
    assert!(first.put("ai", "opaque-id", None, b"duplicate").is_err());
    let next = second
        .put("ai", "opaque-id", Some(revision), b"updated")
        .unwrap();
    assert!(
        first
            .put("ai", "opaque-id", Some(revision), b"stale")
            .is_err()
    );
    assert!(first.delete("ai", "opaque-id", revision).is_err());
    first.delete("ai", "opaque-id", next).unwrap();
    assert!(second.get("ai", "opaque-id").unwrap().is_none());
    let bytes = std::fs::read(&temp.0).unwrap();
    assert!(
        !bytes
            .windows(b"private conversation".len())
            .any(|w| w == b"private conversation")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&temp.0).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn wrong_keys_and_tampering_are_rejected() {
    let temp = TestStore::new();
    let store = temp.open();
    store.put("ai", "one", None, b"secret").unwrap();
    assert!(
        Store::open(&temp.0, |initialized| {
            assert!(initialized);
            Ok([7; 32])
        })
        .is_err()
    );
    let db = sqlite::Connection::open(&temp.0).unwrap();
    db.execute("UPDATE records SET id = 'two' WHERE id = 'one'", &[])
        .unwrap();
    assert!(store.get("ai", "two").is_err());
    assert!(store.list("ai").is_err());
}

#[test]
fn unavailable_key_never_initializes_a_store() {
    let temp = TestStore::new();
    assert!(Store::open(&temp.0, |_| Err(Error("locked".into()))).is_err());
    let store = temp.open();
    store.put("ai", "one", None, b"value").unwrap();
    assert!(
        Store::open(&temp.0, |initialized| {
            assert!(initialized);
            Err(Error("locked".into()))
        })
        .is_err()
    );
    assert_eq!(
        store.get("ai", "one").unwrap().unwrap().value.as_slice(),
        b"value"
    );
}
