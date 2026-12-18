//! The cross-OS fixtures (`crates/alcedo-pgp/tests/fixtures/cross-os/`) read
//! through the run-time loaded library: every committed message, from any
//! system's crypto back end, decrypts and verifies here. On Windows this runs
//! the CNG build of `alcedo_pgp_ffi.dll` (see that folder's README).
//!
//! Never `use alcedo_pgp_ffi` here (see `parity.rs`).

use std::fs;
use std::path::PathBuf;

use alcedo_core::PgpSignatureState;
use alcedo_pgp_shared::{PgpBackend, SharedPgp, library_info};

const PASSPHRASE: &str = "alcedo-test";
const BODY_MARKER: &str = "alcedo cross-os fixture";
const MESSAGE_SUFFIX: &str = "-signed-encrypted.eml";

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../alcedo-pgp/tests/fixtures/cross-os")
}

fn read_key(name: &str) -> String {
    fs::read_to_string(fixture_dir().join(name)).unwrap_or_else(|e| panic!("read {name}: {e}"))
}

/// Every committed message, by its back end's label (`linux-nettle`, …).
fn committed_messages() -> Vec<(String, Vec<u8>)> {
    let mut messages: Vec<(String, Vec<u8>)> = fs::read_dir(fixture_dir())
        .expect("the cross-os folder")
        .map(|entry| entry.expect("a folder entry").path())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?;
            let label = name.strip_suffix(MESSAGE_SUFFIX)?.to_owned();
            let raw = fs::read(&path).unwrap_or_else(|e| panic!("read {name}: {e}"));
            Some((label, raw))
        })
        .collect();
    messages.sort();
    messages
}

#[test]
fn every_committed_cross_os_message_decrypts_and_verifies_through_the_library() {
    let library = library_info().expect("the library loads");
    eprintln!("library: {}", library.path.display());
    let alice_public = read_key("test-only-alice-public.asc");
    let bob_secret = read_key("test-only-bob-secret.asc");
    let messages = committed_messages();
    assert!(
        messages.iter().any(|(label, _)| label == "linux-nettle"),
        "the Linux message is committed"
    );
    for (label, raw) in messages {
        let decrypted = SharedPgp::decrypt(
            &raw,
            &bob_secret,
            PASSPHRASE,
            std::slice::from_ref(&alice_public),
        )
        .unwrap_or_else(|e| panic!("{label}: decrypt failed: {e}"));
        let inner = String::from_utf8_lossy(&decrypted.inner_rfc822);
        assert!(inner.contains(BODY_MARKER), "{label}: wrong body");
        assert!(
            inner.contains(&label),
            "{label}: body names another back end"
        );
        assert!(
            matches!(decrypted.status.signature, PgpSignatureState::Valid { .. }),
            "{label}: signature is {:?}",
            decrypted.status.signature
        );
        eprintln!("{label}: decrypted and verified");
    }
}
