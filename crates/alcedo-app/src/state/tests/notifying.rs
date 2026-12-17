//! New-mail notifications on the desktop (6.5a): which mail notifies, what
//! the notification shows, and what its banner and buttons do. The rules
//! are GNOME's (`mail/notify.rs`, `notifications.rs`); the shared pure parts
//! are tested in `notification_rules` and `notifications`.

use alcedo_core::{Address, Contact, ContactId, ContactStatus, Envelope};

use super::extension_hooks::Probe;
use super::extensions::{list_id, view};
use super::session::special_folder;
use super::*;
use crate::contract::{ContactsAction, SettingChange};
use crate::state::desktop::PlatformCall;
use crate::state::desktop::PlatformEvent;
use crate::state::desktop::notifying::{
    NotificationAction, NotificationEvent, NotificationRequest, NotifyCall,
};
use crate::state::desktop::window_state::{MainWindowEvent, WindowCall};

/// The first account's inbox on screen, list delivered, window in the
/// background.
struct Inbox {
    fixture: MockFixture,
    state: AppState,
    inbox: FolderId,
    /// The inbox as the engine lists it now.
    listed: Vec<Envelope>,
    next_id: i64,
}

impl Inbox {
    fn new() -> Self {
        let (fixture, state, inbox) = inbox_state();
        Self::with(fixture, state, inbox)
    }

    /// Showing `view`, with the inbox's whole list already heard (so it is
    /// ready to notify).
    fn showing(view: ViewKey) -> Self {
        let fixture = MockFixture::standard(base());
        let inbox = inbox_of(&fixture, 0).id;
        let mut state = state_with(&fixture, view);
        state.apply_event(
            SyncEvent::EnvelopesReplaced {
                envelopes: folder_list(&fixture, inbox),
                kind: EnvelopeListKind::Folder(inbox),
            },
            &base(),
        );
        Self::with(fixture, state, inbox)
    }

    fn with(fixture: MockFixture, state: AppState, inbox: FolderId) -> Self {
        let listed = folder_list(&fixture, inbox);
        Self {
            fixture,
            state,
            inbox,
            listed,
            next_id: 90_000,
        }
    }

    /// A new unseen mail from `name` <`email`>, newer than all before it.
    fn mail(&mut self, name: &str, email: &str, subject: &str, snippet: &str) -> Envelope {
        self.next_id += 1;
        let mut mail = self.listed[0].clone();
        mail.id = MessageId(self.next_id);
        mail.seen = false;
        mail.date = base() + chrono::Duration::minutes(self.next_id - 90_000);
        mail.subject = subject.into();
        mail.snippet = snippet.into();
        mail.from = vec![Address {
            name: Some(name.into()),
            email: email.into(),
        }];
        mail
    }

    /// The engine lists the inbox again with `mails` in it.
    fn deliver(&mut self, mails: &[Envelope]) -> Outcome {
        self.listed.extend(mails.iter().cloned());
        self.state.apply_event(
            SyncEvent::EnvelopesAppended {
                folder: self.inbox,
                envelopes: self.listed.clone(),
            },
            &base(),
        )
    }

    /// One new mail delivered; its notification's number.
    fn notified(&mut self, mail: &Envelope) -> u32 {
        let out = self.deliver(std::slice::from_ref(mail));
        let shown = shown(&out);
        assert_eq!(shown.len(), 1, "{out:?}");
        shown[0].notification
    }

    fn press(&mut self, notification: u32, action: NotificationAction) -> Outcome {
        self.state.platform_event(
            PlatformEvent::Notification(NotificationEvent::Action {
                notification,
                action,
            }),
            &base(),
        )
    }

    fn focus(&mut self, focused: bool) {
        self.state.platform_event(
            PlatformEvent::Window(MainWindowEvent::Focused { focused }),
            &base(),
        );
    }

    fn set(&mut self, change: SettingChange) {
        self.state
            .apply_intent(Intent::SetSetting { change }, &base())
            .unwrap();
    }

    fn toasts(&self) -> Vec<crate::contract::ToastDto> {
        self.state.snapshot(0, &base()).toasts
    }

    fn special(&self, special: SpecialUse) -> FolderId {
        special_folder(&self.fixture, 0, special)
    }
}

fn notify_calls(out: &Outcome) -> Vec<&NotifyCall> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Platform(PlatformCall::Notify(call)) => Some(call),
            _ => None,
        })
        .collect()
}

fn shown(out: &Outcome) -> Vec<&NotificationRequest> {
    notify_calls(out)
        .into_iter()
        .filter_map(|call| match call {
            NotifyCall::Show(request) => Some(request),
            _ => None,
        })
        .collect()
}

fn withdrawn(out: &Outcome) -> Vec<u32> {
    notify_calls(out)
        .into_iter()
        .filter_map(|call| match call {
            NotifyCall::Withdraw { notification } => Some(*notification),
            _ => None,
        })
        .collect()
}

