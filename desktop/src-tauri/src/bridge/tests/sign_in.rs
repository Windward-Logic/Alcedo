//! Browser sign-in through the bridge: the demo's fake flow and test flows in,
//! the mock engine and the fake host out. No test here can reach a provider or
//! open a browser: the flows are fakes and the host only records.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use alcedo_app::contract::{
    Intent, PatchKind, SignInDto, SignInPlace, SignInProvider, SignInStateDto, Snapshot,
};
use alcedo_app::mock_engine::MockFixture;
use alcedo_app::state::SignInFailure;
use alcedo_core::{AccountId, AuthMethod, OAuthProvider, OAuthTokens};
use alcedo_oauth::OpenAuthUrl;
use alcedo_oauth::flow::BoxFuture;
use tokio::sync::oneshot;

use super::{Running, WAIT, base, start_with_sign_in};
use crate::sign_in::{
    FAKE_ACCESS_TOKEN, FAKE_REFRESH_TOKEN, FakeSignIn, REFUSED_SIGN_IN_EMAIL, SignInBackend,
    SignInSetup, WAITING_SIGN_IN_EMAIL,
};

const NEW_ADDRESS: &str = "sam@company.example";

fn demo() -> SignInSetup {
    SignInSetup {
        backend: Arc::new(FakeSignIn::default()),
        opens_browser: false,
    }
}

fn cancel_add_account() -> Intent {
    Intent::CancelSignIn {
        place: SignInPlace::AddAccount,
    }
}

fn sign_in(email: &str) -> Intent {
    Intent::SignIn {
        provider: SignInProvider::Microsoft,
        email: email.into(),
        name: "Sam at Work".into(),
    }
}

impl Running {
    /// The sign-in progress patches up to the first whose first place's
    /// sign-in `found` accepts (these tests use one place at a time, but
    /// for the two-place one).
    pub(super) async fn wait_for_sign_in(
        &mut self,
        found: impl Fn(&Option<SignInDto>) -> bool,
    ) -> Option<SignInDto> {
        self.wait_for(|kind| match kind {
            PatchKind::SignInProgress { sign_ins } => {
                let shown = sign_ins.first().cloned();
                found(&shown).then_some(shown)
            }
            _ => None,
        })
        .await
    }

    async fn wait_for_ended(&mut self) -> SignInStateDto {
        let ended = self
            .wait_for_sign_in(|shown| {
                shown
                    .as_ref()
                    .is_some_and(|shown| shown.state != SignInStateDto::WaitingForBrowser)
            })
            .await;
        ended.expect("a sign-in on screen").state
    }

    /// Wait until every request sent before this call was handled.
    pub(super) async fn settle(&self) -> Snapshot {
        self.bridge.app_ready().await.unwrap()
    }
}

