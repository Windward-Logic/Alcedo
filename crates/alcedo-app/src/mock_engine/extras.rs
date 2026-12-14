//! What the mock engine answers for Phase 7's reader and key features, as
//! `alcedo-sync` does: OpenPGP keys per account, raw source, reactions,
//! one-click unsubscribe, Autocrypt offers, and a record of what the screen
//! asked that has an outside effect (a send with Sign, Encrypt or a
//! reaction, a one-click unsubscribe, a key change).
//!
//! Passphrases and keys are dropped the moment a command arrives: they are
//! never stored, recorded, logged or put in an event. The record holds
//! account ids, addresses and flags, never secrets, and nothing here
//! contacts a host.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use alcedo_core::{
    AccountId, ComposeDraft, MessageId, PgpAccountState, PgpKeySource, PgpPeerInfo, SyncEvent,
};
use alcedo_i18n::{tr, trf, trm};

use super::EngineState;
use crate::mock_extras::{
    DEMO_OWN_FINGERPRINT, DEMO_PEER_FINGERPRINT, DEMO_PUBLIC_KEY_BLOCK, MessageDemo, ReaderDemo,
};

const UNSUBSCRIBE_FAILED: &str =
    alcedo_i18n::n_!("Could not unsubscribe. Try the link in the message.");

/// One thing the screen asked of the engine that a test wants to see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockRecord {
    PgpGenerate {
        account: AccountId,
    },
    /// `encrypted`: a passphrase came with the key (its text is dropped).
    PgpImport {
        account: AccountId,
        encrypted: bool,
    },
    PgpExportPublic {
        account: AccountId,
    },
    PgpSetSignOutgoing {
        account: AccountId,
        enabled: bool,
    },
    PgpDeleteKey {
        account: AccountId,
    },
    PgpAcceptPeer {
        account: AccountId,
        email: String,
    },
    OneClickUnsubscribe {
        message: MessageId,
    },
    Send(RecordedSend),
}

/// A message handed to the send path, as far as a test needs to see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedSend {
    pub account: AccountId,
    pub to: Vec<String>,
    pub subject: String,
    pub sign: bool,
    pub encrypt: bool,
    pub reaction_emoji: Option<String>,
    pub attachments: Vec<RecordedAttachment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedAttachment {
    pub filename: String,
    pub mime: String,
    /// The text of a calendar part (an invite reply); `None` for any other.
    pub calendar_text: Option<String>,
}

/// What the engine recorded, shared with whoever holds a clone (a test, or
/// the desktop's e2e seam).
#[derive(Clone, Debug, Default)]
pub struct MockRecorder(Arc<Mutex<Vec<MockRecord>>>);

// Cloned from `MockFixture::reader_demo` before the engine starts; the clone
// the engine writes to is the one a test reads.

impl MockRecorder {
    pub fn records(&self) -> Vec<MockRecord> {
        self.0.lock().map(|list| list.clone()).unwrap_or_default()
    }

    pub(super) fn push(&self, record: MockRecord) {
        if let Ok(mut list) = self.0.lock() {
            list.push(record);
        }
    }
}

/// The engine's Phase 7 state.
pub(super) struct ExtrasState {
    pgp: HashMap<AccountId, PgpAccountState>,
    demos: HashMap<MessageId, MessageDemo>,
    pub recorder: MockRecorder,
}

impl ExtrasState {
    pub fn new(demo: &ReaderDemo) -> Self {
        Self {
            pgp: demo.pgp.clone(),
            demos: demo.demos.clone(),
            recorder: demo.recorder.clone(),
        }
    }
}

impl EngineState {
    /// The state the engine sends at start-up for accounts that have a key:
    /// the real engine sends it for every account (`runtime.rs`), the mock
    /// only where the demo has a key, so the other start-ups stay as they
    /// were.
    pub(super) fn pgp_startup(&self) -> Vec<SyncEvent> {
        let mut keyed: Vec<_> = self
            .extras
            .pgp
            .values()
            .filter(|state| state.own.is_some())
            .collect();
        keyed.sort_by_key(|state| state.account_id.0);
        keyed
            .into_iter()
            .map(|state| SyncEvent::PgpState(state.clone()))
            .collect()
    }

