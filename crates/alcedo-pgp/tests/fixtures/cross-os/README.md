# Cross-OS PGP fixtures: TEST-ONLY

Everything in this folder is throwaway test material. The keys have the passphrase
`alcedo-test`, no expiry, and the user IDs say "TEST ONLY". Never use them for real mail,
and never import them into a real keyring. The secret keys are committed on purpose.

Files:
- `test-only-alice-{public,secret}.asc`: the sender (signs).
- `test-only-bob-{public,secret}.asc`: the recipient (decrypts).
- `<label>-signed-encrypted.eml`: one message per OS crypto back end, signed by Alice and
  encrypted to Bob. Labels: `linux-nettle`, `windows-cng`, `macos-openssl`.

`tests/cross_os.rs` decrypts and verifies every label listed in its `MADE_ON` array, on
whatever OS runs the tests. A listed file that is missing fails the test. So once a Windows
file is committed, Linux checks it (and the other way round) on every run.

## Add or refresh your OS's file (by hand or in CI)

Run from the repository root, on that OS, with a clean checkout:

    # Linux (Nettle)
    ALCEDO_PGP_FIXTURE_OUT=crates/alcedo-pgp/tests/fixtures/cross-os \
      cargo test -p alcedo-pgp --test cross_os -- --ignored write_cross_os_fixture
    # Windows (CNG), PowerShell
    $env:ALCEDO_PGP_FIXTURE_OUT = "crates\alcedo-pgp\tests\fixtures\cross-os"
    cargo test -p alcedo-pgp --test cross_os -- --ignored write_cross_os_fixture
    # macOS (OpenSSL)
    ALCEDO_PGP_FIXTURE_OUT=crates/alcedo-pgp/tests/fixtures/cross-os \
      cargo test -p alcedo-pgp --test cross_os -- --ignored write_cross_os_fixture

This writes `windows-cng-signed-encrypted.eml` (or the macOS or Linux name) here. Then:

1. Add the label (`"windows-cng"` or `"macos-openssl"`) to `MADE_ON` in `tests/cross_os.rs`.
2. Run `cargo test -p alcedo-pgp` on that OS, then commit the `.eml` and the `MADE_ON` change.
3. Linux CI and the other OS now decrypt and verify it on their next run.

## Make new keys (rarely needed)

Use a scratch folder, not this one, then copy the four `.asc` files in:

    ALCEDO_PGP_FIXTURE_OUT=<scratch> \
      cargo test -p alcedo-pgp --lib -- --ignored make_cross_os_keys

New keys invalidate every committed `.eml`, so rewrite all of them on their OSes.
