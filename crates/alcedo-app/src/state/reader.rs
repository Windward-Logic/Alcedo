//! The open message: its body once the engine sends it, and the prepared
//! document the front end loads. A new document is made only when something
//! that changes it (remote images, theme) changes.

use std::collections::HashMap;

use alcedo_core::{BodyAttachment, Envelope, ListUnsubscribe, MessageId, PgpStatus};
use chrono::{DateTime, TimeZone};
use sha2::{Digest, Sha256};

use super::composing::Place;
use super::replying::Reply;
use super::{AppState, Outcome, message_windows};
use crate::contract::PatchKind;
use crate::link_check::misleading_links;
use crate::mail_document::{DocumentLook, MailBody, PreparedDocument, prepare_mail_document};

/// Hex characters of the document key; enough to never collide in one run.
const DOC_KEY_HEX_LEN: usize = 32;

#[derive(Debug)]
pub(super) struct OpenReader {
    pub id: MessageId,
    pub body: Option<LoadedBody>,
    /// Search showed it by itself: it stays unread until the user picks it.
    pub unpicked: bool,
    /// Reply or Forward, and where, was asked for before the body came; it is carried out
    /// when the body arrives, and is dropped with the reader if the user moves
    /// on first.
    pub pending_reply: Option<(Reply, Place)>,
    /// The envelope of a message in a window of its own, as of the last time
    /// the list showed it: the list on screen can move on to another folder
    /// while the window stays. `None` for the main reader, which is always
    /// the list's row.
    pub pinned: Option<Envelope>,
}

/// Where a reader is kept: the main window's, or the one of a message window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReaderSlot {
    Main,
    Window(MessageId),
}

#[derive(Clone, Debug)]
pub(super) struct LoadedBody {
    pub mail: MailBody,
    pub has_remote_images: bool,
    pub attachments: Vec<BodyAttachment>,
    pub attachments_pending: bool,
    /// What the `List-Unsubscribe` header offers, when it offers something.
    pub list_unsubscribe: Option<ListUnsubscribe>,
    /// The OpenPGP outcome the engine reported for this message.
    #[allow(dead_code, reason = "read by the reader's PGP banner (task 7.5)")]
    pub pgp: PgpStatus,
    /// The engine already allows remote images for this message.
    pub engine_allows_remote: bool,
    /// The `Message-ID` and `References` headers: what a reply threads under.
    pub message_id_header: Option<String>,
    pub references_header: Option<String>,
    pub document: Option<ShownDocument>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShownDocument {
    pub key: String,
    pub url: String,
    pub allows_remote_images: bool,
    /// See [`misleading_links`].
    pub misleading_links: HashMap<String, String>,
}

/// A document to store under `key`, as the effect asks the bridge to.
pub(super) struct NewDocument {
    pub key: String,
    pub document: PreparedDocument,
}

impl OpenReader {
    pub fn new(id: MessageId) -> Self {
        Self {
            id,
            body: None,
            unpicked: false,
            pending_reply: None,
            pinned: None,
        }
    }

    /// What the text of the open document's link `key` names, when that is
    /// not where the link goes.
    pub fn named_by_link(&self, key: &str) -> Option<&str> {
        let document = self.body.as_ref()?.document.as_ref()?;
        document.misleading_links.get(key).map(String::as_str)
    }

    /// Prepare the document again if `allow_remote` or `look` changed it.
    /// Returns the new document to store, or `None` when the shown one fits.
    pub fn refresh_document(
        &mut self,
        allow_remote: bool,
        look: &DocumentLook,
        mail_origin: &str,
    ) -> Option<NewDocument> {
        let id = self.id;
        let body = self.body.as_mut()?;
        let key = document_key(id, &body.mail, allow_remote, look);
        if body.document.as_ref().is_some_and(|shown| shown.key == key) {
            return None;
        }
        let document = prepare_mail_document(&body.mail, allow_remote, look);
        body.document = Some(ShownDocument {
            url: format!("{mail_origin}/msg/{}?k={key}", id.0),
            key: key.clone(),
            allows_remote_images: document.allows_remote_images,
            misleading_links: misleading_links(&document.html),
        });
        Some(NewDocument { key, document })
    }
}

/// Stable key for one rendering of one body: the protocol handler looks the
/// document up by it, and a changed look gets a new address so the frame
/// reloads.
fn document_key(id: MessageId, body: &MailBody, allow_remote: bool, look: &DocumentLook) -> String {
    let mut hash = Sha256::new();
    hash.update(id.0.to_le_bytes());
    hash.update([u8::from(allow_remote)]);
    hash.update(alcedo_html::SANITIZER_VERSION.to_le_bytes());
    for part in [
        look.paint.scheme,
        &look.paint.canvas,
        &look.paint.text,
        &look.paint.link,
        look.density.as_str(),
        &body.html,
        &body.text,
    ] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    hash.update(look.font_px.to_le_bytes());
    let mut cids: Vec<_> = body.cid_to_sha.iter().collect();
    cids.sort();
    for (cid, sha) in cids {
        hash.update(cid.as_bytes());
        hash.update(sha.as_bytes());
    }
    let digest = hash.finalize();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    hex[..DOC_KEY_HEX_LEN].to_string()
}

impl LoadedBody {
    /// The reader's "Unsubscribe" button has something to do.
    pub fn unsubscribe_available(&self) -> bool {
        self.list_unsubscribe
            .as_ref()
            .is_some_and(ListUnsubscribe::has_action)
    }
}

impl AppState {
    pub(super) fn slot_id(&self, slot: ReaderSlot) -> Option<MessageId> {
        match slot {
            ReaderSlot::Main => self.reader.as_ref().map(|reader| reader.id),
            ReaderSlot::Window(id) => self.window_readers.contains_key(&id).then_some(id),
        }
    }

    pub(super) fn slot_reader(&self, slot: ReaderSlot) -> Option<&OpenReader> {
        match slot {
            ReaderSlot::Main => self.reader.as_ref(),
            ReaderSlot::Window(id) => self.window_readers.get(&id),
        }
    }

    pub(super) fn slot_reader_mut(&mut self, slot: ReaderSlot) -> Option<&mut OpenReader> {
        match slot {
            ReaderSlot::Main => self.reader.as_mut(),
            ReaderSlot::Window(id) => self.window_readers.get_mut(&id),
        }
    }

    /// The envelope the reader in `slot` shows: the list's row, else (for a
    /// window) the one kept when the window opened or the row last changed.
    pub(super) fn envelope_of(&self, slot: ReaderSlot) -> Option<&Envelope> {
        let reader = self.slot_reader(slot)?;
        self.list.find(reader.id).or(reader.pinned.as_ref())
    }

    /// Tell the front end the reader in `slot` changed.
    pub(super) fn patch_slot<Tz: TimeZone>(
        &self,
        slot: ReaderSlot,
        now: &DateTime<Tz>,
        out: &mut Outcome,
    ) {
        match slot {
            ReaderSlot::Main => out.patch(PatchKind::Reader {
                reader: self.reader_dto(now),
            }),
            ReaderSlot::Window(id) => message_windows::window_changed(self, id, now, out),
        }
    }
}
