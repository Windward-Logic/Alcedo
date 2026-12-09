//! One test that runs the whole OpenPGP path through the public API:
//! generate keys, sign, encrypt, decrypt, verify. CI runs it on every OS, so
//! each platform's crypto back end (Nettle, CNG, OpenSSL) is exercised the same way.

use alcedo_core::PgpSignatureState;
use alcedo_pgp::{ProtectRequest, SignKey, decrypt, generate, protect_outbound};

const PASSPHRASE: &str = "alcedo-test";

#[test]
fn round_trip_sign_encrypt_decrypt_verify() {
    let alice = generate("Alice", "alice@example.com", PASSPHRASE).expect("generate sender");
    let bob = generate("Bob", "bob@example.com", PASSPHRASE).expect("generate recipient");

    let protected = protect_outbound(ProtectRequest {
        inner_mime: b"Content-Type: text/plain; charset=utf-8\r\n\r\nround trip body\r\n".to_vec(),
        sign: Some(SignKey {
            secret_armored: alice.secret_armored.clone(),
            passphrase: PASSPHRASE.into(),
        }),
        encrypt_to: vec![bob.public_armored.clone()],
    })
    .expect("sign and encrypt");
    let payload = protected
        .body_parts
        .encrypted_payload
        .expect("an encrypted payload");

    let mut message = b"Content-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"enc\"\r\n\r\n--enc\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n--enc\r\nContent-Type: application/octet-stream\r\n\r\n".to_vec();
    message.extend_from_slice(&payload);
    message.extend_from_slice(b"\r\n--enc--\r\n");

    let decrypted = decrypt(
        &message,
        &bob.secret_armored,
        PASSPHRASE,
        std::slice::from_ref(&alice.public_armored),
    )
    .expect("decrypt");

    assert!(
        String::from_utf8_lossy(&decrypted.inner_rfc822).contains("round trip body"),
        "the decrypted message must hold the original body"
    );
    assert!(
        matches!(decrypted.status.signature, PgpSignatureState::Valid { .. }),
        "got {:?}",
        decrypted.status.signature
    );
}
