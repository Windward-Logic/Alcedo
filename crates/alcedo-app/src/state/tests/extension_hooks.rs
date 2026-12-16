//! The hooks that tell extensions about contacts and the reader, and ask them
//! about replies and Preferences groups. The notification one is tested in
//! `notifying.rs`.

use std::sync::{Arc, Mutex};

use alcedo_core::{Contact, ContactId, Envelope, ExtensionListId, ListUnsubscribe, UiCommand};
use serde_json::json;

use super::extensions::{list_id, saved_search};
use super::session::{Session, select_rows};
use super::*;
use crate::contract::{
    ComposerDto, ExtensionGroupDto, PreferencesAction, PreferencesTab, RecipientField, ReplyMode,
};
use crate::extension_rules::{ExtOutcome, ExtensionGroupSpec, ExtensionRefusal, ExtensionRules};
use crate::extension_views::MailViewSpec;
use crate::mock::mock_contacts;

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
