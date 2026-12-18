//! What extensions are told of the person's own addresses and of the network,
//! "Add to Calendar" offered to them first, and an extension opening its own
//! Preferences page at a focus.

use std::sync::{Arc, Mutex};

use alcedo_core::AccountIdentity;
use serde_json::json;
use uuid::Uuid;

use super::invites::{invite_body, meeting_open};
use super::session::Session;
use super::*;
use crate::contract::{
    ExtensionFocusDto, InviteStatus, MessageAction, PreferencesAction, PreferencesDto,
    PreferencesTab,
};
use crate::extension_rules::{
    ExtOutcome, ExtensionPageSpec, ExtensionPageTarget, ExtensionRefusal, ExtensionRules,
    INVITE_ICS_MAX_BYTES, InviteFacts, InviteFile, InviteFileRef,
};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::attachments_open::AttachmentCall;
use crate::state::desktop::network::{NetworkEvent, NetworkLevel};

/// The key of the calendar part `invite_body` gives the invite mail.
fn part_key() -> String {
    "c".repeat(64)
}

/// An extension that records what it is told and answers as the test sets.
#[derive(Clone)]
struct Listener {
    name: &'static str,
    told: Arc<Mutex<Vec<String>>>,
    /// The invitations it was offered.
    invites: Arc<Mutex<Vec<InviteFacts>>>,
    /// Whether it takes an invitation, with a toast saying so.
    takes: bool,
    /// Its answers to page requests, in order.
    answers: Arc<Mutex<Vec<ExtOutcome>>>,
}

impl Listener {
    fn named(name: &'static str) -> Self {
        Self {
            name,
            told: Arc::default(),
            invites: Arc::default(),
            takes: false,
            answers: Arc::default(),
        }
    }

    fn taking(name: &'static str) -> Self {
        Self {
            takes: true,
            ..Self::named(name)
        }
    }

    /// What it was told since the last call, starting with `prefix`.
    fn told(&self, prefix: &str) -> Vec<String> {
        let mut told = self.told.lock().unwrap();
        let (wanted, kept): (Vec<String>, Vec<String>) =
            told.drain(..).partition(|line| line.starts_with(prefix));
        *told = kept;
        wanted
    }

    fn offered(&self) -> Vec<InviteFacts> {
        std::mem::take(&mut self.invites.lock().unwrap())
    }

    /// Its next page request is answered with `outcome`, which is sent at
    /// once.
    fn answers_with(&self, session: &mut Session, outcome: ExtOutcome) -> Outcome {
        self.answers.lock().unwrap().push(outcome);
        session.apply(Intent::Extension {
            extension: self.name.into(),
            payload: json!({}),
        })
    }
}

impl ExtensionRules for Listener {
    fn name(&self) -> &'static str {
        self.name
    }
    fn own_addresses_changed(&mut self, addresses: &[String]) -> ExtOutcome {
        let line = format!("addresses {}", addresses.join(","));
        self.told.lock().unwrap().push(line);
        ExtOutcome::default()
    }
    fn network_changed(&mut self, online: bool) -> ExtOutcome {
        self.told.lock().unwrap().push(format!("online {online}"));
        ExtOutcome::default()
    }
    fn add_invite_to_calendar(&mut self, invite: &InviteFacts) -> Option<ExtOutcome> {
        self.invites.lock().unwrap().push(invite.clone());
        self.takes.then(|| ExtOutcome {
            toast: Some(format!("{} took it", self.name)),
            ..ExtOutcome::default()
        })
    }
    fn preferences_pages(&self) -> Vec<ExtensionPageSpec> {
        vec![ExtensionPageSpec {
            id: "main".into(),
            title: "Main".into(),
            icon: "mail".into(),
        }]
    }
    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, ExtensionRefusal> {
        let mut answers = self.answers.lock().unwrap();
        Ok(if answers.is_empty() {
            ExtOutcome::default()
        } else {
            answers.remove(0)
        })
    }
}

fn with_listeners(mut session: Session, listeners: &[&Listener]) -> Session {
    session.state = session.state.with_extension_rules(
        listeners
            .iter()
            .map(|listener| Box::new((*listener).clone()) as Box<dyn ExtensionRules + Send>)
            .collect(),
    );
    session
}

/// The files `out` asks the desktop to open.
fn opened(out: &Outcome) -> Vec<String> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Attachment(AttachmentCall::Open { file })) => {
                Some(file.name.clone())
            }
            _ => None,
        })
        .collect()
}

fn identity(account: AccountId, email: &str) -> AccountIdentity {
    AccountIdentity {
        id: alcedo_core::IdentityId(Uuid::new_v4()),
        account_id: account,
        display_name: String::new(),
        email: email.into(),
    }
}

fn identities_are(session: &mut Session, account: AccountId, emails: &[&str]) {
    let identities = emails
        .iter()
        .map(|email| identity(account, email))
        .collect();
    session.state.apply_event(
        SyncEvent::IdentitiesUpdated {
            account,
            identities,
        },
        &base(),
    );
}