fn copied(out: &Outcome) -> Vec<&str> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::CopyText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn presents_the_window(out: &Outcome) -> bool {
    out.effects.iter().any(|effect| {
        matches!(
            effect,
            Effect::Platform(PlatformCall::Window(WindowCall::Present))
        )
    })
}

fn seen_command(id: MessageId) -> UiCommand {
    UiCommand::SetFlag {
        id,
        seen: Some(true),
        flagged: None,
    }
}

fn blocked(email: &str) -> Contact {
    Contact {
        id: ContactId(7),
        email: email.into(),
        display_name: String::new(),
        nickname: String::new(),
        organization: String::new(),
        notes: String::new(),
        status: ContactStatus::Blocked,
        group_ids: Vec::new(),
        created_at: base(),
        updated_at: base(),
        last_used_at: None,
    }
}

fn search_for(query: &str) -> Intent {
    Intent::Search {
        query: query.into(),
        scope: crate::contract::SearchScope::Current,
        filter: None,
    }
}

const CODE_SUBJECT: &str = "Your verification code";
const CODE_SNIPPET: &str = "Your code is 482193";

#[test]
fn new_inbox_mail_shows_the_senders_name_and_the_subject_only() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail(
        "Sam Rivera",
        "sam@example.com",
        "Lunch?",
        "secret body text",
    );

    let out = inbox.deliver(std::slice::from_ref(&mail));

    let shown = shown(&out);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].title, "Sam Rivera");
    assert_eq!(shown[0].body, "Lunch?");
    assert_eq!(
        shown[0].actions,
        [NotificationAction::MarkRead, NotificationAction::Delete]
    );
    assert!(shown[0].is_prominent);
    for text in [&shown[0].title, &shown[0].body] {
        assert!(!text.contains("sam@example.com"), "never an address");
        assert!(!text.contains("secret"), "never the body");
    }
}

#[test]
fn the_mail_already_there_at_start_notifies_nothing() {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut state = state_with(&fixture, ViewKey::Everything);
    // The unified list may leave older mail out: it makes no inbox ready.
    let unified = state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );
    let mut inbox_list = folder_list(&fixture, inbox);
    let mut early = inbox_list[0].clone();
    early.id = MessageId(80_001);
    early.seen = false;
    inbox_list.push(early);
    let first_full_list = state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: inbox_list,
        },
        &base(),
    );

    assert!(shown(&unified).is_empty());
    assert!(shown(&first_full_list).is_empty(), "the baseline");
}

/// The demo's first delivery (6.2b) sends the Inbox as it was, then again
/// with the new mail, as the real engine's first sync and its next do. On a
/// unified view, which never makes an inbox ready, that notifies once.
#[test]
fn the_demos_first_delivery_on_everything_notifies_once() {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let state = state_with(&fixture, ViewKey::Everything);
    let mut harness = Inbox::with(fixture, state, inbox);
    let unified = harness.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: harness.listed.clone(),
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );
    assert!(shown(&unified).is_empty());
    let mail = harness.mail("Sam", "sam@example.com", "Hello", "");
    let account = harness.fixture.accounts[0].id;
    let folders = harness.fixture.folders[0].1.clone();
    let before = harness.listed.clone();
    let mut after = before.clone();
    after.push(mail);

    let outs: Vec<Outcome> = [
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: before,
        },
        SyncEvent::FoldersUpdated { account, folders },
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: after,
        },
    ]
    .into_iter()
    .map(|event| harness.state.apply_event(event, &base()))
    .collect();

    assert!(shown(&outs[0]).is_empty(), "the Inbox as it was is no news");
    let shown = shown(&outs[2]);
    assert_eq!(shown.len(), 1, "{:?}", outs[2]);
    assert_eq!(shown[0].title, "Sam");
}

#[test]
fn other_folders_never_notify() {
    let mut inbox = Inbox::new();
    let mut mail = inbox.mail("Sam", "sam@example.com", "Sent copy", "");
    let sent = inbox.special(SpecialUse::Sent);
    mail.folder_id = sent;
    let baseline = folder_list(&inbox.fixture, sent);
    inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: baseline.clone(),
            kind: EnvelopeListKind::Folder(sent),
        },
        &base(),
    );

    let out = inbox.state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: sent,
            envelopes: [baseline, vec![mail]].concat(),
        },
        &base(),
    );

    assert!(shown(&out).is_empty());
}

#[test]
fn no_notification_while_attending() {
    let mut inbox = Inbox::new();
    inbox.focus(true);
    let while_there = inbox.mail("Sam", "sam@example.com", "Seen arriving", "");
    assert!(shown(&inbox.deliver(std::slice::from_ref(&while_there))).is_empty());

    inbox.focus(false);
    let later = inbox.mail("Ada", "ada@example.com", "Later", "");
    let out = inbox.deliver(std::slice::from_ref(&later));

    let titles: Vec<_> = shown(&out).iter().map(|s| s.title.clone()).collect();
    assert_eq!(titles, ["Ada"], "the mail seen arriving is not news later");
}

