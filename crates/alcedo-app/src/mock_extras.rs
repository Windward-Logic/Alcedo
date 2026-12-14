//! Demo data for Phase 7's reader features, shared by the GNOME demo and the
//! desktop's mock engine: signed, encrypted and Autocrypt mails, reaction
//! chips and a reaction with its original, a verification code, unsubscribe
//! headers and a meeting invite.
//!
//! The standard demo keeps its list, counts and ids; its per-message states
//! hang on existing mails nothing else opens (as GNOME's own seeds do). The
//! `extras` demo ([`EXTRAS_MODE`]) adds five mails and an OpenPGP key for the
//! first account. Every state is found by account and subject, never by
//! position, and nothing here reads the clock: dates come from the data.
//!
//! The keys and fingerprints are fixed, made-up test values. The one HTML
//! with a `<script>` (a reaction's original) is demo data; it reaches a page
//! only through the mail sanitiser.

use std::collections::HashMap;

use alcedo_core::{
    Account, AccountId, Address, Envelope, ListUnsubscribe, MailtoUnsubscribe, MessageId,
    PgpAccountState, PgpKeySource, PgpPeerInfo, PgpSignatureState, PgpStatus, ReactionPerson,
    SyncEvent,
};
use chrono::{DateTime, Datelike, Duration, Utc, Weekday};

use crate::mock::{MockData, MockVariant, mock_thread_id};
use crate::mock_engine::MockRecorder;
use crate::mock_rich::{MockAttachment, MockBody, MockMail};

/// The `ALCEDO_MOCK` value for the demo with the Phase 7 extras (both apps).
pub const EXTRAS_MODE: &str = "extras";

/// The made-up key of the first demo account (lower-case hex, 40 digits).
pub const DEMO_OWN_FINGERPRINT: &str = "a1ce00a1ce00a1ce00a1ce00a1ce00a1ce00a1ce";
/// The made-up key a demo sender signs with.
pub const DEMO_SIGNER_FINGERPRINT: &str = "5160e55160e55160e55160e55160e55160e55160";
/// The made-up key of a demo contact the first account may encrypt to.
pub const DEMO_PEER_FINGERPRINT: &str = "beef00beef00beef00beef00beef00beef00beef";
/// The made-up key the offer mail advertises through Autocrypt. Not in the
/// first account's keys until "Use key" accepts it.
pub const DEMO_OFFERED_FINGERPRINT: &str = "0ffe00ffe00ffe00ffe00ffe00ffe00ffe00ffe0";
/// What a demo "public key" says; never a real key.
pub const DEMO_PUBLIC_KEY_BLOCK: &str = "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nDEMO TEST KEY, NOT A REAL KEY\n-----END PGP PUBLIC KEY BLOCK-----\n";

const MEETING_SUBJECT: &str = "Meeting moved to Thursday";
/// Used only when the mail has no body of its own.
const MEETING_TEXT: &str = "Please join the team standup on Thursday.\n";
const SIGNED_SUBJECT: &str = "Welcome to Alcedo mock mode";
const ENCRYPTED_SUBJECT: &str = "Fwd: Conference registration";
const OFFER_SUBJECT: &str = "Quick question about the API";
/// The mail the demo reaction reacts to (in the first account's Sent folder).
const REACTED_TO_SUBJECT: &str = "Re: Design review feedback";

pub const REACTION_MAIL_SUBJECT: &str = "Priya reacted to your message";
pub const CODE_MAIL_SUBJECT: &str = "Your verification code";
pub const BAD_SIGNATURE_SUBJECT: &str = "Quarterly numbers (signed)";
pub const ONE_CLICK_MAIL_SUBJECT: &str = "Weekly deals";
pub const MAILTO_MAIL_SUBJECT: &str = "Club newsletter";

/// The reader demo a mock engine carries: keys per account and the states
/// per message. Empty means none.
#[derive(Clone, Debug, Default)]
pub struct ReaderDemo {
    pub pgp: HashMap<AccountId, PgpAccountState>,
    pub demos: HashMap<MessageId, MessageDemo>,
    /// What the engine was asked that has an outside effect. Clone it before
    /// the engine starts to read it later.
    pub recorder: MockRecorder,
}

/// What the demo says about one message beyond its body.
#[derive(Clone, Debug, Default)]
pub struct MessageDemo {
    pub pgp: PgpStatus,
    pub list_unsubscribe: Option<ListUnsubscribe>,
    /// A key the sender offers through Autocrypt.
    pub autocrypt: Option<DemoOffer>,
    /// Who reacted to this message.
    pub reactions: Vec<ReactionPerson>,
    /// This mail is itself a reaction, to the message in the original.
    pub reaction_to: Option<DemoReactionOriginal>,
}