#[test]
fn own_addresses_reach_the_rules_once_per_change() {
    let listener = Listener::named("probe");
    let mut session = with_listeners(Session::inbox(), &[&listener]);
    let mut accounts: Vec<String> = session
        .state
        .accounts
        .iter()
        .map(|account| account.email.to_lowercase())
        .collect();
    accounts.sort();
    let first = session.state.accounts[0].id;
    let second = session.state.accounts[1].id;

    // Once after start-up, as GNOME: the first settle tells them.
    session.apply(Intent::OpenPalette);
    assert_eq!(
        listener.told("addresses"),
        [format!("addresses {}", accounts.join(","))]
    );
    // Nothing changed: not told again.
    session.apply(Intent::OpenPalette);
    assert!(listener.told("addresses").is_empty());

    // A From address joins the set, lower-cased and in order.
    identities_are(
        &mut session,
        first,
        &["Zed@Example.ORG", " alias@example.org "],
    );
    let mut with_aliases = accounts.clone();
    with_aliases.extend([
        "alias@example.org".to_string(),
        "zed@example.org".to_string(),
    ]);
    with_aliases.sort();
    assert_eq!(
        listener.told("addresses"),
        [format!("addresses {}", with_aliases.join(","))]
    );

    // The same addresses again (another account, other case): no change.
    identities_are(
        &mut session,
        second,
        &["ZED@example.org", &accounts[0].to_uppercase()],
    );
    assert!(listener.told("addresses").is_empty());

    // Taken away from the first account: told, once.
    identities_are(&mut session, first, &[]);
    identities_are(&mut session, second, &[]);
    assert_eq!(
        listener.told("addresses"),
        [
            format!("addresses {}", {
                let mut kept = accounts.clone();
                kept.push("zed@example.org".into());
                kept.sort();
                kept.join(",")
            }),
            format!("addresses {}", accounts.join(",")),
        ]
    );
}

#[test]
fn network_changes_reach_the_rules() {
    let listener = Listener::named("probe");
    let mut session = with_listeners(Session::inbox(), &[&listener]);
    let network_is = |session: &mut Session, level| {
        session.state.platform_event(
            PlatformEvent::Network(NetworkEvent::Changed { level }),
            &base(),
        );
    };

    // Once after start-up: a state not known yet counts as online.
    session.apply(Intent::OpenPalette);
    assert_eq!(listener.told("online"), ["online true"]);

    network_is(&mut session, NetworkLevel::Offline);
    assert_eq!(listener.told("online"), ["online false"]);
    network_is(&mut session, NetworkLevel::Offline);
    assert!(listener.told("online").is_empty(), "not a change");
    network_is(&mut session, NetworkLevel::Limited);
    assert_eq!(listener.told("online"), ["online true"]);
    // Limited to Local: a network still, as the status bar's rule says.
    network_is(&mut session, NetworkLevel::Local);
    assert!(listener.told("online").is_empty());
    network_is(&mut session, NetworkLevel::Online);
    assert!(listener.told("online").is_empty());
}

/// A published meeting: the banner offers "Add to Calendar" alone.
fn published(description_bytes: usize) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:PUBLISH\r\nPRODID:-//T//EN\r\n\
         BEGIN:VEVENT\r\nUID:retro\r\nSUMMARY:Retro\r\nDESCRIPTION:{}\r\n\
         ORGANIZER:mailto:organizer@example.com\r\n\
         DTSTART:20260910T150000Z\r\nDTEND:20260910T160000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        "x".repeat(description_bytes)
    )
}

fn add_to_calendar(session: &mut Session, id: MessageId) -> Outcome {
    session.apply(Intent::Message {
        id,
        action: MessageAction::AddToCalendar,
    })
}