#[test]
fn a_window_hidden_to_the_tray_is_not_attended() {
    let mut inbox = Inbox::new();
    inbox.set(SettingChange::CloseToTray(true));
    inbox.focus(true);
    // Closed to the tray while it had the keyboard; no focus-out is relied on.
    inbox.state.platform_event(
        PlatformEvent::Window(MainWindowEvent::CloseRequested),
        &base(),
    );
    let mail = inbox.mail("Ada", "ada@example.com", "While hidden", "");
    let out = inbox.deliver(std::slice::from_ref(&mail));

    let titles: Vec<_> = shown(&out).iter().map(|s| s.title.clone()).collect();
    assert_eq!(titles, ["Ada"]);
}

#[test]
fn blocked_sender_gets_none_but_a_code_does() {
    let mut inbox = Inbox::new();
    inbox.state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: vec![blocked("spam@example.com")],
            groups: Vec::new(),
        },
        &base(),
    );
    let spam = inbox.mail("Spammer", "Spam@Example.com", "Buy now", "");
    assert!(shown(&inbox.deliver(std::slice::from_ref(&spam))).is_empty());

    let code = inbox.mail("Spammer", "spam@example.com", CODE_SUBJECT, CODE_SNIPPET);
    let out = inbox.deliver(std::slice::from_ref(&code));

    let shown = shown(&out);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].body, "Verification code\n482 193");
    assert_eq!(
        shown[0].actions,
        [
            NotificationAction::Copy,
            NotificationAction::MarkRead,
            NotificationAction::Delete
        ]
    );
}

#[test]
fn an_extension_can_hold_back_a_notification_but_not_a_code() {
    for (holds_back, is_blocked, subject, snippet, notified) in [
        (true, false, "Lunch?", "", 0),
        (true, false, CODE_SUBJECT, CODE_SNIPPET, 1),
        (false, true, "Lunch?", "", 0),
        (false, false, "Lunch?", "", 1),
    ] {
        let mut inbox = Inbox::new();
        inbox.state = inbox.state.with_extension_rules(vec![Box::new(Probe {
            holds_back,
            ..Probe::default()
        })]);
        if is_blocked {
            inbox.state.apply_event(
                SyncEvent::ContactsChanged {
                    contacts: vec![blocked("sam@example.com")],
                    groups: Vec::new(),
                },
                &base(),
            );
        }
        let mail = inbox.mail("Sam", "sam@example.com", subject, snippet);

        let out = inbox.deliver(std::slice::from_ref(&mail));

        let case = format!("held {holds_back}, blocked {is_blocked}, {subject}");
        assert_eq!(shown(&out).len(), notified, "{case}");
    }
}

#[test]
fn only_the_newest_is_prominent_and_offers_its_code() {
    let mut inbox = Inbox::new();
    let older_code = inbox.mail("Bank", "bank@example.com", CODE_SUBJECT, CODE_SNIPPET);
    let middle = inbox.mail("Ada", "ada@example.com", "Middle", "");
    let newest = inbox.mail("Sam", "sam@example.com", "Newest", "");

    let out = inbox.deliver(&[newest, older_code, middle]);

    let shown = shown(&out);
    let order: Vec<_> = shown
        .iter()
        .map(|s| (s.title.as_str(), s.is_prominent))
        .collect();
    assert_eq!(
        order,
        [("Bank", false), ("Ada", false), ("Sam", true)],
        "one each, oldest first, the newest prominent"
    );
    assert_eq!(shown[0].body, CODE_SUBJECT, "an older code is not offered");
    assert!(!shown[0].actions.contains(&NotificationAction::Copy));
    let numbers: HashSet<u32> = shown.iter().map(|s| s.notification).collect();
    assert_eq!(numbers.len(), 3, "each its own number");
}

#[test]
fn code_hidden_when_setting_off_and_back_at_once_when_on() {
    let mut inbox = Inbox::new();
    inbox.set(SettingChange::ShowVerificationCodes(false));
    let hidden = inbox.mail("Bank", "bank@example.com", CODE_SUBJECT, CODE_SNIPPET);
    let out = inbox.deliver(std::slice::from_ref(&hidden));
    assert_eq!(shown(&out)[0].body, CODE_SUBJECT);
    assert!(!shown(&out)[0].actions.contains(&NotificationAction::Copy));

    inbox.set(SettingChange::ShowVerificationCodes(true));
    let again = inbox.mail("Bank", "bank@example.com", CODE_SUBJECT, CODE_SNIPPET);
    let out = inbox.deliver(std::slice::from_ref(&again));
    assert_eq!(shown(&out)[0].body, "Verification code\n482 193");
}

