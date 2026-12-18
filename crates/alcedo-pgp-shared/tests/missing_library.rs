//! Without the library, OpenPGP is reported unavailable on every call, nothing
//! panics, and the reason is logged once. Its own test binary, because it sets
//! `ALCEDO_PGP_LIB` for the whole process before anything loads the library.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alcedo_core::PgpSignatureState;
use alcedo_pgp_shared::wire::LIBRARY_PATH_ENV;
use alcedo_pgp_shared::{PgpBackend, SharedPgp, library_info};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Counts the warnings it sees; nothing else.
struct WarningCounter(Arc<AtomicUsize>);

impl Subscriber for WarningCounter {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        if *event.metadata().level() == Level::WARN {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

fn assert_unavailable(text: &str) {
    assert!(
        text.contains("OpenPGP library unavailable") && text.contains("no-such-library"),
        "{text}"
    );
}

#[test]
fn a_missing_library_is_reported_unavailable_on_every_call_and_logged_once() {
    let missing = concat!(env!("CARGO_MANIFEST_DIR"), "/no-such-library");
    // SAFETY: the only test in this binary, run before anything reads the
    // environment or loads the library.
    unsafe { std::env::set_var(LIBRARY_PATH_ENV, missing) };

    let warnings = Arc::new(AtomicUsize::new(0));
    let counter = WarningCounter(warnings.clone());
    tracing::subscriber::with_default(counter, || {
        for _ in 0..3 {
            let err = SharedPgp::ensure_available().expect_err("no library");
            assert_unavailable(&err.to_string());
            let err = library_info().expect_err("no library");
            assert_unavailable(&err.to_string());
            let err = SharedPgp::parse_public("not a key").expect_err("no library");
            assert_unavailable(&err.to_string());
            // Infallible calls answer without a library too.
            match SharedPgp::verify(b"From: a@example.com\r\n\r\nhi\r\n", &[]).signature {
                PgpSignatureState::Invalid { reason } => assert_unavailable(&reason),
                other => panic!("expected an invalid signature, got {other:?}"),
            }
        }
    });
    assert_eq!(warnings.load(Ordering::SeqCst), 1, "logged once");
}