#[test]
fn an_extension_may_take_add_to_calendar_and_the_file_opens_otherwise() {
    // No extension takes Accept's meeting: the file opens, as today. Each
    // was offered the answered meeting, with no file to open elsewhere.
    let (session, _, meeting) = meeting_open(0);
    let declines = Listener::named("declines");
    let mut session = with_listeners(session, &[&declines]);
    let out = session.apply(Intent::Message {
        id: meeting,
        action: MessageAction::InviteReply {
            status: InviteStatus::Accepted,
        },
    });
    assert_eq!(opened(&out), ["invite.ics"]);
    let offered = declines.offered();
    assert_eq!(offered.len(), 1);
    let accepted = &offered[0];
    assert_eq!(accepted.message, meeting);
    assert_eq!(accepted.file, None, "as GNOME: no file on Accept");
    assert_eq!(accepted.drafts.len(), 1);
    assert_eq!(accepted.drafts[0].summary, "Team standup");
    assert!(
        accepted.ics.contains("SUMMARY:Team standup"),
        "the answered meeting's text"
    );
    let debug = format!("{accepted:?}");
    assert!(
        !debug.contains("Team standup"),
        "Debug holds no invite text: {debug}"
    );

    // The banner's "Add to Calendar": asked in order, the first that takes
    // it wins, and nothing opens.
    let (session, _, meeting) = meeting_open(0);
    let first = Listener::named("first");
    let taker = Listener::taking("taker");
    let later = Listener::taking("later");
    let mut session = with_listeners(session, &[&first, &taker, &later]);
    let ics = published(10);
    invite_body(&mut session, meeting, Some(ics.as_bytes()));
    let out = add_to_calendar(&mut session, meeting);
    assert!(opened(&out).is_empty());
    assert!(session.toast_texts().contains(&"taker took it".to_string()));
    assert_eq!(first.offered().len(), 1);
    assert!(later.offered().is_empty(), "the first Some wins");
    let offered = taker.offered();
    let facts = &offered[0];
    assert_eq!(facts.ics, ics);
    assert_eq!(facts.drafts[0].summary, "Retro");
    assert_eq!(
        facts.file,
        Some(InviteFile {
            name: "invite.ics".into(),
            sha256: part_key(),
        })
    );

    // Later the extension opens that file after all; nothing else.
    let other_file = taker.answers_with(
        &mut session,
        ExtOutcome {
            open_invite_file: Some(InviteFileRef {
                message: meeting,
                sha256: "d".repeat(64),
            }),
            ..ExtOutcome::default()
        },
    );
    assert!(opened(&other_file).is_empty(), "only the invitation's file");
    let out = taker.answers_with(
        &mut session,
        ExtOutcome {
            open_invite_file: Some(InviteFileRef {
                message: meeting,
                sha256: part_key(),
            }),
            ..ExtOutcome::default()
        },
    );
    assert_eq!(opened(&out), ["invite.ics"]);
    assert!(taker.offered().is_empty(), "not offered again");

    // A file over the cap is not offered: it opens.
    let big = published(INVITE_ICS_MAX_BYTES);
    invite_body(&mut session, meeting, Some(big.as_bytes()));
    let out = add_to_calendar(&mut session, meeting);
    assert_eq!(opened(&out), ["invite.ics"]);
    assert!(first.offered().is_empty() && taker.offered().is_empty());

    // Once the message is no longer read, its file is not opened for them.
    let elsewhere = session.ids().into_iter().find(|id| *id != meeting).unwrap();
    session.apply(click(elsewhere));
    session.answer();
    let out = taker.answers_with(
        &mut session,
        ExtOutcome {
            open_invite_file: Some(InviteFileRef {
                message: meeting,
                sha256: part_key(),
            }),
            ..ExtOutcome::default()
        },
    );
    assert!(opened(&out).is_empty());
}

fn preferences(session: &Session) -> Option<Box<PreferencesDto>> {
    session.state.snapshot(0, &base()).preferences
}

fn opens_page(page: &str, focus: Option<String>) -> ExtOutcome {
    ExtOutcome {
        open_extension_page: Some(ExtensionPageTarget {
            page: page.into(),
            focus,
        }),
        ..ExtOutcome::default()
    }
}

#[test]
fn an_extension_page_opens_at_its_focus() {
    let probe = Listener::named("probe");
    let other = Listener::named("other");
    let mut session = with_listeners(Session::inbox(), &[&probe, &other]);

    // A page it does not list, or another extension's: nothing opens.
    probe.answers_with(&mut session, opens_page("elsewhere", None));
    assert!(preferences(&session).is_none());

    probe.answers_with(&mut session, opens_page("main", Some("account-7".into())));
    let shown = preferences(&session).expect("Preferences opened");
    assert_eq!(shown.extension_tab.as_deref(), Some("probe:main"));
    assert_eq!(
        shown.extension_focus,
        Some(ExtensionFocusDto {
            number: 1,
            focus: "account-7".into(),
        })
    );
    // The same focus again is seen again.
    probe.answers_with(&mut session, opens_page("main", Some("account-7".into())));
    let again = preferences(&session).unwrap().extension_focus.unwrap();
    assert_eq!(again.number, 2);

    // The person moves to a tab: the focus goes, and does not come back
    // with the page.
    let id = preferences(&session).unwrap().id;
    let show = |action| Intent::Preferences { id, action };
    session.apply(show(PreferencesAction::ShowTab {
        tab: PreferencesTab::General,
    }));
    assert_eq!(preferences(&session).unwrap().extension_focus, None);
    session.apply(show(PreferencesAction::ShowExtensionTab {
        id: "probe:main".into(),
    }));
    let shown = preferences(&session).unwrap();
    assert_eq!(shown.extension_tab.as_deref(), Some("probe:main"));
    assert_eq!(shown.extension_focus, None);

    // Another extension cannot name this one's page; its own is "other:main".
    other.answers_with(&mut session, opens_page("main", Some("x".into())));
    let shown = preferences(&session).unwrap();
    assert_eq!(shown.extension_tab.as_deref(), Some("other:main"));
    assert_eq!(
        shown.extension_focus.map(|focus| focus.focus).as_deref(),
        Some("x")
    );

    // A focus over the cap opens the page without it.
    probe.answers_with(&mut session, opens_page("main", Some("f".repeat(257))));
    let shown = preferences(&session).unwrap();
    assert_eq!(shown.extension_tab.as_deref(), Some("probe:main"));
    assert_eq!(shown.extension_focus, None);
}