#[test]
fn click_opens_a_listed_message_marks_it_read_and_takes_it_down() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);

    let out = inbox.press(number, NotificationAction::Default);

    assert!(presents_the_window(&out));
    assert_eq!(inbox.state.open_id(), Some(mail.id));
    assert_eq!(inbox.state.selected_rows()[0].id, mail.id);
    assert!(sent(&out, UiCommand::OpenMessage(mail.id)));
    assert!(sent(&out, seen_command(mail.id)));
    assert_eq!(withdrawn(&out), [number]);
    assert!(
        notify_calls(&inbox.press(number, NotificationAction::Default)).is_empty()
            && inbox.state.open_id() == Some(mail.id),
        "a second click on the gone notification does nothing"
    );
}

#[test]
fn click_opens_via_everything_then_folder() {
    let sent_view = {
        let fixture = MockFixture::standard(base());
        special_folder(&fixture, 0, SpecialUse::Sent)
    };
    let mut inbox = Inbox::showing(ViewKey::Folder { id: sent_view });
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    let without: Vec<Envelope> = inbox
        .listed
        .iter()
        .filter(|envelope| envelope.id != mail.id)
        .cloned()
        .collect();

    let click = inbox.press(number, NotificationAction::Default);
    assert!(presents_the_window(&click));
    assert_eq!(inbox.state.view, ViewKey::Everything, "first Everything");
    assert!(
        click
            .commands
            .iter()
            .any(|c| matches!(c, UiCommand::SelectUnifiedInbox { .. }))
    );

    // Everything's list does not hold it: its folder, once.
    let unified = inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: without,
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );
    assert_eq!(inbox.state.view, ViewKey::Folder { id: inbox.inbox });
    assert!(withdrawn(&unified).is_empty(), "still on show");

    let folder = inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: inbox.listed.clone(),
            kind: EnvelopeListKind::Folder(inbox.inbox),
        },
        &base(),
    );
    assert_eq!(inbox.state.open_id(), Some(mail.id));
    assert!(sent(&folder, seen_command(mail.id)));
    assert_eq!(withdrawn(&folder), [number]);
}

#[test]
fn the_account_switcher_follows_the_folder_shown_for_a_click_at_once() {
    let other_sent = {
        let fixture = MockFixture::standard(base());
        special_folder(&fixture, 1, SpecialUse::Sent)
    };
    let mut inbox = Inbox::showing(ViewKey::Folder { id: other_sent });
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    let without: Vec<Envelope> = inbox
        .listed
        .iter()
        .filter(|envelope| envelope.id != mail.id)
        .cloned()
        .collect();
    inbox.press(number, NotificationAction::Default);

    let unified = inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: without,
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );

    assert_eq!(inbox.state.view, ViewKey::Folder { id: inbox.inbox });
    let first_account = inbox.fixture.accounts[0].id;
    let picker = unified.patches.iter().find_map(|patch| match patch {
        PatchKind::AccountPicker { picker } => Some(picker.clone()),
        _ => None,
    });
    assert_eq!(
        picker.flatten().and_then(|picker| picker.current),
        Some(first_account),
        "with the list that showed the folder, not one event late"
    );
}

#[test]
fn click_gives_up_quietly_when_the_message_is_nowhere() {
    let mut inbox = Inbox::showing(ViewKey::Everything);
    let without = inbox.listed.clone();
    let unified = SyncEvent::EnvelopesReplaced {
        envelopes: without.clone(),
        kind: EnvelopeListKind::UnifiedInbox,
    };
    inbox.state.apply_event(unified.clone(), &base());
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    // The engine's next lists leave it out (moved away by another client).
    inbox.state.apply_event(unified.clone(), &base());

    inbox.press(number, NotificationAction::Default);
    assert_eq!(inbox.state.view, ViewKey::Folder { id: inbox.inbox });
    inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: without,
            kind: EnvelopeListKind::Folder(inbox.inbox),
        },
        &base(),
    );
    assert_eq!(inbox.state.view, ViewKey::Everything, "back, as GNOME");
    let last = inbox.state.apply_event(unified.clone(), &base());
    let after = inbox.state.apply_event(unified, &base());

    assert_eq!(inbox.state.view, ViewKey::Everything);
    for out in [&last, &after] {
        assert!(
            !out.commands.iter().any(|c| matches!(
                c,
                UiCommand::SelectFolder { .. } | UiCommand::SelectUnifiedInbox { .. }
            )),
            "no more looking: {out:?}"
        );
    }
}

