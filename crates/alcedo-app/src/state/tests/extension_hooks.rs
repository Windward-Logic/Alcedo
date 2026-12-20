//! The hooks that tell extensions about contacts and the reader, ask them
//! about replies, Preferences groups and their own views' rows, and carry out
//! the notifications, drafts, toasts and date and time questions they ask
//! for. The new-mail notification one is tested in `notifying.rs`.

use std::sync::{Arc, Mutex};

use alcedo_core::{
    AccountId, ComposeDraft, ComposeFormat, Contact, ContactId, Envelope, EnvelopeListKind,
    ExtensionListId, ListUnsubscribe, SpecialUse, UiCommand,
};
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde_json::json;

use super::extensions::{list_id, saved_search, view};
use super::invites::meeting_open;
use super::session::{Session, select_rows};
use super::*;
use crate::contract::{
    BodyFormat, ComposerChange, ComposerDto, ConfirmDto, DateTimeChoice, DateTimeSummaryDto,
    ExtensionGroupDto, InviteStatus, MessageAction, PreferencesAction, PreferencesTab,
    RecipientField, ReplyMode, TimeChipDto, ToastDto,
};
use crate::extension_rules::{
    DateTimeAnswer, DateTimeChip, DateTimePreset, DateTimeQuestion, DateTimeSummary, ExtActionSpec,
    ExtNotification, ExtOutcome, ExtensionGroupSpec, ExtensionRefusal, ExtensionRules,
    SelectedMessage, SentFacts, UndoToast,
};
use crate::extension_views::MailViewSpec;
use crate::mock::mock_contacts;
use crate::state::desktop::notifying::{
    NotificationAction, NotificationEvent, NotificationRequest, NotifyCall,
};
use crate::state::desktop::window_state::MainWindowEvent;
use crate::state::desktop::{PlatformCall, PlatformEvent};

/// What a [`Probe`] was told.
#[derive(Default)]
pub(super) struct Told {
    contacts: Vec<Vec<String>>,
    reader: Vec<(Option<ExtensionListId>, Option<MessageId>)>,
    replies: Vec<(String, Option<ListUnsubscribe>)>,
}

/// An extension that records what these hooks say and answers as set.
#[derive(Default)]
pub(super) struct Probe {
    pub told: Arc<Mutex<Told>>,
    pub views: Vec<MailViewSpec>,
    pub approves: bool,
    pub holds_back: bool,
    pub groups: Vec<ExtensionGroupSpec>,
    /// Asked for on any page request.
    pub commands: Vec<UiCommand>,
}

impl ExtensionRules for Probe {
    fn name(&self) -> &'static str {
        "probe"
    }
    fn mail_views(&self) -> Vec<MailViewSpec> {
        self.views.clone()
    }
    fn contacts_changed(&mut self, contacts: &[Contact]) -> ExtOutcome {
        let emails = contacts.iter().map(|c| c.email.clone()).collect();
        self.told.lock().unwrap().contacts.push(emails);
        ExtOutcome::default()
    }
    fn reader_message_changed(
        &mut self,
        view: Option<ExtensionListId>,
        message: Option<&Envelope>,
    ) -> ExtOutcome {
        let id = message.map(|envelope| envelope.id);
        self.told.lock().unwrap().reader.push((view, id));
        ExtOutcome::default()
    }
    fn approve_contact_on_reply(
        &self,
        from: &str,
        list_unsubscribe: Option<&ListUnsubscribe>,
        _contacts: &[Contact],
    ) -> bool {
        let asked = (from.to_string(), list_unsubscribe.cloned());
        self.told.lock().unwrap().replies.push(asked);
        self.approves
    }
    fn allow_notification(&self, _envelope: &Envelope, _contacts: &[Contact]) -> bool {
        !self.holds_back
    }
    fn preferences_groups(&self) -> Vec<ExtensionGroupSpec> {
        self.groups.clone()
    }
    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, ExtensionRefusal> {
        Ok(ExtOutcome {
            commands: self.commands.clone(),
            ..ExtOutcome::default()
        })
    }
}

/// The first account's inbox, first row open, with `probe` installed.
fn session_with(probe: Probe) -> (Session, Arc<Mutex<Told>>) {
    let told = probe.told.clone();
    let mut session = Session::inbox();
    session.state = session.state.with_extension_rules(vec![Box::new(probe)]);
    (session, told)
}

#[test]
fn contacts_reach_the_extensions_when_they_change() {
    let (mut session, told) = session_with(Probe::default());
    let mut contact = mock_contacts(base()).0.remove(0);
    contact.id = ContactId(1);
    contact.email = "new@example.com".into();

    session.state.apply_event(
        SyncEvent::ContactsChanged {
            contacts: vec![contact],
            groups: Vec::new(),
        },
        &base(),
    );

    assert_eq!(told.lock().unwrap().contacts, [["new@example.com"]]);
}

