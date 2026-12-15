//! The account page through the bridge, on the mock engine with the demo's
//! fake sign-in: each row to the engine and back, a photo picked, cropped
//! and served at `/avatar/…`, a new password, and "Sign in again"; no typed
//! password or token in any patch, reply or log line.

use alcedo_app::contract::{
    AccountDto, AccountPasswords, AccountSettingsChange, AccountSettingsDto, AuthBannerDto,
    FormSecret, Intent, MenuTarget, PatchKind,
};
use alcedo_app::mock_engine::{MockFixture, REFUSED_LOGIN_PASSWORD};
use alcedo_core::AccountId;
use image::{Rgba, RgbaImage};
use tauri::http::{StatusCode, header};

use super::sign_in::captured_log;
use super::{Running, base, start};

const PASSWORD: &str = "settings-pw-5d0e-never-shown";

fn account(app: &Running, email: &str) -> AccountId {
    app.fixture
        .accounts
        .iter()
        .find(|account| account.email == email)
        .expect("a demo account")
        .id
}

fn page_of(kind: &PatchKind) -> Option<AccountSettingsDto> {
    match kind {
        PatchKind::Preferences {
            preferences: Some(prefs),
        } => prefs.page.clone(),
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

fn account_in(kind: &PatchKind, id: AccountId) -> Option<AccountDto> {
    match kind {
        PatchKind::Accounts { accounts } => accounts.iter().find(|a| a.id == id).cloned(),
        _ => None,
    }
}

impl Running {
    /// "Account Settings…" on `account`'s heading; the page.
    pub(super) async fn open_account_page(&mut self, seen: &mut Vec<String>, id: AccountId) -> u32 {
        // The engine announces its accounts first.
        self.collect_until(seen, |kind| account_in(kind, id)).await;
        self.bridge
            .intent(Intent::OpenFolderMenu {
                target: MenuTarget::Account { account: id },
            })
            .await
            .unwrap();
        self.bridge
            .intent(Intent::RunAction {
                id: alcedo_app::folder_menu::FOLDER_ACCOUNT_SETTINGS.into(),
            })
            .await
            .unwrap();
        self.collect_until(seen, |kind| page_of(kind).map(|page| page.id))
            .await
    }

    async fn edit_page(&self, page: u32, change: AccountSettingsChange) {
        self.bridge
            .intent(Intent::EditAccountSettings { page, change })
            .await
            .unwrap();
    }

    async fn save_page(&self, seen: &mut Vec<String>, page: u32, passwords: AccountPasswords) {
        let reply = self
            .bridge
            .intent(Intent::SaveAccountSettings { page, passwords })
            .await;
        seen.push(format!("{reply:?}"));
        reply.unwrap();
    }
}

fn password(text: &str) -> AccountPasswords {
    AccountPasswords {
        password: Some(FormSecret::new(text)),
        smtp_password: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_row_reaches_the_engine_and_the_photo_is_served() {
    let log = captured_log();
    let mut app = start(MockFixture::standard(base()));
    let carol = account(&app, "carol@yahoo.com");
    let mut seen = Vec::new();
    let page = app.open_account_page(&mut seen, carol).await;

    // A photo: the dialog answers with a picture in a folder this test owns.
    let folder = tempfile::tempdir().unwrap();
    let picture = folder.path().join("me.png");
    RgbaImage::from_pixel(400, 300, Rgba([30, 120, 200, 255]))
        .save(&picture)
        .unwrap();
    app.recorded.lock().unwrap().offered_files = vec![picture];
    app.bridge
        .intent(Intent::PickAvatar { page })
        .await
        .unwrap();
    let pending: String = app
        .collect_until(&mut seen, |kind| {
            page_of(kind).and_then(|page| page.hero_chip.photo_url)
        })
        .await;
    assert_eq!(app.recorded.lock().unwrap().photo_picks, 1);
    assert!(pending.contains("/pending?v="), "{pending}");
    let served = app.fetch(&pending).await;
    assert_eq!(served.status(), StatusCode::OK);
    assert_eq!(served.headers()[header::CONTENT_TYPE], "image/png");
    let photo = image::load_from_memory(served.body()).unwrap();
    assert_eq!((photo.width(), photo.height()), (256, 256));

    app.edit_page(
        page,
        AccountSettingsChange::DisplayName {
            value: "Carol Home".into(),
        },
    )
    .await;
    app.edit_page(
        page,
        AccountSettingsChange::Accent {
            color: "#26a269".into(),
        },
    )
    .await;
    app.save_page(&mut seen, page, AccountPasswords::default())
        .await;
    let saved = app
        .collect_until(&mut seen, |kind| {
            account_in(kind, carol).filter(|a| a.label == "Carol Home")
        })
        .await;
    assert_eq!(saved.accent, "#26a269");
    let photo_url = saved.photo_url.expect("the saved photo's address");
    assert!(!photo_url.contains("/pending"));
    let served = app.fetch(&photo_url).await;
    assert_eq!(served.status(), StatusCode::OK);
    app.collect_until(&mut seen, |kind| {
        (toast_of(kind).as_deref() == Some("Account saved")).then_some(())
    })
    .await;

    // A password the mock server refuses: Carol must sign in again; a good
    // one clears it.
    app.edit_page(
        page,
        AccountSettingsChange::PasswordChanged { changed: true },
    )
    .await;
    app.save_page(&mut seen, page, password(REFUSED_LOGIN_PASSWORD))
        .await;
    app.collect_until(&mut seen, |kind| match kind {
        PatchKind::AuthRequired { notices } if notices.iter().any(|a| a.account == carol) => {
            Some(())
        }
        _ => None,
    })
    .await;
    app.edit_page(
        page,
        AccountSettingsChange::PasswordChanged { changed: true },
    )
    .await;
    app.save_page(&mut seen, page, password(PASSWORD)).await;
    app.collect_until(&mut seen, |kind| match kind {
        PatchKind::AuthRequired { notices } if !notices.iter().any(|a| a.account == carol) => {
            Some(())
        }
        _ => None,
    })
    .await;
    seen.push(serde_json::to_string(&app.settle().await).unwrap());

    let log = log.text();
    assert!(
        log.contains("account settings: saving"),
        "the capture caught the state's log:\n{log}"
    );
    assert!(!log.contains(PASSWORD), "a log line holds the password");
    for text in &seen {
        assert!(!text.contains(PASSWORD), "the webview was sent it: {text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_again_on_the_page_runs_the_fake_flow_and_saves_the_rows() {
    let mut app = start(MockFixture::standard(base()));
    let alice = account(&app, "alice@gmail.com");
    let mut seen = Vec::new();
    let page = app.open_account_page(&mut seen, alice).await;
    app.edit_page(
        page,
        AccountSettingsChange::DisplayName {
            value: "Alice Work".into(),
        },
    )
    .await;
    app.bridge
        .intent(Intent::SignInAgain { account: alice })
        .await
        .unwrap();
    let saved = app
        .collect_until(&mut seen, |kind| {
            account_in(kind, alice).filter(|a| a.label == "Alice Work")
        })
        .await;
    assert_eq!(saved.email, "alice@gmail.com");
    let recorded = app.recorded.lock().unwrap();
    assert!(
        recorded.sign_in_pages.is_empty(),
        "the demo opens no browser"
    );
    assert!(recorded.opened.is_empty());
}

fn banner_of(kind: &PatchKind) -> Option<Option<AuthBannerDto>> {
    match kind {
        PatchKind::AuthBanner { banner } => Some(banner.clone()),
        _ => None,
    }
}

/// The sign-in banner on the auth-required demo: its button signs Bob in
/// again through the fake flow (no browser), then opens Carol's page at the
/// password, whose Save clears the banner.
#[tokio::test(flavor = "multi_thread")]
async fn the_sign_in_banner_reconnects_both_accounts_through_the_fake_flow_and_the_page() {
    let mut app = start(MockFixture::auth_required(base()));
    let bob = account(&app, "bob@outlook.com");
    let carol = account(&app, "carol@yahoo.com");
    let mut seen = Vec::new();
    app.collect_until(&mut seen, |kind| {
        banner_of(kind)
            .flatten()
            .filter(|banner| banner.title.starts_with("Bob Outlook and Carol Yahoo"))
    })
    .await;

    app.bridge.intent(Intent::ReconnectAccount).await.unwrap();
    app.collect_until(&mut seen, |kind| match kind {
        PatchKind::AuthRequired { notices } if notices.iter().all(|n| n.account != bob) => Some(()),
        _ => None,
    })
    .await;
    let only_carol = app
        .collect_until(&mut seen, |kind| {
            banner_of(kind)
                .flatten()
                .filter(|banner| banner.title.starts_with("Carol Yahoo is"))
        })
        .await;
    let button = only_carol.button.expect("a button");
    assert_eq!(button.label, "Update password");

    app.bridge.intent(Intent::ReconnectAccount).await.unwrap();
    let page = app
        .collect_until(&mut seen, |kind| {
            page_of(kind).filter(|page| page.account == carol && page.sign_in_focus == 1)
        })
        .await;
    app.edit_page(
        page.id,
        AccountSettingsChange::PasswordChanged { changed: true },
    )
    .await;
    app.save_page(&mut seen, page.id, password(PASSWORD)).await;
    app.collect_until(&mut seen, |kind| banner_of(kind).filter(Option::is_none))
        .await;

    let recorded = app.recorded.lock().unwrap();
    assert!(
        recorded.sign_in_pages.is_empty(),
        "the demo opens no browser"
    );
    assert!(recorded.opened.is_empty());
    for text in &seen {
        assert!(!text.contains(PASSWORD), "the webview was sent it: {text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_that_is_not_one_says_so_and_is_not_served() {
    let mut app = start(MockFixture::standard(base()));
    let carol = account(&app, "carol@yahoo.com");
    let mut seen = Vec::new();
    let page = app.open_account_page(&mut seen, carol).await;
    let folder = tempfile::tempdir().unwrap();
    let fake = folder.path().join("me.png");
    std::fs::write(&fake, "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    app.recorded.lock().unwrap().offered_files = vec![fake];
    app.bridge
        .intent(Intent::PickAvatar { page })
        .await
        .unwrap();
    let toast = app.collect_until(&mut seen, toast_of).await;
    assert_eq!(toast, "Could not read image");
    let path = format!("/avatar/{}/pending", carol.0);
    let served = app.bridge.resource(path).await.unwrap();
    assert_eq!(served.status(), StatusCode::NOT_FOUND);
}