#[test]
fn click_while_contacts_is_shown_shows_the_mail() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    inbox
        .state
        .apply_intent(
            Intent::Contacts {
                action: ContactsAction::Open,
            },
            &base(),
        )
        .unwrap();
    assert!(inbox.state.snapshot(0, &base()).contacts.pane.is_some());

    inbox.press(number, NotificationAction::Default);

    assert!(inbox.state.snapshot(0, &base()).contacts.pane.is_none());
    assert_eq!(inbox.state.open_id(), Some(mail.id));
}

#[test]
fn click_while_preferences_is_open_opens_the_message_behind_it() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    inbox
        .state
        .apply_intent(Intent::OpenPreferences, &base())
        .unwrap();

    inbox.press(number, NotificationAction::Default);

    assert!(
        inbox.state.snapshot(0, &base()).preferences.is_some(),
        "GNOME keeps it"
    );
    assert_eq!(inbox.state.open_id(), Some(mail.id));
}

#[test]
fn click_during_a_search_goes_to_everything() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    inbox
        .state
        .apply_intent(search_for("invoice"), &base())
        .unwrap();
    assert_eq!(inbox.state.view, ViewKey::Search);
    inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: Vec::new(),
            kind: EnvelopeListKind::Search,
        },
        &base(),
    );

    inbox.press(number, NotificationAction::Default);
    assert_eq!(inbox.state.view, ViewKey::Everything);
    inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: inbox.listed.clone(),
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );

    assert_eq!(inbox.state.open_id(), Some(mail.id));
}

#[test]
fn click_while_a_search_is_still_running_opens_the_row_on_screen() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    // As in GNOME, the rows stay until the results arrive.
    inbox
        .state
        .apply_intent(search_for("hello"), &base())
        .unwrap();
    assert!(inbox.state.list.find(mail.id).is_some());

    let out = inbox.press(number, NotificationAction::Default);

    assert_eq!(inbox.state.view, ViewKey::Search);
    assert_eq!(inbox.state.open_id(), Some(mail.id));
    assert_eq!(withdrawn(&out), [number]);
}

#[test]
fn mark_as_read_marks_the_row_and_takes_the_notification_down() {
    let mut inbox = Inbox::new();
    let open_before = inbox.state.open_id();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);

    let out = inbox.press(number, NotificationAction::MarkRead);

    assert!(sent_exactly(&out, vec![seen_command(mail.id)]));
    assert!(inbox.state.list.find(mail.id).unwrap().seen);
    assert_eq!(withdrawn(&out), [number]);
    assert!(!presents_the_window(&out), "stays in the background");
    assert_eq!(inbox.state.open_id(), open_before, "nothing else opens");
}

#[test]
fn mark_as_read_of_the_open_unread_message_redraws_the_reader() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    // A search's own first result opens without being marked read.
    inbox
        .state
        .apply_intent(search_for("hello"), &base())
        .unwrap();
    inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: vec![mail.clone()],
            kind: EnvelopeListKind::Search,
        },
        &base(),
    );
    assert_eq!(inbox.state.open_id(), Some(mail.id));
    assert!(!inbox.state.list.find(mail.id).unwrap().seen);

    let out = inbox.press(number, NotificationAction::MarkRead);

    assert!(sent_exactly(&out, vec![seen_command(mail.id)]));
    assert!(reader_patch(&out).is_some(), "the reader shows it read");
    assert_eq!(inbox.state.open_id(), Some(mail.id));
}

#[test]
fn mark_as_read_of_a_message_not_on_screen_tells_the_engine() {
    let sent_view = {
        let fixture = MockFixture::standard(base());
        special_folder(&fixture, 0, SpecialUse::Sent)
    };
    let mut inbox = Inbox::showing(ViewKey::Folder { id: sent_view });
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);

    let out = inbox.press(number, NotificationAction::MarkRead);

    assert!(sent_exactly(&out, vec![seen_command(mail.id)]));
    assert_eq!(withdrawn(&out), [number]);
}

#[test]
fn read_elsewhere_withdraws() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);

    let out = inbox.state.apply_intent(click(mail.id), &base()).unwrap();

    assert!(sent(&out, seen_command(mail.id)));
    assert_eq!(withdrawn(&out), [number]);
    let late = inbox.press(number, NotificationAction::MarkRead);
    assert!(
        late.commands.is_empty() && notify_calls(&late).is_empty(),
        "a button of a notification already gone does nothing"
    );
}

#[test]
fn read_in_another_app_withdraws() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    for envelope in inbox.listed.iter_mut() {
        if envelope.id == mail.id {
            envelope.seen = true;
        }
    }

    let out = inbox.deliver(&[]);

    assert_eq!(withdrawn(&out), [number]);
    assert!(
        !sent(&out, seen_command(mail.id)),
        "the engine knows already"
    );
}