#[test]
fn the_reader_tells_the_extensions_which_message_and_view() {
    let (mut session, told) = session_with(Probe {
        views: vec![saved_search(1, "is:starred")],
        ..Probe::default()
    });
    let last = |told: &Arc<Mutex<Told>>| std::mem::take(&mut told.lock().unwrap().reader);
    let (first, second) = (session.row(0), session.row(1));

    select_rows(&mut session, &[1]);
    assert_eq!(last(&told), [(None, Some(second))], "opened");

    select_rows(&mut session, &[0]);
    assert_eq!(last(&told), [(None, Some(first))], "changed");

    select_rows(&mut session, &[0, 1]);
    assert_eq!(last(&told), [(None, None)], "closed by a second row");

    session.apply(Intent::SelectView {
        view: ViewKey::Extension { id: list_id(1) },
    });
    assert_eq!(last(&told), [(Some(list_id(1)), None)], "the view alone");

    session.answer();
    let opened = session.row(0);
    assert_eq!(last(&told), [(Some(list_id(1)), Some(opened))]);
}

#[test]
fn outcome_commands_are_sent_as_the_apps_own() {
    let command = UiCommand::PromoteContact(ContactId(7));
    let (mut session, _) = session_with(Probe {
        commands: vec![command.clone()],
        ..Probe::default()
    });

    let out = session.apply(Intent::Extension {
        extension: "probe".into(),
        payload: json!({}),
    });

    assert_eq!(out.commands, [command]);
}

fn composer(session: &Session) -> ComposerDto {
    session
        .state
        .snapshot(0, &base())
        .composer
        .expect("a composer")
}

#[test]
fn a_reply_approves_the_sender_only_when_an_extension_says_so() {
    for (answer, is_forward, approves_sender) in [
        (None, false, false),
        (Some(false), false, false),
        (Some(true), false, true),
        (Some(true), true, false),
    ] {
        let (mut session, told) = match answer {
            Some(approves) => {
                let (session, told) = session_with(Probe {
                    approves,
                    ..Probe::default()
                });
                (session, Some(told))
            }
            None => (Session::inbox(), None),
        };
        session.state.settings.send_delay_seconds = 0;
        let id = session.row(0);
        let sender = session.state.list.find(id).unwrap().from[0].email.clone();

        session.apply(if is_forward {
            Intent::Forward { id }
        } else {
            Intent::Reply {
                id,
                mode: ReplyMode::Sender,
            }
        });
        session.answer();
        let composer = composer(&session).id;
        if is_forward {
            session.apply(Intent::RecipientAdd {
                id: composer,
                field: RecipientField::To,
                text: "pat@example.com".into(),
            });
        }
        let out = session.apply(Intent::Send { id: composer });

        let sent: Vec<Option<String>> = out
            .commands
            .iter()
            .filter_map(|command| match command {
                UiCommand::Send(draft) => Some(draft.approve_contact_email.clone()),
                _ => None,
            })
            .collect();
        let case = format!("{answer:?}, forward {is_forward}");
        assert_eq!(sent, [approves_sender.then(|| sender.clone())], "{case}");
        // The mail has no List-Unsubscribe header: the rules are told it is
        // empty, not that it is unknown.
        if let Some(told) = told
            && !is_forward
        {
            let empty = ListUnsubscribe {
                https: None,
                mailto: None,
                one_click: false,
            };
            assert_eq!(told.lock().unwrap().replies, [(sender, Some(empty))]);
        }
    }
}

#[test]
fn preferences_list_extension_groups_and_none_by_default() {
    let groups = |session: &Session| {
        let preferences = session.state.snapshot(0, &base()).preferences;
        preferences.expect("the window is open").extension_groups
    };
    let mut plain = Session::inbox();
    plain.apply(Intent::OpenPreferences);
    assert_eq!(groups(&plain), []);

    let (mut session, _) = session_with(Probe {
        groups: vec![ExtensionGroupSpec {
            id: "notify".into(),
            tab: PreferencesTab::General,
        }],
        ..Probe::default()
    });
    session.apply(Intent::OpenPreferences);
    assert_eq!(
        groups(&session),
        [ExtensionGroupDto {
            id: "probe:notify".into(),
            extension: "probe".into(),
            group: "notify".into(),
        }]
    );

    let id = session.state.snapshot(0, &base()).preferences.unwrap().id;
    session.apply(Intent::Preferences {
        id,
        action: PreferencesAction::ShowTab {
            tab: PreferencesTab::Appearance,
        },
    });
    assert_eq!(groups(&session), [], "only on its own tab");
}

/// What a [`Hooked`] extension was asked.
#[derive(Default)]
struct Asked {
    calls: Vec<String>,
    selections: Vec<(Option<ExtensionListId>, Vec<SelectedMessage>)>,
    /// What each message action was run with.
    ran_with: Vec<Vec<SelectedMessage>>,
    /// What each sent toast button press was told.
    sent: Vec<SentFacts>,
}

/// An extension with one view and one action, whose hooks record the call and
/// answer with the outcomes the test queued, in order.
#[derive(Clone, Default)]
struct Hooked {
    asked: Arc<Mutex<Asked>>,
    outcomes: Arc<Mutex<Vec<ExtOutcome>>>,
    views: Vec<MailViewSpec>,
    takes_rows: bool,
    sent_button: bool,
}