    fn pgp_state(&mut self, account: AccountId) -> &mut PgpAccountState {
        self.extras
            .pgp
            .entry(account)
            .or_insert_with(|| PgpAccountState {
                account_id: account,
                sign_outgoing: false,
                own: None,
                peers: Vec::new(),
            })
    }

    fn pgp_event(&mut self, account: AccountId) -> SyncEvent {
        SyncEvent::PgpState(self.pgp_state(account).clone())
    }

    /// Give the account its own (made-up) key, as generating or importing
    /// does. The passphrase never gets here.
    fn set_own_key(&mut self, account: AccountId) -> Vec<SyncEvent> {
        let Some(email) = self.account(account).map(|known| known.email.clone()) else {
            return Vec::new();
        };
        self.pgp_state(account).own = Some(PgpPeerInfo {
            email,
            fingerprint: DEMO_OWN_FINGERPRINT.to_string(),
            source: PgpKeySource::Own,
            armored: None,
        });
        vec![self.pgp_event(account)]
    }

    pub(super) fn pgp_generate(&mut self, account: AccountId) -> Vec<SyncEvent> {
        self.extras
            .recorder
            .push(MockRecord::PgpGenerate { account });
        self.set_own_key(account)
    }

    pub(super) fn pgp_import(&mut self, account: AccountId, encrypted: bool) -> Vec<SyncEvent> {
        self.extras
            .recorder
            .push(MockRecord::PgpImport { account, encrypted });
        self.set_own_key(account)
    }

    pub(super) fn pgp_export_public(&mut self, account: AccountId) -> Vec<SyncEvent> {
        self.extras
            .recorder
            .push(MockRecord::PgpExportPublic { account });
        let Some(own) = self.pgp_state(account).own.clone() else {
            return Vec::new();
        };
        vec![SyncEvent::PgpPublicKey {
            account,
            armored: DEMO_PUBLIC_KEY_BLOCK.to_string(),
            fingerprint: own.fingerprint,
        }]
    }

    pub(super) fn pgp_set_sign_outgoing(
        &mut self,
        account: AccountId,
        enabled: bool,
    ) -> Vec<SyncEvent> {
        self.extras
            .recorder
            .push(MockRecord::PgpSetSignOutgoing { account, enabled });
        self.pgp_state(account).sign_outgoing = enabled;
        vec![self.pgp_event(account)]
    }

    pub(super) fn pgp_delete_key(&mut self, account: AccountId) -> Vec<SyncEvent> {
        self.extras
            .recorder
            .push(MockRecord::PgpDeleteKey { account });
        let state = self.pgp_state(account);
        state.own = None;
        state.sign_outgoing = false;
        vec![self.pgp_event(account)]
    }

    /// "Use key" on an Autocrypt offer. The offered key's text is dropped.
    pub(super) fn pgp_accept_peer(&mut self, account: AccountId, email: String) -> Vec<SyncEvent> {
        self.extras.recorder.push(MockRecord::PgpAcceptPeer {
            account,
            email: email.clone(),
        });
        // The key the demo offered for this address; any other address gets
        // the made-up contact key.
        let fingerprint = self
            .extras
            .demos
            .values()
            .filter_map(|demo| demo.autocrypt.as_ref())
            .find(|offer| offer.email == email)
            .map_or_else(
                || DEMO_PEER_FINGERPRINT.to_string(),
                |offer| offer.fingerprint.clone(),
            );
        self.pgp_state(account).peers.push(PgpPeerInfo {
            email,
            fingerprint,
            source: PgpKeySource::Autocrypt,
            armored: None,
        });
        vec![self.pgp_event(account)]
    }

    pub(super) fn pgp_refresh_state(&mut self, account: AccountId) -> Vec<SyncEvent> {
        vec![self.pgp_event(account)]
    }