#[test]
fn marking_a_selection_read_withdraws_each_of_its_notifications() {
    let mut inbox = Inbox::new();
    let first = inbox.mail("Sam", "sam@example.com", "One", "");
    let second = inbox.mail("Ada", "ada@example.com", "Two", "");
    let out = inbox.deliver(&[first.clone(), second.clone()]);
    let numbers: Vec<u32> = shown(&out).iter().map(|s| s.notification).collect();
    inbox
        .state
        .apply_intent(
            Intent::Select {
                ids: vec![first.id, second.id],
                mode: crate::contract::SelectMode::Replace,
            },
            &base(),
        )
        .unwrap();

    let out = inbox
        .state
        .apply_intent(
            Intent::SetSeen {
                target: Target::Selection,
                seen: true,
            },
            &base(),
        )
        .unwrap();

    let mut gone = withdrawn(&out);
    gone.sort_unstable();
    assert_eq!(gone, numbers);
}

#[test]
fn delete_marks_read_then_deletes_with_undo() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);

    let out = inbox.press(number, NotificationAction::Delete);

    let order: Vec<_> = out
        .commands
        .iter()
        .filter(|c| {
            matches!(
                c,
                UiCommand::SetFlag { .. } | UiCommand::DeleteMessages { .. }
            )
        })
        .map(json)
        .collect();
    assert_eq!(
        order,
        [
            json(&seen_command(mail.id)),
            json(&UiCommand::DeleteMessages { ids: vec![mail.id] })
        ]
    );
    assert_eq!(withdrawn(&out), [number]);
    assert!(
        inbox.state.list.find(mail.id).is_none(),
        "the row goes at once"
    );
    let toast = &inbox.toasts()[0];
    assert!(toast.undo);

    let undo = inbox.state.apply_intent(Intent::Undo, &base()).unwrap();
    assert!(sent(
        &undo,
        UiCommand::UndeleteMessage {
            id: mail.id,
            dest: inbox.inbox
        }
    ));
}

#[test]
fn delete_of_a_message_not_on_screen_still_has_undo() {
    let sent_view = {
        let fixture = MockFixture::standard(base());
        special_folder(&fixture, 0, SpecialUse::Sent)
    };
    let mut inbox = Inbox::showing(ViewKey::Folder { id: sent_view });
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    let rows_before: Vec<MessageId> = inbox.state.list.ids().collect();

    let out = inbox.press(number, NotificationAction::Delete);

    assert!(sent(&out, seen_command(mail.id)));
    assert!(sent(&out, UiCommand::DeleteMessages { ids: vec![mail.id] }));
    assert_eq!(inbox.state.list.ids().collect::<Vec<_>>(), rows_before);
    let undo = inbox.state.apply_intent(Intent::Undo, &base()).unwrap();
    assert!(sent(
        &undo,
        UiCommand::UndeleteMessage {
            id: mail.id,
            dest: inbox.inbox
        }
    ));
}

#[test]
fn delete_where_there_is_no_trash_asks_in_the_window_first() {
    let mut inbox = Inbox::new();
    let account = inbox.fixture.accounts[0].id;
    let trash = inbox.special(SpecialUse::Trash);
    let folders: Vec<Folder> = inbox.fixture.folders[0]
        .1
        .iter()
        .filter(|folder| folder.id != trash)
        .cloned()
        .collect();
    inbox
        .state
        .apply_event(SyncEvent::FoldersUpdated { account, folders }, &base());
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);

    let out = inbox.press(number, NotificationAction::Delete);

    assert!(presents_the_window(&out), "the question needs the window");
    assert!(inbox.state.snapshot(0, &base()).confirm.is_some());
    assert!(
        sent_exactly(&out, vec![seen_command(mail.id)]),
        "nothing erased yet"
    );
    assert_eq!(withdrawn(&out), [number]);
    let id = inbox.state.snapshot(0, &base()).confirm.unwrap().id;
    let yes = inbox
        .state
        .apply_intent(
            Intent::AnswerConfirm {
                id,
                accept: true,
                date: None,
                other: false,
            },
            &base(),
        )
        .unwrap();
    assert!(sent(
        &yes,
        UiCommand::ExpungeMessages { ids: vec![mail.id] }
    ));
}

#[test]
fn delete_from_a_notification_after_another_delete_takes_the_undo() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    let other = inbox.listed[1].id;
    inbox.state.apply_intent(click(other), &base()).unwrap();
    inbox.state.apply_intent(Intent::Delete, &base()).unwrap();
    assert!(inbox.state.removals.pending.contains_key(&other));

    inbox.press(number, NotificationAction::Delete);
    let undo = inbox.state.apply_intent(Intent::Undo, &base()).unwrap();

    assert!(sent(
        &undo,
        UiCommand::UndeleteMessage {
            id: mail.id,
            dest: inbox.inbox
        }
    ));
    assert!(
        !sent(
            &undo,
            UiCommand::UndeleteMessage {
                id: other,
                dest: inbox.inbox
            }
        ),
        "one Undo: the latest delete owns it"
    );
}