impl Hooked {
    fn with_view(handles_delete: bool) -> Self {
        Self {
            views: vec![MailViewSpec {
                handles_delete,
                ..view(1, "Own")
            }],
            ..Self::default()
        }
    }

    fn note(&self, call: String) -> ExtOutcome {
        self.asked.lock().unwrap().calls.push(call);
        let mut outcomes = self.outcomes.lock().unwrap();
        if outcomes.is_empty() {
            ExtOutcome::default()
        } else {
            outcomes.remove(0)
        }
    }

    fn will_answer(&self, outcome: ExtOutcome) {
        self.outcomes.lock().unwrap().push(outcome);
    }

    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap().calls)
    }

    /// Put it into `session` in place of the extensions there.
    fn install(&self, session: &mut Session) {
        let state = std::mem::replace(
            &mut session.state,
            AppState::new(config(), SettingsDto::default()),
        );
        session.state = state.with_extension_rules(vec![Box::new(self.clone())]);
    }

    /// Have it answer a request from its page with `outcome`.
    fn ask_from_page(&self, session: &mut Session, outcome: ExtOutcome) -> Outcome {
        self.will_answer(outcome);
        let out = session.apply(Intent::Extension {
            extension: "hooked".into(),
            payload: json!({}),
        });
        self.calls();
        out
    }
}

impl ExtensionRules for Hooked {
    fn name(&self) -> &'static str {
        "hooked"
    }
    fn mail_views(&self) -> Vec<MailViewSpec> {
        self.views.clone()
    }
    fn message_actions(&self) -> Vec<ExtActionSpec> {
        vec![ExtActionSpec {
            id: "act".into(),
            label: "Act".into(),
            needs_one_message: false,
        }]
    }
    fn message_action_enabled(
        &self,
        _action: &str,
        view: Option<ExtensionListId>,
        selection: &[SelectedMessage],
    ) -> bool {
        let asked = (view, selection.to_vec());
        self.asked.lock().unwrap().selections.push(asked);
        view == Some(list_id(1))
    }
    fn run_message_action_with(&mut self, id: &str, selection: &[SelectedMessage]) -> ExtOutcome {
        self.asked.lock().unwrap().ran_with.push(selection.to_vec());
        self.note(format!("run {id}"))
    }
    fn delete_in_view(&mut self, _view: ExtensionListId, ids: &[MessageId]) -> Option<ExtOutcome> {
        let outcome = self.note(format!("delete {}", ids.len()));
        self.takes_rows.then_some(outcome)
    }
    fn activate_in_view(&mut self, _view: ExtensionListId, id: MessageId) -> Option<ExtOutcome> {
        let outcome = self.note(format!("activate {}", id.0));
        self.takes_rows.then_some(outcome)
    }
    fn sent_toast_action(&self, _sent: &SentFacts) -> Option<ExtActionSpec> {
        self.sent_button.then(|| ExtActionSpec {
            id: "after".into(),
            label: "After send".into(),
            needs_one_message: false,
        })
    }
    fn run_sent_toast_action(&mut self, action: &str, sent: &SentFacts) -> ExtOutcome {
        let is_known = !sent.message_id_hdr.is_empty();
        self.asked.lock().unwrap().sent.push(sent.clone());
        self.note(format!("sent {action} {:?} {is_known}", sent.account))
    }
    fn describe_date_time(
        &self,
        token: &serde_json::Value,
        chosen: NaiveDateTime,
    ) -> Option<DateTimeSummary> {
        Some(DateTimeSummary {
            text: format!("{token} {chosen}"),
            is_refused: chosen.year() < 2030,
        })
    }
    fn answered(&mut self, token: serde_json::Value, answer: DateTimeAnswer) -> ExtOutcome {
        self.note(format!("answered {token} {answer:?}"))
    }
    fn undo(&mut self, payload: serde_json::Value) -> ExtOutcome {
        self.note(format!("undo {payload}"))
    }
    fn on_web_intent(
        &mut self,
        _payload: serde_json::Value,
    ) -> Result<ExtOutcome, ExtensionRefusal> {
        Ok(self.note("page".into()))
    }
}

/// The inbox with `hooked` installed.
fn inbox_with(hooked: &Hooked) -> Session {
    let mut session = Session::inbox();
    hooked.install(&mut session);
    session
}

/// Show the extension's view, filled with the first three rows of the inbox.
fn open_own_view(session: &mut Session) {
    let envelopes: Vec<Envelope> = (0..3)
        .map(|row| session.state.list.get(row).expect("a row").clone())
        .collect();
    session.apply(Intent::SelectView {
        view: ViewKey::Extension { id: list_id(1) },
    });
    session.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes,
            kind: EnvelopeListKind::Extension(list_id(1)),
        },
        &base(),
    );
}

