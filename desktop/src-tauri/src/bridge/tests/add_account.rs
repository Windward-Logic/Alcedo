//! The add-account dialog through the bridge, on the mock engine with the
//! demo's fake sign-in: a password account, a refused login and a Microsoft
//! account, and no typed password in any patch, reply or log line.

use alcedo_app::contract::{
    AccountForm, FormSecret, Intent, MailProviderChoice, PatchKind, SmtpSecurityChoice,
};
use alcedo_app::mock_engine::{MockFixture, REFUSED_LOGIN_PASSWORD};

use super::sign_in::captured_log;
use super::{Running, WAIT, base, start};

const PASSWORD: &str = "typed-pw-41c7-never-shown";

fn form(email: &str, password: &str) -> AccountForm {
    AccountForm {
        email: email.into(),
        name: String::new(),
        provider: MailProviderChoice::Other,
        username: String::new(),
        password: FormSecret::new(password),
        split_credentials: false,
        smtp_username: String::new(),
        smtp_password: FormSecret::default(),
        imap_host: "imap.mail.example".into(),
        imap_port: 993,
        smtp_host: "smtp.mail.example".into(),
        smtp_port: 465,
        smtp_security: SmtpSecurityChoice::ImplicitTls,
    }
}

impl Running {
    /// Open the dialog; its number.
    async fn open_add_account(&mut self, seen: &mut Vec<String>) -> u32 {
        self.bridge.intent(Intent::OpenAddAccount).await.unwrap();
        self.collect_until(seen, |kind| match kind {
            PatchKind::AddAccount {
                dialog: Some(dialog),
            } => Some(dialog.id),
            _ => None,
        })
        .await
    }

    /// Every patch as JSON into `seen`, up to the first `found` accepts.
    pub(super) async fn collect_until<T>(
        &mut self,
        seen: &mut Vec<String>,
        mut found: impl FnMut(&PatchKind) -> Option<T>,
    ) -> T {
        tokio::time::timeout(WAIT, async {
            loop {
                let patch = self.patches.recv().await.expect("bridge alive");
                seen.push(serde_json::to_string(&patch).unwrap());
                if let Some(value) = found(&patch.kind) {
                    return value;
                }
            }
        })
        .await
        .expect("patch arrived in time")
    }
}

fn has_account(kind: &PatchKind, email: &str) -> bool {
    matches!(kind, PatchKind::Accounts { accounts } if accounts.iter().any(|a| a.email == email))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_dialog_adds_accounts_and_no_typed_password_is_shown_or_logged() {
    let log = captured_log();
    let mut app = start(MockFixture::standard(base()));
    let mut seen = Vec::new();

    // A password account: added, with its folders.
    let id = app.open_add_account(&mut seen).await;
    let reply = app
        .bridge
        .intent(Intent::AddAccount {
            id,
            form: form("sam@mail.example", PASSWORD),
        })
        .await;
    seen.push(format!("{reply:?}"));
    reply.unwrap();
    let account = app
        .collect_until(&mut seen, |kind| match kind {
            PatchKind::Accounts { accounts } if has_account(kind, "sam@mail.example") => accounts
                .iter()
                .find(|a| a.email == "sam@mail.example")
                .map(|a| a.id),
            _ => None,
        })
        .await;
    app.collect_until(&mut seen, |kind| match kind {
        PatchKind::FolderTree { tree } if tree.account == account => Some(()),
        _ => None,
    })
    .await;

    // A login the server refuses: the account is there, and must sign in.
    let id = app.open_add_account(&mut seen).await;
    app.bridge
        .intent(Intent::AddAccount {
            id,
            form: form("ada@mail.example", REFUSED_LOGIN_PASSWORD),
        })
        .await
        .unwrap();
    let toast = app
        .collect_until(&mut seen, |kind| match kind {
            PatchKind::Toasts { toasts } => toasts
                .iter()
                .find(|toast| toast.text.starts_with("ada@mail.example is offline"))
                .map(|toast| toast.text.clone()),
            _ => None,
        })
        .await;
    assert_eq!(toast, "ada@mail.example is offline — reconnect required");

    // Microsoft through the fake sign-in: the dialog closes, the account comes.
    let id = app.open_add_account(&mut seen).await;
    let mut microsoft = form("sam@outlook.com", "");
    microsoft.provider = MailProviderChoice::Microsoft;
    app.bridge
        .intent(Intent::AddAccount {
            id,
            form: microsoft,
        })
        .await
        .unwrap();
    app.collect_until(&mut seen, |kind| {
        matches!(kind, PatchKind::AddAccount { dialog: None }).then_some(())
    })
    .await;
    app.collect_until(&mut seen, |kind| {
        has_account(kind, "sam@outlook.com").then_some(())
    })
    .await;
    seen.push(serde_json::to_string(&app.settle().await).unwrap());

    let log = log.text();
    assert!(
        log.contains("add account: a password account goes to the engine"),
        "the capture caught the bridge's log:\n{log}"
    );
    assert!(!log.contains(PASSWORD), "a log line holds the password");
    for text in &seen {
        assert!(!text.contains(PASSWORD), "the webview was sent it: {text}");
    }
}