#[test]
fn copy_puts_the_code_on_the_clipboard_and_says_so() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Bank", "bank@example.com", CODE_SUBJECT, CODE_SNIPPET);
    let number = inbox.notified(&mail);

    let out = inbox.press(number, NotificationAction::Copy);

    assert_eq!(copied(&out), ["482193"]);
    assert_eq!(withdrawn(&out), [number]);
    assert!(out.commands.is_empty(), "nothing marked or deleted");
    let texts: Vec<_> = inbox.toasts().into_iter().map(|t| t.text).collect();
    assert_eq!(texts, ["Code copied"]);
}

#[test]
fn copy_with_cleanup_moves_to_trash_with_undo() {
    let mut inbox = Inbox::new();
    inbox.set(SettingChange::CleanupVerificationCodes(true));
    let mail = inbox.mail("Bank", "bank@example.com", CODE_SUBJECT, CODE_SNIPPET);
    let number = inbox.notified(&mail);

    let out = inbox.press(number, NotificationAction::Copy);

    assert_eq!(copied(&out), ["482193"]);
    assert!(sent_exactly(
        &out,
        vec![UiCommand::DeleteMessages { ids: vec![mail.id] }]
    ));
    inbox
        .state
        .apply_event(SyncEvent::EnvelopeRemoved { id: mail.id }, &base());
    let toast = &inbox.toasts()[0];
    assert_eq!(toast.text, "Code copied. Moved to Trash.");
    assert!(toast.undo);
}

#[test]
fn copy_with_cleanup_of_a_code_already_being_deleted_says_nothing_more() {
    let mut inbox = Inbox::new();
    inbox.set(SettingChange::CleanupVerificationCodes(true));
    let mail = inbox.mail("Bank", "bank@example.com", CODE_SUBJECT, CODE_SNIPPET);
    let number = inbox.notified(&mail);
    // Two rows selected: nothing opens, so nothing is marked read.
    let other = inbox.listed[1].id;
    inbox
        .state
        .apply_intent(
            Intent::Select {
                ids: vec![mail.id, other],
                mode: crate::contract::SelectMode::Replace,
            },
            &base(),
        )
        .unwrap();
    inbox.state.apply_intent(Intent::Delete, &base()).unwrap();
    let toasts_before = inbox.toasts();

    let out = inbox.press(number, NotificationAction::Copy);

    assert_eq!(copied(&out), ["482193"]);
    assert_eq!(withdrawn(&out), [number]);
    assert!(out.commands.is_empty(), "no second delete: {out:?}");
    assert_eq!(inbox.toasts(), toasts_before, "no \"Code copied\" over it");
}

#[test]
fn an_unknown_or_closed_notification_does_nothing() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);
    let before = inbox.state.snapshot(0, &base());

    let stranger = inbox.press(number + 100, NotificationAction::Delete);
    inbox.state.platform_event(
        PlatformEvent::Notification(NotificationEvent::Closed {
            notification: number,
        }),
        &base(),
    );
    let after_close = inbox.press(number, NotificationAction::Delete);

    for out in [&stranger, &after_close] {
        assert!(out.commands.is_empty() && out.effects.is_empty(), "{out:?}");
    }
    assert_eq!(inbox.state.snapshot(0, &base()), before);
}

#[test]
fn a_removed_message_takes_its_notification_down() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let number = inbox.notified(&mail);

    let out = inbox
        .state
        .apply_event(SyncEvent::EnvelopeRemoved { id: mail.id }, &base());

    assert_eq!(withdrawn(&out), [number]);
}

#[test]
fn unread_at_zero_withdraws_every_notification() {
    let mut inbox = Inbox::new();
    let account = inbox.fixture.accounts[0].id;
    let unread = |inbox: u32| SyncEvent::UnreadCounts {
        account,
        inbox,
        total: inbox,
    };
    inbox.state.apply_event(unread(2), &base());
    let first = inbox.mail("Sam", "sam@example.com", "One", "");
    inbox.notified(&first);

    let some_left = inbox.state.apply_event(unread(1), &base());
    let none_left = inbox.state.apply_event(unread(0), &base());

    assert!(notify_calls(&some_left).is_empty());
    assert_eq!(notify_calls(&none_left), [&NotifyCall::WithdrawAll]);
}

#[test]
fn an_accounts_first_count_of_zero_withdraws_nothing() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "One", "");
    inbox.notified(&mail);
    let account = inbox.fixture.accounts[0].id;

    let out = inbox.state.apply_event(
        SyncEvent::UnreadCounts {
            account,
            inbox: 0,
            total: 0,
        },
        &base(),
    );

    assert!(notify_calls(&out).is_empty());
}