/// Whether the row menu offers "Act" enabled.
fn act_is_enabled(session: &mut Session) -> bool {
    let id = session.row(0);
    session.apply(Intent::OpenRowMenu { id });
    session
        .state
        .menu_dto()
        .expect("a row menu")
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .find(|item| item.action == "ext:hooked:act")
        .expect("the extension's item")
        .enabled
}

#[test]
fn message_actions_follow_the_extensions_enabled_rule() {
    let hooked = Hooked::with_view(false);
    let mut session = inbox_with(&hooked);
    let run = Intent::RunAction {
        id: "ext:hooked:act".into(),
    };

    assert!(!act_is_enabled(&mut session));
    let refused = session.state.apply_intent(run.clone(), &base());
    assert_eq!(refused.err(), Some(IntentError::UnknownAction));
    let row = session.state.list.get(0).expect("a row");
    let facts = SelectedMessage {
        id: row.id,
        folder_role: Some(SpecialUse::Inbox),
        thread_id: row.thread_id,
        has_message_id: false,
    };
    let last = hooked.asked.lock().unwrap().selections.pop();
    assert_eq!(last, Some((None, vec![facts])));

    open_own_view(&mut session);
    assert!(act_is_enabled(&mut session));
    session.apply(run);
    assert_eq!(hooked.calls(), ["run act"]);
}

#[test]
fn a_message_action_gets_the_selection_it_was_enabled_for() {
    let hooked = Hooked::with_view(false);
    let mut session = inbox_with(&hooked);
    open_own_view(&mut session);
    assert!(act_is_enabled(&mut session));
    let row = session.state.list.get(0).expect("a row");
    let thread = row.thread_id;
    let id = row.id;

    session.apply(Intent::RunAction {
        id: "ext:hooked:act".into(),
    });

    assert_eq!(hooked.calls(), ["run act"]);
    let asked = hooked.asked.lock().unwrap();
    let ran = asked.ran_with.last().expect("the action ran");
    assert_eq!(
        asked.selections.last().map(|(_, selection)| selection),
        Some(ran),
        "the same facts the enabled check saw"
    );
    assert_eq!(
        ran.iter()
            .map(|message| (message.id, message.thread_id))
            .collect::<Vec<_>>(),
        [(id, thread)]
    );
}

fn deletes(out: &Outcome) -> bool {
    out.commands
        .iter()
        .any(|command| matches!(command, UiCommand::DeleteMessages { .. }))
}

#[test]
fn delete_in_an_extension_view_goes_to_its_owner_only_when_it_handles_delete() {
    // (in its view, handles_delete, takes the rows) -> (asked, app deletes)
    for (in_view, handles, takes, asked, app_deletes) in [
        (false, true, true, false, true),
        (true, false, true, false, true),
        (true, true, false, true, true),
        (true, true, true, true, false),
    ] {
        let case = format!("in view {in_view}, handles {handles}, takes {takes}");
        let hooked = Hooked {
            takes_rows: takes,
            ..Hooked::with_view(handles)
        };
        let mut session = inbox_with(&hooked);
        if in_view {
            open_own_view(&mut session);
        }
        select_rows(&mut session, &[0]);
        let row = session.row(0);
        hooked.calls();

        let out = session.apply(Intent::Delete);

        let wanted: &[&str] = if asked { &["delete 1"] } else { &[] };
        assert_eq!(hooked.calls(), wanted, "{case}");
        assert_eq!(deletes(&out), app_deletes, "{case}");
        assert!(!session.ids().contains(&row), "the row leaves: {case}");
    }

    // As in GNOME, such a view offers no permanent delete.
    let mut session = inbox_with(&Hooked::with_view(true));
    open_own_view(&mut session);
    select_rows(&mut session, &[0]);
    let out = session.apply(Intent::DeletePermanently);
    assert!(out.commands.is_empty());
    assert_eq!(session.question(), None);
}

/// Whether the row menu offers Delete Permanently enabled.
fn delete_permanently_is_enabled(session: &mut Session) -> bool {
    let id = session.row(0);
    session.apply(Intent::OpenRowMenu { id });
    session
        .state
        .menu_dto()
        .expect("a row menu")
        .sections
        .iter()
        .flat_map(|section| &section.items)
        .find(|item| item.action == "win.mail-delete-permanently")
        .expect("the item")
        .enabled
}

#[test]
fn delete_permanently_is_off_in_a_view_that_handles_delete() {
    // (in its view, handles_delete) -> enabled
    for (in_view, handles, enabled) in [
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        let mut session = inbox_with(&Hooked::with_view(handles));
        if in_view {
            open_own_view(&mut session);
        }
        select_rows(&mut session, &[0]);
        assert_eq!(
            delete_permanently_is_enabled(&mut session),
            enabled,
            "in view {in_view}, handles {handles}"
        );
    }
}