fn has_account(kind: &PatchKind, email: &str) -> bool {
    matches!(kind, PatchKind::Accounts { accounts } if accounts.iter().any(|a| a.email == email))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_demo_sign_in_adds_the_account_with_the_name_typed() {
    let mut app = start_with_sign_in(MockFixture::standard(base()), demo());
    app.bridge.intent(sign_in(NEW_ADDRESS)).await.unwrap();

    let waiting = app.wait_for_sign_in(Option::is_some).await.unwrap();
    assert_eq!(waiting.state, SignInStateDto::WaitingForBrowser);
    assert_eq!(waiting.account, None);
    assert_eq!(app.wait_for_ended().await, SignInStateDto::SignedIn);
    let accounts = app
        .wait_for(|kind| match kind {
            PatchKind::Accounts { accounts } if has_account(kind, NEW_ADDRESS) => {
                Some(accounts.clone())
            }
            _ => None,
        })
        .await;
    let added = accounts.iter().find(|a| a.email == NEW_ADDRESS).unwrap();
    assert_eq!(added.label, "Sam at Work");
    assert!(app.recorded.lock().unwrap().sign_in_pages.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_sign_in_says_why_and_adds_nothing() {
    let mut app = start_with_sign_in(MockFixture::standard(base()), demo());
    app.bridge
        .intent(sign_in(REFUSED_SIGN_IN_EMAIL))
        .await
        .unwrap();

    let ended = app.wait_for_ended().await;
    assert_eq!(
        ended,
        SignInStateDto::Failed {
            message: "auth: oauth error: access_denied".into()
        }
    );
    let snapshot = app.settle().await;
    assert!(
        snapshot
            .accounts
            .iter()
            .all(|a| a.email != REFUSED_SIGN_IN_EMAIL)
    );
    let shown: Vec<SignInStateDto> = snapshot.sign_ins.into_iter().map(|s| s.state).collect();
    assert_eq!(shown, [ended]);
}

/// A flow that waits for the browser and says when it is dropped (when its
/// task is stopped, a real flow's listener closes the same way).
pub(super) struct WatchedWait {
    pub(super) dropped: Arc<AtomicBool>,
}

struct SetOnDrop(Arc<AtomicBool>);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl SignInBackend for WatchedWait {
    fn sign_in(
        &self,
        _provider: OAuthProvider,
        _email: &str,
        _open_page: OpenAuthUrl,
    ) -> BoxFuture<'static, Result<OAuthTokens, SignInFailure>> {
        let guard = SetOnDrop(self.dropped.clone());
        Box::pin(async move {
            let _guard = guard;
            std::future::pending().await
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_stops_the_flow_and_clears_the_screen() {
    let dropped = Arc::new(AtomicBool::new(false));
    let setup = SignInSetup {
        backend: Arc::new(WatchedWait {
            dropped: dropped.clone(),
        }),
        opens_browser: false,
    };
    let mut app = start_with_sign_in(MockFixture::standard(base()), setup);
    app.bridge.intent(sign_in(NEW_ADDRESS)).await.unwrap();
    app.wait_for_sign_in(Option::is_some).await;
    assert!(!dropped.load(Ordering::SeqCst));

    app.bridge.intent(cancel_add_account()).await.unwrap();
    assert_eq!(app.wait_for_sign_in(Option::is_none).await, None);
    wait_until_dropped(&dropped).await;
    assert!(app.settle().await.sign_ins.is_empty());
}

/// Wait until the flow's task let go of it (a real flow's listener closes).
pub(super) async fn wait_until_dropped(dropped: &AtomicBool) {
    tokio::time::timeout(WAIT, async {
        while !dropped.load(Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the flow was dropped");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_demos_waiting_address_waits_until_cancelled_then_another_may_start() {
    let mut app = start_with_sign_in(MockFixture::standard(base()), demo());
    app.bridge
        .intent(sign_in(WAITING_SIGN_IN_EMAIL))
        .await
        .unwrap();
    app.wait_for_sign_in(Option::is_some).await;

    // GNOME's rule: a second sign-in in the same place is not started; here
    // the main window says why.
    app.bridge.intent(sign_in(NEW_ADDRESS)).await.unwrap();
    let snapshot = app.settle().await;
    assert!(
        snapshot
            .toasts
            .iter()
            .any(|toast| toast.text == "A browser sign-in is already running")
    );
    let [shown] = snapshot.sign_ins.as_slice() else {
        panic!("one sign-in on screen: {:?}", snapshot.sign_ins);
    };
    assert_eq!(shown.state, SignInStateDto::WaitingForBrowser);

    app.bridge.intent(cancel_add_account()).await.unwrap();
    app.wait_for_sign_in(Option::is_none).await;
    app.bridge.intent(sign_in(NEW_ADDRESS)).await.unwrap();
    assert_eq!(app.wait_for_ended().await, SignInStateDto::SignedIn);
}

/// Bob (Microsoft) in the auth-required demo.
pub(super) fn bob(fixture: &MockFixture) -> AccountId {
    fixture
        .accounts
        .iter()
        .find(|account| {
            matches!(
                account.auth,
                AuthMethod::OAuth2 {
                    provider: OAuthProvider::Microsoft
                }
            ) && fixture
                .account_state
                .needs_sign_in
                .contains_key(&account.id)
        })
        .expect("a Microsoft account that must sign in")
        .id
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_again_gives_the_account_new_tokens_and_clears_its_notice() {
    let mut app = start_with_sign_in(MockFixture::auth_required(base()), demo());
    let bob = bob(&app.fixture);
    app.wait_for(|kind| match kind {
        PatchKind::AuthRequired { notices } if notices.iter().any(|n| n.account == bob) => Some(()),
        _ => None,
    })
    .await;

    app.bridge
        .intent(Intent::SignInAgain { account: bob })
        .await
        .unwrap();
    let waiting = app.wait_for_sign_in(Option::is_some).await.unwrap();
    assert_eq!(waiting.account, Some(bob));
    assert_eq!(app.wait_for_ended().await, SignInStateDto::SignedIn);
    app.wait_for(|kind| match kind {
        PatchKind::AuthRequired { notices } if notices.iter().all(|n| n.account != bob) => Some(()),
        _ => None,
    })
    .await;
}

/// A flow that asks for `url` to be shown, says it did, then waits.
struct AsksToOpen {
    url: String,
    asked: Mutex<Option<oneshot::Sender<()>>>,
}

impl AsksToOpen {
    fn setup(url: &str, opens_browser: bool) -> (SignInSetup, oneshot::Receiver<()>) {
        let (asked, was_asked) = oneshot::channel();
        let backend = Self {
            url: url.into(),
            asked: Mutex::new(Some(asked)),
        };
        let setup = SignInSetup {
            backend: Arc::new(backend),
            opens_browser,
        };
        (setup, was_asked)
    }
}

impl SignInBackend for AsksToOpen {
    fn sign_in(
        &self,
        _provider: OAuthProvider,
        _email: &str,
        open_page: OpenAuthUrl,
    ) -> BoxFuture<'static, Result<OAuthTokens, SignInFailure>> {
        let url = self.url.clone();
        let asked = self.asked.lock().unwrap().take();
        Box::pin(async move {
            open_page(url);
            if let Some(asked) = asked {
                let _ = asked.send(());
            }
            std::future::pending().await
        })
    }
}

/// The pages opened after the flow of a Microsoft sign-in asked for `url`.
async fn pages_opened_for(url: &str, opens_browser: bool) -> Vec<String> {
    let (setup, asked) = AsksToOpen::setup(url, opens_browser);
    let app = start_with_sign_in(MockFixture::standard(base()), setup);
    app.bridge.intent(sign_in(NEW_ADDRESS)).await.unwrap();
    tokio::time::timeout(WAIT, asked)
        .await
        .expect("the flow ran")
        .unwrap();
    // The flow's request went out before `asked`; this one comes after it.
    app.settle().await;
    let opened = app.recorded.lock().unwrap();
    assert!(opened.opened.is_empty(), "a sign-in page is not a link");
    opened.sign_in_pages.clone()
}

const MICROSOFT_PAGE: &str =
    "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id=x&state=y";

#[tokio::test(flavor = "multi_thread")]
async fn the_providers_own_page_opens_in_the_browser() {
    assert_eq!(
        pages_opened_for(MICROSOFT_PAGE, true).await,
        [MICROSOFT_PAGE]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_is_not_the_providers_own_never_opens() {
    for refused in [
        "https://login.microsoftonline.com.evil.example/common/oauth2/v2.0/authorize",
        "https://login.microsoftonline.com@evil.example/common/oauth2/v2.0/authorize",
        "http://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        "https://accounts.google.com/o/oauth2/v2/auth?client_id=x",
        "file:///etc/passwd",
    ] {
        assert!(
            pages_opened_for(refused, true).await.is_empty(),
            "{refused}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_demo_opens_no_page_even_when_its_flow_asks() {
    assert!(pages_opened_for(MICROSOFT_PAGE, false).await.is_empty());
}

/// A flow that asks for its provider's page with the address in it, tells
/// the test, then waits; it says when it is dropped.
struct AsksForEach {
    asked: tokio::sync::mpsc::UnboundedSender<String>,
    dropped: Arc<Mutex<Vec<String>>>,
}

struct NoteOnDrop {
    email: String,
    dropped: Arc<Mutex<Vec<String>>>,
}

impl Drop for NoteOnDrop {
    fn drop(&mut self) {
        self.dropped.lock().unwrap().push(self.email.clone());
    }
}

impl SignInBackend for AsksForEach {
    fn sign_in(
        &self,
        _provider: OAuthProvider,
        email: &str,
        open_page: OpenAuthUrl,
    ) -> BoxFuture<'static, Result<OAuthTokens, SignInFailure>> {
        let page = format!("{MICROSOFT_PAGE}&login_hint={email}");
        let asked = self.asked.clone();
        let guard = NoteOnDrop {
            email: email.to_string(),
            dropped: self.dropped.clone(),
        };
        Box::pin(async move {
            let _guard = guard;
            open_page(page.clone());
            let _ = asked.send(page);
            std::future::pending().await
        })
    }
}

/// The sign-in banner's place (Bob signs in again) and the add-account
/// place (a new address) at once: each flow runs, and each one's page opens.
#[tokio::test(flavor = "multi_thread")]
async fn two_places_sign_in_at_once_and_each_page_opens() {
    let (asked, mut was_asked) = tokio::sync::mpsc::unbounded_channel();
    let dropped = Arc::new(Mutex::new(Vec::new()));
    let setup = SignInSetup {
        backend: Arc::new(AsksForEach {
            asked,
            dropped: dropped.clone(),
        }),
        opens_browser: true,
    };
    let mut app = start_with_sign_in(MockFixture::auth_required(base()), setup);
    let bob = bob(&app.fixture);
    app.wait_for(|kind| match kind {
        PatchKind::AuthRequired { notices } if notices.iter().any(|n| n.account == bob) => Some(()),
        _ => None,
    })
    .await;
    let bob_email = app
        .fixture
        .accounts
        .iter()
        .find(|account| account.id == bob)
        .unwrap()
        .email
        .clone();
    app.bridge
        .intent(Intent::SignInAgain { account: bob })
        .await
        .unwrap();
    app.bridge.intent(sign_in(NEW_ADDRESS)).await.unwrap();
    for _ in 0..2 {
        tokio::time::timeout(WAIT, was_asked.recv())
            .await
            .expect("both flows ran")
            .unwrap();
    }
    // The flows' requests went out before they said so; this comes after.
    app.settle().await;
    let mut pages = app.recorded.lock().unwrap().sign_in_pages.clone();
    pages.sort();
    let mut expected = vec![
        format!("{MICROSOFT_PAGE}&login_hint={bob_email}"),
        format!("{MICROSOFT_PAGE}&login_hint={NEW_ADDRESS}"),
    ];
    expected.sort();
    assert_eq!(pages, expected);
    assert!(dropped.lock().unwrap().is_empty(), "both flows run on");

    // Stopping the add-account place drops that flow only.
    app.bridge.intent(cancel_add_account()).await.unwrap();
    tokio::time::timeout(WAIT, async {
        while dropped.lock().unwrap().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the add-account flow was dropped");
    app.settle().await;
    assert_eq!(*dropped.lock().unwrap(), [NEW_ADDRESS]);
    let shown = app.settle().await.sign_ins;
    assert_eq!(
        shown.iter().map(|shown| shown.place).collect::<Vec<_>>(),
        [SignInPlace::AccountPage]
    );
}

/// Log lines of every level, written while the test runs on this thread.
#[derive(Clone, Default)]
pub(super) struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl Write for CapturedLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl CapturedLog {
    pub(super) fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// Every log line of this test run, of every level and from every thread,
/// from the first call on. Installed once for the whole test binary (a
/// thread's own subscriber misses lines when tests run in parallel), so the
/// lines of every other test are checked too.
pub(super) fn captured_log() -> &'static CapturedLog {
    static LOG: OnceLock<CapturedLog> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = CapturedLog::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer({
                let log = log.clone();
                move || log.clone()
            })
            .finish();
        tracing::subscriber::set_global_default(subscriber)
            .expect("no other test sets a global subscriber");
        log
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn no_patch_snapshot_reply_or_log_line_carries_the_tokens() {
    let log = captured_log();
    let mut app = start_with_sign_in(MockFixture::auth_required(base()), demo());
    let bob = bob(&app.fixture);
    let mut seen = Vec::new();
    let reply = app.bridge.intent(sign_in(NEW_ADDRESS)).await;
    seen.push(format!("{reply:?}"));
    let mut ended = false;
    let mut added = false;
    while !(ended && added) {
        let patch = tokio::time::timeout(WAIT, app.patches.recv())
            .await
            .expect("patch in time")
            .unwrap();
        ended |= matches!(
            &patch.kind,
            PatchKind::SignInProgress { sign_ins }
                if sign_ins.iter().any(|shown| shown.state == SignInStateDto::SignedIn)
        );
        added |= has_account(&patch.kind, NEW_ADDRESS);
        seen.push(serde_json::to_string(&patch).unwrap());
    }
    let reply = app
        .bridge
        .intent(Intent::SignInAgain { account: bob })
        .await;
    seen.push(format!("{reply:?}"));
    loop {
        let patch = tokio::time::timeout(WAIT, app.patches.recv())
            .await
            .expect("patch in time")
            .unwrap();
        seen.push(serde_json::to_string(&patch).unwrap());
        if matches!(
            &patch.kind,
            PatchKind::AuthRequired { notices } if notices.iter().all(|n| n.account != bob)
        ) {
            break;
        }
    }
    seen.push(serde_json::to_string(&app.settle().await).unwrap());

    let log = log.text();
    assert!(
        log.contains("browser sign-in started"),
        "the capture caught the bridge's log:\n{log}"
    );
    for token in [FAKE_ACCESS_TOKEN, FAKE_REFRESH_TOKEN] {
        assert!(!log.contains(token), "a log line holds a token:\n{log}");
        for text in &seen {
            assert!(
                !text.contains(token),
                "the webview was sent a token: {text}"
            );
        }
    }
    assert!(
        !log.lines()
            .any(|line| line.contains(" INFO ") && line.contains(NEW_ADDRESS)),
        "an address at info level:\n{log}"
    );
}