#[test]
fn action_keys_are_the_fixed_set() {
    for (action, key, label) in [
        (NotificationAction::Default, "default", None),
        (NotificationAction::Copy, "copy", Some("Copy")),
        (
            NotificationAction::MarkRead,
            "mark-read",
            Some("Mark as read"),
        ),
        (NotificationAction::Delete, "delete", Some("Delete")),
    ] {
        assert_eq!(action.key(), key);
        assert_eq!(NotificationAction::from_key(key), Some(action));
        assert_eq!(action.label(), label);
    }
    for stranger in ["", "open", "Default", "copy ", "delete-all"] {
        assert_eq!(NotificationAction::from_key(stranger), None, "{stranger:?}");
    }
}

#[test]
fn conversation_mode_lists_notify_the_same() {
    let fixture = MockFixture::standard(base());
    let inbox_id = inbox_of(&fixture, 0).id;
    let settings = SettingsDto {
        message_list_mode: crate::contract::MessageListMode::Conversation,
        last_folder: Some(LastFolder::Folder { id: inbox_id }),
        ..SettingsDto::default()
    };
    let state = state_from(&fixture, settings);
    let mut inbox = Inbox::with(fixture, state, inbox_id);
    let baseline = inbox.state.apply_event(
        SyncEvent::ConversationsReplaced {
            conversations: alcedo_core::group_envelopes(&inbox.listed),
            kind: EnvelopeListKind::Folder(inbox_id),
        },
        &base(),
    );
    assert!(shown(&baseline).is_empty());
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");

    let out = inbox.state.apply_event(
        SyncEvent::ConversationsReplaced {
            conversations: alcedo_core::group_envelopes(
                &[inbox.listed.clone(), vec![mail.clone()]].concat(),
            ),
            kind: EnvelopeListKind::Folder(inbox_id),
        },
        &base(),
    );

    let titles: Vec<_> = shown(&out).iter().map(|s| s.title.clone()).collect();
    assert_eq!(titles, ["Sam"]);
}

#[test]
fn a_notification_opens_into_a_flat_extension_list_in_conversations_mode() {
    let fixture = MockFixture::standard(base());
    let inbox_id = inbox_of(&fixture, 0).id;
    let settings = SettingsDto {
        message_list_mode: crate::contract::MessageListMode::Conversation,
        last_folder: Some(LastFolder::Folder { id: inbox_id }),
        ..SettingsDto::default()
    };
    let state = state_from(&fixture, settings).with_extension_rules(vec![Box::new(Probe {
        views: vec![view(1, "Own")],
        ..Probe::default()
    })]);
    let mut inbox = Inbox::with(fixture, state, inbox_id);
    let conversations = |listed: &[Envelope]| SyncEvent::ConversationsReplaced {
        conversations: alcedo_core::group_envelopes(listed),
        kind: EnvelopeListKind::Folder(inbox_id),
    };
    inbox
        .state
        .apply_event(conversations(&inbox.listed), &base());
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    let listed = [inbox.listed.clone(), vec![mail.clone()]].concat();
    let delivered = inbox.state.apply_event(conversations(&listed), &base());
    let number = shown(&delivered)[0].notification;
    let own_view = ViewKey::Extension { id: list_id(1) };
    let select = |inbox: &mut Inbox| {
        let intent = Intent::SelectView { view: own_view };
        inbox.state.apply_intent(intent, &base()).unwrap();
    };

    // The click finds nothing in the view it is in, so it goes to Everything
    // and waits for that list; meanwhile the person opens the extension's view.
    select(&mut inbox);
    inbox.press(number, NotificationAction::Default);
    assert_eq!(inbox.state.view, ViewKey::Everything);
    select(&mut inbox);
    assert_eq!(inbox.state.open_id(), None);

    // The extension lists the mail flat although the setting groups: that
    // list is taken as it is, and it is the list the click was waiting for.
    // A newer row comes first: it is the one a list opens when nothing asks
    // for the mail.
    let mut newer = mail.clone();
    newer.id = MessageId(mail.id.0 + 1);
    newer.date = mail.date + chrono::Duration::hours(1);
    let flat = inbox.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: vec![mail.clone(), newer],
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );

    assert_eq!(inbox.state.open_id(), Some(mail.id));
    assert_eq!(withdrawn(&flat), [number]);
}

#[test]
fn quit_takes_the_shown_notifications_down_first() {
    let mut inbox = Inbox::new();
    let mail = inbox.mail("Sam", "sam@example.com", "Hello", "");
    inbox.notified(&mail);

    // From the app menu or the tray's Quit (task 6.3), as GNOME's
    // `notifications::clear_all` before the app ends.
    let out = inbox.state.apply_intent(Intent::Quit, &base()).unwrap();

    assert_eq!(notify_calls(&out), [&NotifyCall::WithdrawAll]);
    let last = out.effects.last();
    assert!(matches!(last, Some(Effect::Quit)), "{out:?}");
}