#[derive(Clone, Debug)]
pub struct DemoOffer {
    pub email: String,
    pub fingerprint: String,
    pub armored: String,
}

/// The message a demo reaction points at, as the engine hands it over.
#[derive(Clone, Debug)]
pub struct DemoReactionOriginal {
    pub target: MessageId,
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// The demo's states by message, for the demo `variant` of `envelopes`
/// (which hold the extras' mails already when `variant` is the extras').
pub fn message_demos(
    envelopes: &[Envelope],
    accounts: &[Account],
    variant: MockVariant,
) -> HashMap<MessageId, MessageDemo> {
    let Some(first) = accounts.first() else {
        return HashMap::new();
    };
    let find = |subject: &str| find_message(envelopes, first.id, subject);
    let mut demos: HashMap<MessageId, MessageDemo> = HashMap::new();

    if let Some(id) = find(SIGNED_SUBJECT) {
        demos.entry(id).or_default().pgp = signed("jordan@example.com", false);
    }
    if let Some(id) = find(ENCRYPTED_SUBJECT) {
        demos.entry(id).or_default().pgp = signed("sam@client.org", true);
    }
    if let Some(id) = find(OFFER_SUBJECT) {
        let demo = demos.entry(id).or_default();
        demo.autocrypt = Some(DemoOffer {
            email: "hr@company.io".to_string(),
            fingerprint: DEMO_OFFERED_FINGERPRINT.to_string(),
            armored: DEMO_PUBLIC_KEY_BLOCK.to_string(),
        });
        demo.reactions = vec![
            reaction_person("\u{1f44d}", "Priya Shah", "priya@company.io", 1),
            reaction_person("\u{1f44d}", "Sam Rivera", "sam@client.org", 2),
            reaction_person("\u{2764}\u{fe0f}", "Jordan Lee", "jordan@example.com", 3),
        ];
    }
    if let Some(id) = envelopes.first().map(|envelope| envelope.id) {
        // GNOME's own seed: the first mail offers an https unsubscribe.
        demos.entry(id).or_default().list_unsubscribe = Some(ListUnsubscribe {
            https: Some("https://example.com/unsubscribe".to_string()),
            mailto: None,
            one_click: false,
        });
    }

    if variant == MockVariant::Extras {
        extras_states(envelopes, first.id, &find, &mut demos);
    }
    demos
}

fn extras_states(
    envelopes: &[Envelope],
    account: AccountId,
    find: &dyn Fn(&str) -> Option<MessageId>,
    demos: &mut HashMap<MessageId, MessageDemo>,
) {
    if let Some(id) = find(BAD_SIGNATURE_SUBJECT) {
        demos.entry(id).or_default().pgp = PgpStatus {
            encrypted: false,
            decrypted: false,
            signature: PgpSignatureState::Invalid {
                reason: "the signature does not match the message".to_string(),
            },
        };
    }
    if let Some(id) = find(ONE_CLICK_MAIL_SUBJECT) {
        demos.entry(id).or_default().list_unsubscribe = Some(ListUnsubscribe {
            https: Some("https://news.example.invalid/unsubscribe/one-click".to_string()),
            mailto: None,
            one_click: true,
        });
    }
    if let Some(id) = find(MAILTO_MAIL_SUBJECT) {
        demos.entry(id).or_default().list_unsubscribe = Some(ListUnsubscribe {
            https: None,
            mailto: Some(MailtoUnsubscribe {
                address: "unsubscribe@club.example.invalid".to_string(),
                subject: Some("unsubscribe".to_string()),
                body: None,
            }),
            one_click: false,
        });
    }
    let target = find_message(envelopes, account, REACTED_TO_SUBJECT);
    if let (Some(reaction), Some(target)) = (find(REACTION_MAIL_SUBJECT), target) {
        demos.entry(reaction).or_default().reaction_to = Some(DemoReactionOriginal {
            target,
            subject: REACTED_TO_SUBJECT.to_string(),
            text: "Thanks for the review. I will fix the three comments today.".to_string(),
            html: reaction_original_html(),
        });
        demos.entry(target).or_default().reactions = vec![reaction_person(
            "\u{1f44d}",
            "Priya Shah",
            "priya@company.io",
            11,
        )];
    }
}

/// The original a demo reaction points at. The `<script>` and the remote
/// picture are on purpose: the page must only ever see this through the
/// sanitiser.
fn reaction_original_html() -> String {
    "<p>Thanks for the review. I will fix the three comments today.</p>\
     <script>alert('reaction-original-script')</script>\
     <img src=\"https://tracker.invalid/original.png\" alt=\"remote\">"
        .to_string()
}

fn signed(signer: &str, encrypted: bool) -> PgpStatus {
    PgpStatus {
        encrypted,
        decrypted: encrypted,
        signature: PgpSignatureState::Valid {
            fingerprint: DEMO_SIGNER_FINGERPRINT.to_string(),
            signer_email: Some(signer.to_string()),
        },
    }
}

fn reaction_person(emoji: &str, name: &str, email: &str, row: i64) -> ReactionPerson {
    ReactionPerson {
        emoji: emoji.to_string(),
        from_name: name.to_string(),
        from_email: email.to_string(),
        message_id_hdr: None,
        row_id: row,
    }
}

fn find_message(envelopes: &[Envelope], account: AccountId, subject: &str) -> Option<MessageId> {
    envelopes
        .iter()
        .find(|envelope| envelope.account_id == account && envelope.subject == subject)
        .map(|envelope| envelope.id)
}

/// The first account with a key and one contact it may encrypt to, as the
/// engine reports it in the extras demo.
pub fn demo_pgp_state(account: AccountId) -> PgpAccountState {
    PgpAccountState {
        account_id: account,
        sign_outgoing: false,
        own: Some(PgpPeerInfo {
            email: "alice@example.com".to_string(),
            fingerprint: DEMO_OWN_FINGERPRINT.to_string(),
            source: PgpKeySource::Own,
            armored: None,
        }),
        peers: vec![PgpPeerInfo {
            email: "jordan@example.com".to_string(),
            fingerprint: DEMO_PEER_FINGERPRINT.to_string(),
            source: PgpKeySource::Import,
            armored: None,
        }],
    }
}

/// The meeting invite of the demo mail "Meeting moved to Thursday": the next
/// Thursday after `base`, 15:00 to 16:00 UTC.
pub fn mock_meeting_invite_ics(base: DateTime<Utc>) -> String {
    let today = base.date_naive();
    let mut days_ahead = (i64::from(Weekday::Thu.num_days_from_monday())
        - i64::from(today.weekday().num_days_from_monday())
        + 7)
        % 7;
    if days_ahead == 0 {
        days_ahead = 7;
    }
    let thursday = today + Duration::days(days_ahead);
    let start = thursday.and_hms_opt(15, 0, 0).unwrap_or_default().and_utc();
    let end = thursday.and_hms_opt(16, 0, 0).unwrap_or_default().and_utc();
    format!(
        "BEGIN:VCALENDAR\r\n\
         VERSION:2.0\r\n\
         METHOD:REQUEST\r\n\
         PRODID:-//Alcedo//Mock//EN\r\n\
         BEGIN:VEVENT\r\n\
         UID:mock-standup@alcedo.mail\r\n\
         SUMMARY:Team standup\r\n\
         ORGANIZER;CN=Alex:mailto:organizer@example.com\r\n\
         ATTENDEE;CN=You;PARTSTAT=NEEDS-ACTION:mailto:you@example.com\r\n\
         DTSTART:{}\r\n\
         DTEND:{}\r\n\
         LOCATION:Conference Room B\r\n\
         END:VEVENT\r\n\
         END:VCALENDAR\r\n",
        start.format("%Y%m%dT%H%M%SZ"),
        end.format("%Y%m%dT%H%M%SZ"),
    )
}

/// The invite as a body attachment (with its bytes) for the demo mail's body.
pub fn meeting_invite_attachment(base: DateTime<Utc>) -> MockAttachment {
    MockAttachment::new(
        "invite.ics",
        "text/calendar",
        mock_meeting_invite_ics(base).into_bytes(),
    )
}

/// Put the invite on the first account's "Meeting moved to Thursday" body in
/// `bodies` (an existing entry keeps its text).
pub fn seed_invite(
    bodies: &mut HashMap<MessageId, MockBody>,
    envelopes: &[Envelope],
    accounts: &[Account],
    base: DateTime<Utc>,
) {
    let Some(first) = accounts.first() else {
        return;
    };
    let Some(id) = find_message(envelopes, first.id, MEETING_SUBJECT) else {
        return;
    };
    let body = bodies.entry(id).or_default();
    if body.text.is_empty() {
        MEETING_TEXT.clone_into(&mut body.text);
    }
    body.attachments = vec![meeting_invite_attachment(base)];
}

/// The five mails of the extras demo, in the first account's inbox, newest
/// first. Their text, headers and states are demo data.
fn extras_mails() -> Vec<MockMail> {
    let from = |name: &str, email: &str| Address {
        name: Some(name.to_string()),
        email: email.to_string(),
    };
    let plain = |subject: &str, from: Address, minutes: i64, text: &str| MockMail {
        subject: subject.to_string(),
        from,
        snippet: text.lines().next().unwrap_or_default().to_string(),
        age: Duration::minutes(minutes),
        has_attachments: false,
        body: MockBody {
            text: text.to_string(),
            ..MockBody::default()
        },
    };
    vec![
        plain(
            REACTION_MAIL_SUBJECT,
            from("Priya Shah", "priya@company.io"),
            10,
            "Priya Shah reacted with \u{1f44d} to your message.",
        ),
        plain(
            CODE_MAIL_SUBJECT,
            from("Notifications", "noreply@service.dev"),
            20,
            "Your verification code is 482913. It expires in 10 minutes.",
        ),
        plain(
            BAD_SIGNATURE_SUBJECT,
            from("Jordan Lee", "jordan@example.com"),
            30,
            "The numbers are attached to the next mail.",
        ),
        plain(
            ONE_CLICK_MAIL_SUBJECT,
            from("Northwind Deals", "deals@news.example.invalid"),
            40,
            "This week's deals are inside.",
        ),
        plain(
            MAILTO_MAIL_SUBJECT,
            from("Hill Climbers Club", "club@club.example.invalid"),
            50,
            "The club meets on Saturday.",
        ),
    ]
}

impl MockData {
    /// Add the five mails of the extras demo to the first account's inbox.
    /// Their dates count back from the newest message; their ids follow the
    /// highest id, so the same data always gives the same ids.
    pub fn add_extras(&mut self) {
        let (Some(account), Some(base)) = (
            self.accounts.first().cloned(),
            self.envelopes.iter().map(|envelope| envelope.date).max(),
        ) else {
            return;
        };
        let Some(inbox) = self
            .folders
            .get(&account.id)
            .and_then(|folders| {
                folders
                    .iter()
                    .find(|folder| folder.special == alcedo_core::SpecialUse::Inbox)
            })
            .map(|folder| folder.id)
        else {
            return;
        };
        let mut next_id = self.envelopes.iter().map(|env| env.id.0).max().unwrap_or(0) + 1;
        let mut next_uid = self
            .envelopes
            .iter()
            .filter(|env| env.folder_id == inbox)
            .map(|env| env.uid)
            .max()
            .unwrap_or(0)
            + 1;
        for mail in extras_mails() {
            let id = MessageId(next_id);
            let mut envelope = mail.envelope(&account, inbox, id, base - mail.age);
            envelope.uid = next_uid;
            envelope.thread_id = mock_thread_id(id);
            self.bodies.insert(id, mail.body.text.clone());
            self.rich.insert(id, mail.body);
            self.envelopes.push(envelope);
            next_id += 1;
            next_uid += 1;
        }
        self.envelopes.sort_by(|a, b| b.date.cmp(&a.date));
    }
}

/// What the GNOME demo's window is told about messages at start, in the order
/// the engine would say it: reactions to a message, then each reaction mail
/// (marked, then its original), then each Autocrypt offer, and last the first
/// account's key. The standard demo's start-up list
/// ([`crate::mock::mock_startup_events`]) is unchanged; these come after it.
pub fn mock_message_events(
    demos: &HashMap<MessageId, MessageDemo>,
    accounts: &[Account],
    variant: MockVariant,
) -> Vec<SyncEvent> {
    let mut ids: Vec<MessageId> = demos.keys().copied().collect();
    ids.sort_by_key(|id| id.0);
    let mut events = Vec::new();
    for id in &ids {
        let demo = &demos[id];
        if !demo.reactions.is_empty() {
            events.push(SyncEvent::ReactionsLoaded {
                target_id: *id,
                people: demo.reactions.clone(),
            });
        }
        if let Some(original) = &demo.reaction_to {
            events.push(SyncEvent::ReactionReceived {
                reaction_id: *id,
                target_id: None,
                emoji: String::new(),
                from_name: String::new(),
                subject: String::new(),
                notify: false,
            });
            events.push(SyncEvent::ReactionOriginalReady {
                reaction_id: *id,
                target_id: original.target,
                subject: original.subject.clone(),
                text: original.text.clone(),
                html: original.html.clone(),
            });
        }
        if let Some(offer) = &demo.autocrypt {
            events.push(SyncEvent::PgpAutocryptOffer {
                message_id: *id,
                email: offer.email.clone(),
                fingerprint: offer.fingerprint.clone(),
                armored: offer.armored.clone(),
            });
        }
    }
    if variant == MockVariant::Extras
        && let Some(first) = accounts.first()
    {
        events.push(SyncEvent::PgpState(demo_pgp_state(first.id)));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::mock_accounts;

    fn data(variant: MockVariant) -> MockData {
        let mut data = MockData::new_at(DateTime::from_timestamp(1_800_000_000, 0).unwrap());
        data.add_conversation_replies();
        if variant == MockVariant::Extras {
            data.add_extras();
        }
        data
    }

    #[test]
    fn the_standard_demo_gets_its_states_on_unopened_mails_and_no_new_mail() {
        let data = data(MockVariant::Standard);
        let plain = MockData::new_at(DateTime::from_timestamp(1_800_000_000, 0).unwrap());
        assert_eq!(data.envelopes.len(), plain.envelopes.len() + 2);

        let demos = message_demos(&data.envelopes, &data.accounts, MockVariant::Standard);
        let subject = |id: &MessageId| {
            data.envelopes
                .iter()
                .find(|env| env.id == *id)
                .unwrap()
                .subject
                .clone()
        };
        let signed: Vec<String> = demos
            .iter()
            .filter(|(_, demo)| demo.pgp != PgpStatus::default())
            .map(|(id, _)| subject(id))
            .collect();
        assert_eq!(signed.len(), 2);
        for pinned in [
            "Spring sale: 40% off everything",
            "Team lunch on Friday?",
            "Invoice #1042 attached",
            "Security alert: new sign-in",
        ] {
            assert!(
                !demos.keys().any(|id| subject(id) == pinned),
                "{pinned} is pinned by an existing test"
            );
        }
        assert!(demos.values().any(|demo| demo.autocrypt.is_some()));
        assert!(demos.values().any(|demo| !demo.reactions.is_empty()));
    }

    #[test]
    fn the_extras_demo_adds_five_inbox_mails_with_their_states() {
        let standard = data(MockVariant::Standard);
        let extras = data(MockVariant::Extras);
        assert_eq!(extras.envelopes.len(), standard.envelopes.len() + 5);
        let ids: std::collections::HashSet<_> = extras.envelopes.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), extras.envelopes.len(), "ids stay unique");

        let demos = message_demos(&extras.envelopes, &extras.accounts, MockVariant::Extras);
        assert!(demos.values().any(|d| d.reaction_to.is_some()));
        assert!(
            demos
                .values()
                .any(|d| d.list_unsubscribe.as_ref().is_some_and(|l| l.one_click))
        );
        assert!(demos.values().any(|d| {
            d.list_unsubscribe
                .as_ref()
                .is_some_and(|l| l.mailto.is_some())
        }));
        assert!(
            demos
                .values()
                .any(|d| matches!(d.pgp.signature, PgpSignatureState::Invalid { .. }))
        );
    }