#[test]
fn activating_a_row_of_an_extension_view_asks_its_owner() {
    // (in its view, takes the row) -> (asked, a window opens)
    for (in_view, takes, asked, window) in [
        (false, true, false, true),
        (true, false, true, true),
        (true, true, true, false),
    ] {
        let case = format!("in view {in_view}, takes {takes}");
        let hooked = Hooked {
            takes_rows: takes,
            ..Hooked::with_view(false)
        };
        let mut session = inbox_with(&hooked);
        if in_view {
            open_own_view(&mut session);
        }
        let id = session.row(1);
        hooked.calls();

        let out = session.apply(Intent::Message {
            id,
            action: MessageAction::OpenWindow,
        });

        let wanted: Vec<String> = asked
            .then(|| format!("activate {}", id.0))
            .into_iter()
            .collect();
        assert_eq!(hooked.calls(), wanted, "{case}");
        let opened = out
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::ShowMessageWindow { .. }));
        assert_eq!(opened, window, "{case}");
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

fn shown_notification(out: &Outcome) -> NotificationRequest {
    notify_calls(out)
        .into_iter()
        .find_map(|call| match call {
            NotifyCall::Show(request) => Some(request.clone()),
            _ => None,
        })
        .expect("a notification")
}

fn notify_about(open_message: Option<MessageId>) -> ExtOutcome {
    ExtOutcome {
        notify: Some(ExtNotification {
            title: "Woken".into(),
            body: "About this".into(),
            open_message,
            tag: "wake".into(),
            shown_while_attended: false,
        }),
        ..ExtOutcome::default()
    }
}

#[test]
fn an_extension_notification_opens_its_message() {
    // It would hold back new mail, which does not apply to its own notices.
    let hooked = Hooked::with_view(false);
    let mut session = inbox_with(&hooked);
    let target = session.row(2);

    let out = hooked.ask_from_page(&mut session, notify_about(Some(target)));
    let first = shown_notification(&out);
    assert_eq!(
        (first.title.as_str(), first.body.as_str()),
        ("Woken", "About this")
    );
    assert!(first.actions.is_empty());

    // A newer one with the same tag takes its place.
    let out = hooked.ask_from_page(&mut session, notify_about(Some(target)));
    let second = shown_notification(&out);
    assert_eq!(
        notify_calls(&out)[0],
        &NotifyCall::Withdraw {
            notification: first.notification
        }
    );

    // An empty inbox takes new mail's notifications down, not this one.
    let account = session.state.accounts[0].id;
    for inbox in [1, 0] {
        let counts = SyncEvent::UnreadCounts {
            account,
            inbox,
            total: inbox,
        };
        let out = session.state.apply_event(counts, &base());
        assert!(notify_calls(&out).is_empty());
    }

    let out = session.state.platform_event(
        PlatformEvent::Notification(NotificationEvent::Action {
            notification: second.notification,
            action: NotificationAction::Default,
        }),
        &base(),
    );
    assert_eq!(session.selected(), [target]);
    assert_eq!(
        notify_calls(&out),
        [&NotifyCall::Withdraw {
            notification: second.notification
        }]
    );
    let log = session.apply(Intent::OpenActivityLog);
    assert!(!log.patches.is_empty());
    let entries = session.state.snapshot(0, &base()).activity.unwrap().entries;
    assert!(entries.iter().any(|entry| entry.title == "Woken"));

    // At the main window the log has it and nothing pops up.
    session.state.platform_event(
        PlatformEvent::Window(MainWindowEvent::Focused { focused: true }),
        &base(),
    );
    let out = hooked.ask_from_page(&mut session, notify_about(None));
    assert!(notify_calls(&out).is_empty());
}

#[test]
fn a_notice_that_asks_for_it_shows_while_the_window_is_in_front() {
    let hooked = Hooked::with_view(false);
    let mut session = inbox_with(&hooked);
    session.state.platform_event(
        PlatformEvent::Window(MainWindowEvent::Focused { focused: true }),
        &base(),
    );

    let mut asked = notify_about(None);
    let notice = asked.notify.as_mut().expect("a notice");
    notice.shown_while_attended = true;
    let out = hooked.ask_from_page(&mut session, asked);

    assert_eq!(shown_notification(&out).title, "Woken");
}

fn draft_for(account: AccountId) -> ComposeDraft {
    serde_json::from_value(json!({
        "account_id": account,
        "to": ["kept@example.com"],
        "cc": [],
        "bcc": [],
        "subject": "Kept",
        "body_text": "The whole text",
        "format": ComposeFormat::Plain,
        "request_mdn": false,
        "tracking_pixel_url": null,
    }))
    .expect("a draft")
}

#[test]
fn an_extension_can_open_a_whole_draft() {
    let hooked = Hooked::default();
    let mut session = inbox_with(&hooked);
    let second = session.state.accounts[1].id;
    // A message being written is not lost to it.
    session.apply(Intent::ComposeNew { to: None });
    let written = composer(&session).id;
    session.apply(Intent::ComposerEdit {
        id: written,
        change: ComposerChange::Subject {
            value: "Half done".into(),
        },
    });

    let mut kept_aside = Vec::new();
    for (account, opens_in) in [
        (second, second),
        // An account that is gone: another takes it.
        (AccountId(uuid::Uuid::nil()), session.state.accounts[0].id),
    ] {
        let out = hooked.ask_from_page(
            &mut session,
            ExtOutcome {
                open_draft: Some(draft_for(account)),
                ..ExtOutcome::default()
            },
        );
        let open = composer(&session);
        assert_eq!(open.account, opens_in);
        assert_eq!(open.subject, "Kept");
        assert_eq!(open.body, "The whole text");
        assert_eq!(open.to.chips[0].text, "kept@example.com");
        assert!(
            out.effects
                .iter()
                .any(|effect| matches!(effect, Effect::SaveLocalDraft { .. })),
            "written down at once"
        );
        kept_aside.extend(saved_to_drafts(&out));
    }
    assert_eq!(kept_aside, ["Half done", "Kept"]);
}

