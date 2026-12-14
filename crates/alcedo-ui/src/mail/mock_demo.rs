//! What the GNOME demo tells its window about messages when it starts, as the
//! engine would: reactions, reaction originals, Autocrypt offers, a key, and
//! the OpenPGP result of the mails the demo has marked.
//!
//! The data is `alcedo_app::mock_extras`, shared with the desktop's mock
//! engine. The window's open-message path keeps its own copy of each body, so
//! an OpenPGP result travels in a `BodyReady` that repeats the body the demo
//! already shows; nothing else about the mail changes.

use super::*;
use alcedo_app::mock_extras::{message_demos, mock_message_events};
use alcedo_core::PgpStatus;

impl MailModel {
    pub(super) fn mock_message_events(&self) -> Vec<SyncEvent> {
        let demos = message_demos(&self.source_envelopes, &self.accounts, self.mock_variant);
        let mut events = mock_message_events(&demos, &self.accounts, self.mock_variant);
        let mut marked: Vec<MessageId> = demos
            .iter()
            .filter(|(_, demo)| demo.pgp != PgpStatus::default())
            .map(|(id, _)| *id)
            .collect();
        marked.sort_by_key(|id| id.0);
        for id in marked {
            let Some(text) = self.bodies.get(&id).cloned() else {
                continue;
            };
            events.push(SyncEvent::BodyReady {
                id,
                html: self.html_bodies.get(&id).cloned().unwrap_or_default(),
                text,
                cids: Vec::new(),
                attachments: self.attachments_by_id.get(&id).cloned().unwrap_or_default(),
                allow_remote_images: false,
                list_unsubscribe: None,
                message_id_hdr: None,
                in_reply_to: None,
                references_hdr: None,
                pgp: demos[&id].pgp.clone(),
                attachments_pending: false,
                attachments_failed: false,
            });
        }
        events
    }
}
