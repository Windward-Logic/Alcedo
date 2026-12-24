//! New mail arriving in the demo, for the new-mail checks (notifications,
//! the badge): a test asks for one [`MockDelivery`] at a time, and the engine
//! puts that mail in the first account's Inbox and says so the way the real
//! engine does when a sync finds new mail (`mailbox_sync.rs`
//! `emit_folder_envelopes`): the account's folders (their unread counts
//! moved), the Inbox's whole list again, then every account's unread counts.
//!
//! The real engine also sends each Inbox whole once at start, after its first
//! sync; the mock does not (the app asks for the unified inbox). A new-mail
//! rule (GNOME's `observe_inbox_batch`) takes a folder's first whole list as
//! what was already there, so a delivery would never be new. The first
//! delivery to an Inbox therefore sends its list as it was first.
//!
//! The desktop's debug builds feed these from a folder the e2e test writes
//! (`ALCEDO_E2E_DELIVER`); the engine itself reads no file.

use std::str::FromStr;

use alcedo_core::{Address, Envelope, SpecialUse, SyncEvent};

use super::EngineState;
use crate::mock::{BLOCKED_CONTACT_EMAIL, BLOCKED_CONTACT_NAME, mock_thread_id};
use crate::mock_rich::MockBody;

/// Which new mail arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MockDelivery {
    /// From an approved contact of the demo address book.
    Contact,
    /// A sign-in code, which a notification offers to copy.
    VerificationCode,
    /// From the demo's blocked sender, which GNOME never notifies about.
    BlockedSender,
    /// From an address that is no contact of the demo address book.
    NewSender,
}

impl FromStr for MockDelivery {
    type Err = UnknownDelivery;