/// The subjects of the messages `out` puts in the Drafts folder.
fn saved_to_drafts(out: &Outcome) -> Vec<String> {
    out.commands
        .iter()
        .filter_map(|command| match command {
            UiCommand::SaveImapDraft(draft) => Some(draft.subject.clone()),
            _ => None,
        })
        .collect()
}

fn undo_outcome(payload: i64) -> ExtOutcome {
    ExtOutcome {
        undo_toast: Some(UndoToast {
            text: "Put away".into(),
            payload: json!(payload),
        }),
        ..ExtOutcome::default()
    }
}

fn toasts_saying(session: &Session, text: &str) -> Vec<ToastDto> {
    session
        .toasts()
        .into_iter()
        .filter(|toast| toast.text.starts_with(text))
        .collect()
}

#[test]
fn an_extension_undo_toast_runs_its_undo() {
    let hooked = Hooked::default();
    let mut session = inbox_with(&hooked);
    hooked.ask_from_page(&mut session, undo_outcome(1));
    hooked.ask_from_page(&mut session, undo_outcome(2));
    // The same words twice: each keeps its own Undo.
    let toasts = toasts_saying(&session, "Put away");
    assert_eq!(toasts.len(), 2);
    assert!(
        toasts
            .iter()
            .all(|toast| toast.undo && toast.action_label.is_none())
    );

    session.apply(Intent::ToastAction { id: toasts[0].id });
    assert!(hooked.calls().is_empty(), "Undo is not the other button");
    session.apply(Intent::UndoToast { id: toasts[0].id });
    session.apply(Intent::UndoToast { id: toasts[0].id });

    assert_eq!(hooked.calls(), ["undo 1"], "once");
    assert_eq!(toasts_saying(&session, "Put away").len(), 1);
}

/// Send a new message without a delay and let the engine answer.
fn send_one(session: &mut Session) {
    session.state.settings.send_delay_seconds = 0;
    session.apply(Intent::ComposeNew { to: None });
    let id = composer(session).id;
    session.apply(Intent::RecipientAdd {
        id,
        field: RecipientField::To,
        text: "bob@example.com".into(),
    });
    session.apply(Intent::ComposerEdit {
        id,
        change: ComposerChange::Subject {
            value: "Plans".into(),
        },
    });
    session.apply(Intent::ComposerBody {
        id,
        body: "See you".into(),
        format: BodyFormat::Plain,
    });
    session.apply(Intent::Send { id });
    session.answer();
}

#[test]
fn the_sent_toast_offers_an_extensions_action() {
    for offers in [false, true] {
        let hooked = Hooked {
            sent_button: offers,
            ..Hooked::default()
        };
        let mut session = inbox_with(&hooked);
        let account = session.state.accounts[0].id;

        send_one(&mut session);

        let toast = toasts_saying(&session, "Message sent").remove(0);
        assert_eq!(
            toast.action_label.as_deref(),
            offers.then_some("After send")
        );
        hooked.calls();
        session.apply(Intent::ToastAction { id: toast.id });
        let wanted: Vec<String> = offers
            .then(|| format!("sent after {account:?} true"))
            .into_iter()
            .collect();
        assert_eq!(hooked.calls(), wanted);
    }
}

/// How a message sent in a test was started.
#[derive(Clone, Copy, Debug)]
enum Written {
    New,
    Reply,
    Forward,
}

/// Write a message the way `how` says (an answer is to the first row) and send
/// it without a delay.
fn send_written(session: &mut Session, how: Written) {
    let row = session.row(0);
    match how {
        Written::New => return send_one(session),
        Written::Reply => session.apply(Intent::Reply {
            id: row,
            mode: ReplyMode::Sender,
        }),
        Written::Forward => session.apply(Intent::Forward { id: row }),
    };
    session.state.settings.send_delay_seconds = 0;
    let id = composer(session).id;
    session.apply(Intent::RecipientAdd {
        id,
        field: RecipientField::To,
        text: "bob@example.com".into(),
    });
    session.apply(Intent::ComposerBody {
        id,
        body: "Thanks".into(),
        format: BodyFormat::Plain,
    });
    session.apply(Intent::Send { id });
    session.answer();
}

