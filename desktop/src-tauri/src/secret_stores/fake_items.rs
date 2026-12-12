//! A fake system store for tests: named items in memory, which can be told
//! to refuse reads or writes the way a real Keychain or Credential Manager
//! can. No test in this crate reaches a real one.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use native_secrets::{NativeError, Operation, SecretBytes, SecretItems};
use zeroize::Zeroizing;

/// The status code a refused call reports (macOS `errSecInteractionNotAllowed`).
pub const REFUSED_CODE: i64 = -25308;

#[derive(Default)]
pub struct FakeItems {
    items: Mutex<HashMap<String, Vec<u8>>>,
    refuse_reads: AtomicBool,
    refuse_writes: AtomicBool,
    writes: AtomicUsize,
}

impl FakeItems {
    pub fn with(name: &str, value: &[u8]) -> Self {
        let fake = Self::default();
        fake.put(name, value);
        fake
    }

    /// Set an item behind the store's back (as another program could).
    pub fn put(&self, name: &str, value: &[u8]) {
        self.lock().insert(name.to_owned(), value.to_vec());
    }

    pub fn value(&self, name: &str) -> Option<Vec<u8>> {
        self.lock().get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.lock().keys().cloned().collect();
        names.sort_unstable();
        names
    }

    pub fn refuse_reads(&self) {
        self.refuse_reads.store(true, Ordering::SeqCst);
    }

    pub fn refuse_writes(&self) {
        self.refuse_writes.store(true, Ordering::SeqCst);
    }

    /// How many writes succeeded.
    pub fn writes(&self) -> usize {
        self.writes.load(Ordering::SeqCst)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn refused(op: Operation) -> NativeError {
    NativeError::System {
        store: "fake store",
        op,
        code: REFUSED_CODE,
    }
}

impl SecretItems for FakeItems {
    fn read(&self, name: &str) -> Result<Option<SecretBytes>, NativeError> {
        if self.refuse_reads.load(Ordering::SeqCst) {
            return Err(refused(Operation::Read));
        }
        Ok(self.value(name).map(Zeroizing::new))
    }

    fn write(&self, name: &str, value: &[u8]) -> Result<(), NativeError> {
        if self.refuse_writes.load(Ordering::SeqCst) {
            return Err(refused(Operation::Write));
        }
        self.put(name, value);
        self.writes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), NativeError> {
        if self.refuse_writes.load(Ordering::SeqCst) {
            return Err(refused(Operation::Remove));
        }
        self.lock().remove(name);
        Ok(())
    }
}
