//! Cross-OS OpenPGP check. Each OS's crypto back end (Nettle on Linux, CNG on
//! Windows, OpenSSL on macOS) writes one signed and encrypted message with the
//! committed TEST-ONLY keys; every OS must decrypt and verify every file listed in
//! `MADE_ON`. See `tests/fixtures/cross-os/README.md`.

use std::fs;
use std::path::PathBuf;

use alcedo_core::PgpSignatureState;
use alcedo_pgp::{ProtectRequest, SignKey, decrypt, protect_outbound};

const PASSPHRASE: &str = "alcedo-test";
const BODY_MARKER: &str = "alcedo cross-os fixture";

/// Back ends whose fixture file is committed. Add `"windows-cng"` and
/// `"macos-openssl"` in the same commit as their `.eml` file.
const MADE_ON: [&str; 1] = ["linux-nettle"];

const LABEL_HERE: &str = if cfg!(target_os = "linux") {
    "linux-nettle"
} else if cfg!(windows) {
    "windows-cng"
} else if cfg!(target_os = "macos") {
    "macos-openssl"
} else {
    "other"
};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cross-os")
}

fn fixture_name(label: &str) -> String {
    format!("{label}-signed-encrypted.eml")
}

fn read_key(name: &str) -> String {
    fs::read_to_string(fixture_dir().join(name)).unwrap_or_else(|e| panic!("read {name}: {e}"))
}

#[test]
fn every_listed_os_fixture_decrypts_and_verifies() {
    let alice_public = read_key("test-only-alice-public.asc");
    let bob_secret = read_key("test-only-bob-secret.asc");
    for label in MADE_ON {
        let name = fixture_name(label);
        let raw = fs::read(fixture_dir().join(&name))
            .unwrap_or_else(|e| panic!("{name} is listed in MADE_ON but cannot be read: {e}"));
        let decrypted = decrypt(
            &raw,
            &bob_secret,
            PASSPHRASE,
            std::slice::from_ref(&alice_public),
        )
        .unwrap_or_else(|e| panic!("{label}: decrypt failed: {e}"));
        let inner = String::from_utf8_lossy(&decrypted.inner_rfc822);
        assert!(inner.contains(BODY_MARKER), "{label}: wrong body");
        assert!(
            inner.contains(label),
            "{label}: body names another back end"
        );
        assert!(
            matches!(decrypted.status.signature, PgpSignatureState::Valid { .. }),
            "{label}: signature is {:?}",
            decrypted.status.signature
        );
    }
}

/// Writes this OS's fixture: signed by Alice, encrypted to Bob.
/// `ALCEDO_PGP_FIXTURE_OUT=<folder> cargo test -p alcedo-pgp -- --ignored write_cross_os_fixture`
#[test]
#[ignore = "writes a committed fixture; run by hand or CI, see the cross-os README"]
fn write_cross_os_fixture() {
    let out =
        PathBuf::from(std::env::var("ALCEDO_PGP_FIXTURE_OUT").expect("set ALCEDO_PGP_FIXTURE_OUT"));
    fs::create_dir_all(&out).unwrap();
    let inner = format!(
        "Content-Type: text/plain; charset=utf-8\r\n\r\n{BODY_MARKER} made on {LABEL_HERE}\r\n"
    );
    let protected = protect_outbound(ProtectRequest {
        inner_mime: inner.into_bytes(),
        sign: Some(SignKey {
            secret_armored: read_key("test-only-alice-secret.asc"),
            passphrase: PASSPHRASE.into(),
        }),
        encrypt_to: vec![read_key("test-only-bob-public.asc")],
    })
    .expect("sign and encrypt");
    let payload = protected.body_parts.encrypted_payload.expect("a payload");

    let mut eml = format!(
        "From: Alice (TEST ONLY) <alice@example.org>\r\nTo: Bob (TEST ONLY) <bob@example.org>\r\nSubject: Cross-OS fixture from {LABEL_HERE}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"alcedo-xos\"\r\n\r\n--alcedo-xos\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n--alcedo-xos\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    eml.extend_from_slice(&payload);
    eml.extend_from_slice(b"\r\n--alcedo-xos--\r\n");
    fs::write(out.join(fixture_name(LABEL_HERE)), eml).unwrap();
}