#[test]
fn the_sent_toast_carries_the_thread_of_a_reply() {
    let hooked = Hooked {
        sent_button: true,
        ..Hooked::default()
    };
    let mut session = inbox_with(&hooked);
    let thread = session
        .state
        .list
        .find(session.row(0))
        .expect("a row")
        .thread_id;
    // (how it was written, the thread the toast is told)
    for (how, wanted) in [
        (Written::New, None),
        (Written::Reply, Some(thread)),
        (Written::Forward, Some(thread)),
    ] {
        send_written(&mut session, how);
        let toast = toasts_saying(&session, "Message sent")
            .pop()
            .expect("a toast");
        session.apply(Intent::ToastAction { id: toast.id });
        let told = hooked.asked.lock().unwrap().sent.pop().expect("told");
        assert_eq!(told.thread_id, wanted, "{how:?}");
    }
}

fn date_time_question(composer: Option<u32>, message: Option<&str>) -> ExtOutcome {
    ExtOutcome {
        ask_date_time: Some(DateTimeQuestion {
            heading: "When?".into(),
            confirm_label: "Set".into(),
            message: message.map(str::to_string),
            presets: vec![DateTimePreset {
                label: "Monday".into(),
                at: Utc.with_ymd_and_hms(2030, 1, 7, 8, 0, 0).unwrap(),
            }],
            default: NaiveDate::from_ymd_opt(2030, 1, 2)
                .and_then(|date| date.and_hms_opt(8, 0, 0))
                .unwrap(),
            time_chips: Vec::new(),
            summary: None,
            composer,
            token: json!("token"),
        }),
        ..ExtOutcome::default()
    }
}

/// The questions on screen: the main window's, each composer window's and
/// each message window's.
fn questions(session: &Session) -> [Option<ConfirmDto>; 3] {
    let snapshot = session.state.snapshot(0, &base());
    [
        snapshot.confirm,
        snapshot
            .windows
            .into_iter()
            .find_map(|window| window.confirm.map(|confirm| *confirm)),
        snapshot
            .message_windows
            .into_iter()
            .find_map(|window| window.confirm),
    ]
}

/// Which of [`questions`] is open, and it.
fn only_question(session: &Session) -> (usize, ConfirmDto) {
    let mut open: Vec<_> = questions(session)
        .into_iter()
        .enumerate()
        .filter_map(|(place, question)| Some((place, question?)))
        .collect();
    assert_eq!(open.len(), 1, "one question");
    open.remove(0)
}

fn pick(session: &mut Session, id: u32, choice: DateTimeChoice) -> Result<(), IntentError> {
    session
        .state
        .apply_intent(Intent::AnswerDateTime { id, choice }, &base())
        .map(|_| ())
}

fn typed(date: &str, time: &str) -> DateTimeChoice {
    DateTimeChoice::Custom {
        date: date.into(),
        time: time.into(),
    }
}