    /// The message's original bytes as a plain mail: its headers and text.
    /// The same message always gives the same bytes.
    pub(super) fn fetch_raw_message(&self, id: MessageId) -> Vec<SyncEvent> {
        let Some(envelope) = self.fixture.envelopes.iter().find(|e| e.id == id) else {
            return Vec::new();
        };
        let body = self.fixture.bodies.get(&id);
        let text = body.map_or(envelope.snippet.as_str(), |body| body.text.as_str());
        let line = |addresses: &[alcedo_core::Address]| {
            addresses
                .iter()
                .map(|address| address.formatted())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let raw = format!(
            "From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: <mock-{}@alcedo.mock>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{}\r\n",
            line(&envelope.from),
            line(&envelope.to),
            envelope.subject,
            envelope.date.to_rfc2822(),
            id.0,
            text.replace('\n', "\r\n"),
        );
        vec![SyncEvent::RawMessageReady {
            id,
            raw: raw.into_bytes(),
        }]
    }

    pub(super) fn load_reactions(&self, target: MessageId) -> Vec<SyncEvent> {
        let people = self
            .extras
            .demos
            .get(&target)
            .map(|demo| demo.reactions.clone())
            .unwrap_or_default();
        vec![SyncEvent::ReactionsLoaded {
            target_id: target,
            people,
        }]
    }

    /// As the real engine: nothing for a mail that is not a reaction.
    pub(super) fn load_reaction_original(&self, id: MessageId) -> Vec<SyncEvent> {
        let Some(original) = self
            .extras
            .demos
            .get(&id)
            .and_then(|demo| demo.reaction_to.as_ref())
        else {
            return Vec::new();
        };
        vec![
            SyncEvent::ReactionReceived {
                reaction_id: id,
                target_id: None,
                emoji: String::new(),
                from_name: String::new(),
                subject: String::new(),
                notify: false,
            },
            SyncEvent::ReactionOriginalReady {
                reaction_id: id,
                target_id: original.target,
                subject: original.subject.clone(),
                text: original.text.clone(),
                html: original.html.clone(),
            },
        ]
    }

    /// Recorded, never posted: a message that offers one-click gets "ok".
    pub(super) fn one_click_unsubscribe(&mut self, id: MessageId) -> Vec<SyncEvent> {
        self.extras
            .recorder
            .push(MockRecord::OneClickUnsubscribe { message: id });
        let one_click = self
            .fixture
            .bodies
            .get(&id)
            .and_then(|body| body.list_unsubscribe.as_ref())
            .is_some_and(|list| list.one_click && list.https.is_some());
        let (ok, message) = if one_click {
            let sender = self
                .fixture
                .envelopes
                .iter()
                .find(|envelope| envelope.id == id)
                .and_then(|envelope| envelope.from.first())
                .map(|address| address.display_name())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| tr!("this mailing list"));
            (true, trf!("Unsubscribed from {sender}.", sender = sender))
        } else {
            (false, trm!(UNSUBSCRIBE_FAILED).to_string())
        };
        vec![SyncEvent::UnsubscribeFinished { id, ok, message }]
    }

    /// The Autocrypt offer of a message, as the real engine sends it each
    /// time it fetches the message, until the offered key is among the
    /// account's keys (`maybe_emit_autocrypt_offer`).
    pub(super) fn autocrypt_offer_for(&mut self, id: MessageId) -> Option<SyncEvent> {
        let offer = self.extras.demos.get(&id)?.autocrypt.clone()?;
        let account = self
            .fixture
            .envelopes
            .iter()
            .find(|envelope| envelope.id == id)?
            .account_id;
        let known = self
            .pgp_state(account)
            .peers
            .iter()
            .any(|peer| peer.fingerprint.eq_ignore_ascii_case(&offer.fingerprint));
        if known {
            return None;
        }
        Some(SyncEvent::PgpAutocryptOffer {
            message_id: id,
            email: offer.email,
            fingerprint: offer.fingerprint,
            armored: offer.armored,
        })
    }

    /// Note a message handed to the send path.
    pub(super) fn record_send(&self, draft: &ComposeDraft) {
        let attachments = draft
            .attachments
            .iter()
            .map(|part| RecordedAttachment {
                filename: part.filename.clone(),
                mime: part.mime.clone(),
                calendar_text: part
                    .mime
                    .starts_with("text/calendar")
                    .then(|| String::from_utf8_lossy(&part.bytes).into_owned()),
            })
            .collect();
        self.extras.recorder.push(MockRecord::Send(RecordedSend {
            account: draft.account_id,
            to: draft.to.clone(),
            subject: draft.subject.clone(),
            sign: draft.sign,
            encrypt: draft.encrypt,
            reaction_emoji: draft.reaction_emoji.clone(),
            attachments,
        }));
    }
}
