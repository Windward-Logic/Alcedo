//! The account page's OpenPGP group through the bridge, on the mock engine:
//! a typed passphrase (refused when the two differ, then taken), a key file
//! picked and read by Rust, export to the clipboard, remove. The passphrase
//! and the key file's text reach the engine and appear in no patch, reply,
//! snapshot or log line of any level.

use alcedo_app::contract::{AccountPgpDto, FormSecret, Intent, PatchKind, PgpAction, RemoveAnswer};
use alcedo_app::mock_engine::{MockFixture, MockRecord};
use alcedo_app::mock_extras::DEMO_PUBLIC_KEY_BLOCK;
use alcedo_core::AccountId;

use super::sign_in::captured_log;
use super::{Running, base, start};
use crate::platform::fakes::Call;

/// Test values only.
const PASSPHRASE: &str = "bridge-pgp-pass-7.3-test-only-a4e2";
const KEY_TEXT: &str = "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\nbridge-test-only-key-7.3-9b1f\n-----END PGP PRIVATE KEY BLOCK-----\n";

fn pgp_of(kind: &PatchKind) -> Option<AccountPgpDto> {
    match kind {
        PatchKind::Preferences {
            preferences: Some(prefs),
        } => prefs.page.as_ref()?.pgp.as_deref().cloned(),
        _ => None,
    }
}

fn toast_of(kind: &PatchKind) -> Option<String> {
    match kind {
        PatchKind::Preferences {
            preferences: Some(prefs),
        } => prefs.toast.as_ref().map(|toast| toast.text.clone()),
        _ => None,
    }
}

impl Running {
    async fn pgp(&self, seen: &mut Vec<String>, page: u32, action: PgpAction) {
        let reply = self.bridge.intent(Intent::Pgp { page, action }).await;
        seen.push(format!("{reply:?}"));
        reply.unwrap();
    }

    /// The group, once `found` accepts it.
    async fn pgp_until(
        &mut self,
        seen: &mut Vec<String>,
        found: impl Fn(&AccountPgpDto) -> bool,
    ) -> AccountPgpDto {
        self.collect_until(seen, |kind| pgp_of(kind).filter(|pgp| found(pgp)))
            .await
    }
}

fn carol(app: &Running) -> AccountId {
    app.fixture
        .accounts
        .iter()
        .find(|account| account.email == "carol@yahoo.com")
        .expect("a demo account")
        .id
}

#[tokio::test(flavor = "multi_thread")]
async fn the_passphrase_and_the_key_file_reach_the_engine_and_nothing_else() {
    let log = captured_log();
    let mut app = start(MockFixture::standard(base()));
    let carol = carol(&app);
    let mut seen = Vec::new();
    let page = app.open_account_page(&mut seen, carol).await;

    // Generate: two different passphrases keep the dialog, with Rust's reason.
    app.pgp(&mut seen, page, PgpAction::AskGenerate).await;
    let dialog = app
        .pgp_until(&mut seen, |pgp| pgp.dialog.is_some())
        .await
        .dialog
        .unwrap()
        .id;
    let generate = |confirm: &str| PgpAction::Generate {
        dialog,
        passphrase: FormSecret::new(PASSPHRASE),
        confirm: FormSecret::new(confirm),
    };
    app.pgp(&mut seen, page, generate("something else")).await;
    app.pgp_until(&mut seen, |pgp| {
        pgp.dialog.as_ref().is_some_and(|d| d.error.is_some())
    })
    .await;
    app.pgp(&mut seen, page, generate(PASSPHRASE)).await;
    app.pgp_until(&mut seen, |pgp| pgp.has_key && pgp.dialog.is_none())
        .await;

    // Export: the public key to the clipboard, GNOME's toast.
    app.pgp(&mut seen, page, PgpAction::Export).await;
    let said = app
        .collect_until(&mut seen, |kind| {
            toast_of(kind).filter(|text| text.starts_with("Public key copied"))
        })
        .await;
    assert!(said.contains("a1ce 00a1"), "{said}");
    assert!(
        app.calls_but_the_badge()
            .contains(&Call::Copied(DEMO_PUBLIC_KEY_BLOCK.to_string()))
    );

    // Remove, so the key file can be imported.
    app.pgp(&mut seen, page, PgpAction::AskRemove).await;
    let question = app
        .pgp_until(&mut seen, |pgp| pgp.remove_question.is_some())
        .await
        .remove_question
        .unwrap()
        .id;
    app.pgp(
        &mut seen,
        page,
        PgpAction::AnswerRemove {
            question,
            answer: RemoveAnswer::Remove,
        },
    )
    .await;
    app.pgp_until(&mut seen, |pgp| !pgp.has_key).await;

    // Import: the dialog answers with a key file in a folder this test owns;
    // Rust reads it.
    let folder = tempfile::tempdir().unwrap();
    let key_file = folder.path().join("test-only-secret.asc");
    std::fs::write(&key_file, KEY_TEXT).unwrap();
    app.recorded.lock().unwrap().offered_files = vec![key_file];
    app.pgp(&mut seen, page, PgpAction::PickKeyFile).await;
    let import = app
        .pgp_until(&mut seen, |pgp| pgp.dialog.is_some())
        .await
        .dialog
        .unwrap();
    assert_eq!(app.recorded.lock().unwrap().key_file_picks, 1);
    assert_eq!(import.title, "Import OpenPGP key");
    app.pgp(
        &mut seen,
        page,
        PgpAction::Import {
            dialog: import.id,
            passphrase: FormSecret::new(PASSPHRASE),
        },
    )
    .await;
    app.pgp_until(&mut seen, |pgp| pgp.has_key && pgp.dialog.is_none())
        .await;
    seen.push(serde_json::to_string(&app.bridge.app_ready().await.unwrap()).unwrap());

    let records = app.fixture.reader_demo.recorder.records();
    assert!(records.contains(&MockRecord::PgpGenerate { account: carol }));
    assert!(records.contains(&MockRecord::PgpImport {
        account: carol,
        encrypted: true
    }));
    seen.extend(
        app.calls_but_the_badge()
            .iter()
            .map(|call| format!("{call:?}")),
    );

    let log = log.text();
    assert!(
        log.contains("importing an OpenPGP key"),
        "the capture caught the state's log:\n{log}"
    );
    for text in seen.iter().chain([&log]) {
        assert!(!text.contains(PASSPHRASE), "a passphrase in: {text}");
        assert!(!text.contains("bridge-test-only-key"), "the key in: {text}");
        assert!(!text.contains("PRIVATE KEY"), "the key in: {text}");
    }
}