    /// The words an e2e test names a delivery with: `contact`, `code`,
    /// `blocked`, `stranger`.
    fn from_str(word: &str) -> Result<Self, Self::Err> {
        match word {
            "contact" => Ok(Self::Contact),
            "code" => Ok(Self::VerificationCode),
            "blocked" => Ok(Self::BlockedSender),
            "stranger" => Ok(Self::NewSender),
            _ => Err(UnknownDelivery),
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a demo delivery (contact, code, blocked or stranger)")]
pub struct UnknownDelivery;

/// What a delivered mail says.
struct DeliveredMail {
    from_name: &'static str,
    from_email: &'static str,
    subject: &'static str,
    snippet: &'static str,
}

impl MockDelivery {
    fn mail(self) -> DeliveredMail {
        match self {
            // Carol is an approved contact in `mock_contacts`.
            Self::Contact => DeliveredMail {
                from_name: "Carol",
                from_email: "carol@example.com",
                subject: "Lunch on Friday?",
                snippet: "Are you free for lunch on Friday? The new place on Elm Street opens at noon.",
            },
            Self::VerificationCode => DeliveredMail {
                from_name: "Example Bank",
                from_email: "security@bank.example",
                subject: "Your sign-in code",
                snippet: "Your verification code is 482913. It expires in 10 minutes.",
            },
            Self::BlockedSender => DeliveredMail {
                from_name: BLOCKED_CONTACT_NAME,
                from_email: BLOCKED_CONTACT_EMAIL,
                subject: "Today only: 70% off everything",
                snippet: "Our biggest sale of the year ends at midnight.",
            },
            Self::NewSender => DeliveredMail {
                from_name: "Dana Okafor",
                from_email: "dana.okafor@example.org",
                subject: "A question about the venue",
                snippet: "We have not met yet. Could you tell me who looks after the venue?",
            },
        }
    }
}

impl EngineState {
    /// Put the mail in the first account's Inbox, unread and dated now, and
    /// return what the engine sends for it. Nothing when there is no such
    /// Inbox (every account removed).
    #[expect(clippy::too_many_lines)]
    pub(super) fn deliver(&mut self, delivery: MockDelivery) -> Vec<SyncEvent> {
        let Some(account) = self.fixture.accounts.first().cloned() else {
            tracing::debug!("mock engine: no account to deliver to");
            return Vec::new();
        };
        let Some(inbox) = self.special_folder(account.id, &SpecialUse::Inbox) else {
            tracing::debug!("mock engine: no inbox to deliver to");
            return Vec::new();
        };
        let mut events = Vec::new();
        if self.synced_inboxes.insert(inbox) {
            events.extend(self.restored_list(inbox));
        }
        let mail = delivery.mail();
        let id = self.next_message_id();
        let uid = self
            .fixture
            .envelopes
            .iter()
            .filter(|envelope| envelope.folder_id == inbox)
            .map(|envelope| envelope.uid)
            .max()
            .unwrap_or(0)
            + 1;
        self.fixture.envelopes.push(Envelope {
            id,
            account_id: account.id,
            folder_id: inbox,
            uid,
            thread_id: mock_thread_id(id),
            date: (self.clock)(),
            subject: mail.subject.to_string(),
            from: vec![Address {
                name: Some(mail.from_name.to_string()),
                email: mail.from_email.to_string(),
            }],
            to: vec![Address {
                name: Some(account.display_name.clone()),
                email: account.email.clone(),
            }],
            cc: Vec::new(),
            reply_to: Vec::new(),
            sender: Vec::new(),
            routing: None,
            snippet: mail.snippet.to_string(),
            seen: false,
            flagged: false,
            answered: false,
            draft: false,
            has_attachments: false,
            size_bytes: 0,
            deleted_at: None,
            account_accent: account.accent_color.clone(),
            account_avatar: account.avatar_chip(),
        });
        self.fixture.bodies.insert(
            id,
            MockBody {
                text: mail.snippet.to_string(),
                ..MockBody::default()
            },
        );
        self.fixture.recount_folders();
        tracing::debug!(id = id.0, "mock engine: new mail delivered");
        events.extend(self.folder_list(account.id));
        events.extend(self.restored_list(inbox));
        events.extend(self.all_unread_counts());
        events
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use alcedo_core::{ContactStatus, MessageId};
    use chrono::{DateTime, TimeZone, Utc};

    use super::*;
    use crate::mock::{mock_contacts, mock_extra_contacts};
    use crate::mock_engine::MockFixture;
    use crate::notifications::{notification_otp_code, observe_inbox_batch};

    fn arrival() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 9, 9, 12, 30, 0).unwrap()
    }

    fn engine() -> EngineState {
        let base = Utc.with_ymd_and_hms(2026, 9, 9, 12, 0, 0).unwrap();
        let mut state = EngineState::new(MockFixture::standard(base));
        state.clock = arrival;
        state
    }

    /// The one envelope the delivery added.
    fn delivered(state: &EngineState, before: &[MessageId]) -> Envelope {
        let mut new: Vec<&Envelope> = state
            .fixture
            .envelopes
            .iter()
            .filter(|envelope| !before.contains(&envelope.id))
            .collect();
        assert_eq!(new.len(), 1, "one new mail");
        new.remove(0).clone()
    }

    fn ids(state: &EngineState) -> Vec<MessageId> {
        state.fixture.envelopes.iter().map(|e| e.id).collect()
    }

    #[test]
    fn the_test_names_a_delivery_with_one_word() {
        assert_eq!("contact".parse(), Ok(MockDelivery::Contact));
        assert_eq!("code".parse(), Ok(MockDelivery::VerificationCode));
        assert_eq!("blocked".parse(), Ok(MockDelivery::BlockedSender));
        assert_eq!("stranger".parse(), Ok(MockDelivery::NewSender));
        assert_eq!("Contact".parse::<MockDelivery>(), Err(UnknownDelivery));
        assert_eq!("".parse::<MockDelivery>(), Err(UnknownDelivery));
    }

    #[test]
    fn a_delivery_is_new_unread_mail_in_the_first_inbox_dated_now() {
        let mut state = engine();
        let before = ids(&state);
        let inbox = state
            .special_folder(state.fixture.accounts[0].id, &SpecialUse::Inbox)
            .unwrap();
        let unread_before = state.fixture.folder_unread(inbox);

        state.deliver(MockDelivery::Contact);

        let mail = delivered(&state, &before);
        assert_eq!(mail.folder_id, inbox);
        assert!(!mail.seen);
        assert_eq!(mail.date, arrival());
        assert!(before.iter().all(|id| id.0 < mail.id.0), "a fresh id");
        assert_eq!(state.fixture.folder_unread(inbox), unread_before + 1);
    }

    /// One word per event: what the order tests compare.
    fn shape(events: &[SyncEvent], new_id: MessageId) -> Vec<&'static str> {
        events
            .iter()
            .map(|event| match event {
                SyncEvent::FoldersUpdated { .. } => "folders",
                SyncEvent::EnvelopesAppended { envelopes, .. }
                    if envelopes.iter().any(|e| e.id == new_id) =>
                {
                    "inbox with it"
                }
                SyncEvent::EnvelopesAppended { .. } => "inbox before it",
                SyncEvent::UnreadCounts { .. } => "counts",
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn a_delivery_is_announced_as_a_sync_announces_new_mail() {
        let mut state = engine();
        let first = state.deliver(MockDelivery::Contact);
        let first_id = state.fixture.envelopes.last().unwrap().id;
        let second = state.deliver(MockDelivery::Contact);
        let second_id = state.fixture.envelopes.last().unwrap().id;

        // The first sends the Inbox as it was, as the start-up sync would have.
        assert_eq!(
            shape(&first, first_id),
            [
                "inbox before it",
                "folders",
                "inbox with it",
                "counts",
                "counts",
                "counts"
            ]
        );
        assert_eq!(
            shape(&second, second_id),
            ["folders", "inbox with it", "counts", "counts", "counts"]
        );
    }

    /// GNOME's new-mail rule, fed what the app sees: the unified inbox at
    /// start (not a whole folder), then the delivery's events.
    fn notified_by(state: &mut EngineState, delivery: MockDelivery) -> Vec<MessageId> {
        let mut known = HashSet::new();
        let mut ready = HashSet::new();
        let inbox = state
            .special_folder(state.fixture.accounts[0].id, &SpecialUse::Inbox)
            .unwrap();
        let unified: Vec<Envelope> = state
            .fixture
            .envelopes
            .iter()
            .filter(|e| e.folder_id == inbox)
            .cloned()
            .collect();
        observe_inbox_batch(&mut known, &mut ready, inbox, &unified, false);
        let mut notified = Vec::new();
        for event in state.deliver(delivery) {
            if let SyncEvent::EnvelopesAppended { folder, envelopes } = event {
                let new = observe_inbox_batch(&mut known, &mut ready, folder, &envelopes, true);
                notified.extend(new.iter().map(|e| e.id));
            }
        }
        notified
    }

    #[test]
    fn the_first_delivery_of_a_run_is_new_mail_to_gnomes_rule() {
        let mut state = engine();
        let notified = notified_by(&mut state, MockDelivery::Contact);
        assert_eq!(notified, [state.fixture.envelopes.last().unwrap().id]);
    }

    #[test]
    fn two_deliveries_are_two_mails() {
        let mut state = engine();
        let before = state.fixture.envelopes.len();
        state.deliver(MockDelivery::VerificationCode);
        state.deliver(MockDelivery::VerificationCode);
        assert_eq!(state.fixture.envelopes.len(), before + 2);
        let last_two = &state.fixture.envelopes[before..];
        assert_ne!(last_two[0].id, last_two[1].id);
        assert_ne!(last_two[0].uid, last_two[1].uid);
    }

    #[test]
    fn the_contact_mail_comes_from_an_approved_contact() {
        let mut state = engine();
        let before = ids(&state);
        state.deliver(MockDelivery::Contact);
        let sender = delivered(&state, &before).from[0].email.clone();
        let (contacts, _) = mock_contacts(arrival());
        let contact = contacts
            .iter()
            .find(|c| c.email == sender)
            .expect("a contact");
        assert_eq!(contact.status, ContactStatus::Approved);
    }

    #[test]
    fn the_code_mail_holds_a_code_a_notification_can_copy() {
        let mut state = engine();
        let before = ids(&state);
        state.deliver(MockDelivery::VerificationCode);
        let mail = delivered(&state, &before);
        assert_eq!(
            notification_otp_code(&mail.subject, &mail.snippet).as_deref(),
            Some("482913")
        );
        let before = ids(&state);
        state.deliver(MockDelivery::Contact);
        let mail = delivered(&state, &before);
        assert_eq!(notification_otp_code(&mail.subject, &mail.snippet), None);
    }

    #[test]
    fn the_blocked_mail_comes_from_the_blocked_contact() {
        let mut state = engine();
        let before = ids(&state);
        state.deliver(MockDelivery::BlockedSender);
        let sender = delivered(&state, &before).from[0].email.clone();
        let (contacts, _) = mock_contacts(arrival());
        let contact = contacts
            .iter()
            .find(|c| c.email == sender)
            .expect("a contact");
        assert_eq!(contact.status, ContactStatus::Blocked);
    }

    #[test]
    fn stranger_delivery_comes_from_no_contact() {
        let mut state = engine();
        let before = ids(&state);
        state.deliver(MockDelivery::NewSender);
        let mail = delivered(&state, &before);
        let (contacts, _) = mock_contacts(arrival());
        assert!(
            contacts
                .iter()
                .chain(&mock_extra_contacts(arrival()))
                .all(|contact| !contact.email.eq_ignore_ascii_case(&mail.from[0].email))
        );
        // A code would be shown whatever holds the sender back.
        assert_eq!(notification_otp_code(&mail.subject, &mail.snippet), None);
    }

    #[test]
    fn a_delivered_mail_opens_with_its_text() {
        let mut state = engine();
        let before = ids(&state);
        state.deliver(MockDelivery::Contact);
        let id = delivered(&state, &before).id;
        let opened = state.handle(alcedo_core::UiCommand::OpenMessage(id));
        assert!(opened.iter().any(|event| matches!(
            event,
            SyncEvent::BodyReady { id: opened, text, .. }
                if *opened == id && text.contains("lunch on Friday")
        )));
    }

    #[test]
    fn with_no_account_a_delivery_changes_nothing() {
        let mut state = engine();
        state.fixture.accounts.clear();
        let before = state.fixture.envelopes.len();
        assert!(state.deliver(MockDelivery::Contact).is_empty());
        assert_eq!(state.fixture.envelopes.len(), before);
    }
}