    #[test]
    fn the_code_mail_has_a_code_the_shared_detector_finds() {
        let extras = data(MockVariant::Extras);
        let code_mail = extras
            .envelopes
            .iter()
            .find(|e| e.subject == CODE_MAIL_SUBJECT)
            .unwrap();
        let text = &extras.bodies[&code_mail.id];
        let found = alcedo_html::extract_verification_code(&code_mail.subject, text, None);
        assert_eq!(found.map(|c| c.code), Some("482913".to_string()));
    }

    #[test]
    fn the_invite_is_the_next_thursday_after_the_base_time() {
        let base = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let ics = mock_meeting_invite_ics(base);
        let line = ics.lines().find(|l| l.starts_with("DTSTART:")).unwrap();
        let day = chrono::NaiveDate::parse_from_str(&line[8..16], "%Y%m%d").unwrap();
        assert_eq!(day.weekday(), Weekday::Thu);
        assert!(day > base.date_naive() && day <= base.date_naive() + Duration::days(7));
    }

    #[test]
    fn only_the_extras_demo_tells_the_gnome_window_about_a_key() {
        let accounts = mock_accounts();
        let data = data(MockVariant::Extras);
        let demos = message_demos(&data.envelopes, &accounts, MockVariant::Extras);
        let has_key = |variant| {
            mock_message_events(&demos, &accounts, variant)
                .iter()
                .any(|event| matches!(event, SyncEvent::PgpState(_)))
        };
        assert!(has_key(MockVariant::Extras));
        assert!(!has_key(MockVariant::Standard));
    }
}