#[test]
fn a_date_time_question_lands_in_the_window_that_asked() {
    const MAIN: usize = 0;
    const COMPOSER: usize = 1;
    const MESSAGE: usize = 2;

    // Asked in the main window, with its presets and starting values.
    let hooked = Hooked::default();
    let mut session = inbox_with(&hooked);
    hooked.ask_from_page(&mut session, date_time_question(None, None));
    let (place, asked) = only_question(&session);
    assert_eq!(place, MAIN);
    let date = asked.date.expect("a date field");
    let time = date.time.expect("a time field");
    assert_eq!(
        (date.value.as_str(), time.value.as_str()),
        ("2030-01-02", "08:00")
    );
    assert_eq!(time.presets, ["Monday"]);

    // What cannot be read keeps it open and reaches no rule.
    for choice in [
        DateTimeChoice::Preset { index: 1 },
        typed("2030-02-30", "08:00"),
        typed("2030-01-02", "8 o'clock"),
    ] {
        assert_eq!(
            pick(&mut session, asked.id, choice),
            Err(IntentError::InvalidDate)
        );
    }
    assert!(hooked.calls().is_empty());

    // A refusal by the rules asks again, with the reason.
    hooked.will_answer(date_time_question(None, Some("Too early")));
    pick(&mut session, asked.id, typed("2030-01-02", "07:05")).unwrap();
    assert_eq!(
        hooked.calls(),
        [r#"answered "token" Custom(2030-01-02T07:05:00)"#]
    );
    let (place, again) = only_question(&session);
    assert_eq!((place, again.body.as_str()), (MAIN, "Too early"));
    pick(&mut session, again.id, DateTimeChoice::Preset { index: 0 }).unwrap();
    assert_eq!(
        hooked.calls(),
        [r#"answered "token" Preset(2030-01-07T08:00:00Z)"#]
    );
    assert_eq!(questions(&session), [None, None, None]);

    // Cancel ends it without telling the rules.
    hooked.ask_from_page(&mut session, date_time_question(None, None));
    session.reply(false);
    assert!(hooked.calls().is_empty());
    assert_eq!(questions(&session), [None, None, None]);

    // One that names a composer in a window of its own is asked there.
    session.apply(Intent::ComposeNew { to: None });
    let written = composer(&session).id;
    session.apply(Intent::PopOut { id: written });
    hooked.ask_from_page(&mut session, date_time_question(Some(written), None));
    assert_eq!(only_question(&session).0, COMPOSER);

    // A button pressed in a message window asks in that window.
    let hooked = Hooked {
        sent_button: true,
        ..Hooked::default()
    };
    let (mut session, _recorder, invite) = meeting_open(0);
    hooked.install(&mut session);
    session.apply(Intent::Message {
        id: invite,
        action: MessageAction::OpenWindow,
    });
    session.apply(Intent::Message {
        id: invite,
        action: MessageAction::InviteReply {
            status: InviteStatus::Declined,
        },
    });
    session.answer();
    let sent = session
        .toasts()
        .into_iter()
        .find(|toast| toast.action_label.is_some())
        .expect("the sent toast's button");
    assert_eq!(sent.message_window, Some(invite));
    hooked.will_answer(date_time_question(None, None));
    session.apply(Intent::ToastAction { id: sent.id });
    let (place, asked) = only_question(&session);
    assert_eq!(place, MESSAGE);
    pick(&mut session, asked.id, DateTimeChoice::Preset { index: 0 }).unwrap();
    assert_eq!(questions(&session), [None, None, None]);
}

fn describe(session: &mut Session, id: u32, date: &str, time: &str) -> Outcome {
    session.apply(Intent::DescribeDateTime {
        id,
        date: date.into(),
        time: time.into(),
    })
}

/// The line under the fields of the one open question.
fn summary(session: &Session) -> Option<DateTimeSummaryDto> {
    let (_, question) = only_question(session);
    question.date?.time?.summary
}

/// A question in the main window.
fn asked_in_main() -> (Hooked, Session, u32) {
    let hooked = Hooked::default();
    let mut session = inbox_with(&hooked);
    hooked.ask_from_page(&mut session, date_time_question(None, None));
    let id = only_question(&session).1.id;
    (hooked, session, id)
}

#[test]
fn describing_a_time_updates_the_open_question() {
    let hooked = Hooked::default();
    let mut session = inbox_with(&hooked);
    let mut outcome = date_time_question(None, None);
    let question = outcome.ask_date_time.as_mut().expect("a question");
    question.time_chips = vec![DateTimeChip {
        label: "Evening".into(),
        time: chrono::NaiveTime::from_hms_opt(18, 0, 0).unwrap(),
    }];
    question.summary = Some(DateTimeSummary {
        text: "The default".into(),
        is_refused: false,
    });
    hooked.ask_from_page(&mut session, outcome);
    let asked = only_question(&session).1;
    let time = asked.date.and_then(|date| date.time).expect("a time field");
    assert_eq!(
        time.chips,
        [TimeChipDto {
            label: "Evening".into(),
            value: "18:00".into()
        }]
    );
    assert_eq!(time.summary.expect("a summary").text, "The default");

    let out = describe(&mut session, asked.id, "2031-03-04", "18:00");
    assert_eq!(
        summary(&session),
        Some(DateTimeSummaryDto {
            text: r#""token" 2031-03-04 18:00:00"#.into(),
            is_refused: false,
        })
    );
    assert!(matches!(
        out.patches.as_slice(),
        [PatchKind::Confirm { confirm: Some(shown) }] if shown.id == asked.id
    ));
}

#[test]
fn a_time_the_rules_refuse_is_marked() {
    let (_hooked, mut session, id) = asked_in_main();
    describe(&mut session, id, "2029-03-04", "18:00");
    assert!(summary(&session).expect("a summary").is_refused);
}

#[test]
fn an_answered_question_is_not_described() {
    let (_hooked, mut session, id) = asked_in_main();
    pick(&mut session, id, DateTimeChoice::Preset { index: 0 }).unwrap();
    let out = describe(&mut session, id, "2031-03-04", "18:00");
    assert!(out.patches.is_empty());
    assert_eq!(questions(&session), [None, None, None]);
}

#[test]
fn a_half_typed_date_clears_the_summary() {
    let (_hooked, mut session, id) = asked_in_main();
    describe(&mut session, id, "2031-03-04", "18:00");
    assert!(summary(&session).is_some());
    let out = describe(&mut session, id, "2031-03-", "18:00");
    assert_eq!(summary(&session), None);
    assert_eq!(out.patches.len(), 1);
}

#[test]
fn a_question_in_a_composer_window_is_updated_there() {
    const COMPOSER: usize = 1;
    let hooked = Hooked::default();
    let mut session = inbox_with(&hooked);
    session.apply(Intent::ComposeNew { to: None });
    let written = composer(&session).id;
    session.apply(Intent::PopOut { id: written });
    hooked.ask_from_page(&mut session, date_time_question(Some(written), None));
    let (place, asked) = only_question(&session);
    assert_eq!(place, COMPOSER);

    let out = describe(&mut session, asked.id, "2031-03-04", "18:00");

    assert!(summary(&session).is_some());
    assert!(matches!(
        out.patches.as_slice(),
        [PatchKind::ComposerWindow { id, .. }] if *id == written
    ));
}
