//! Meeting-invite mock data.

use super::*;

/// The shared demo invite (`alcedo_app::mock_extras`), dated from now.
pub(super) fn mock_meeting_invite_ics() -> String {
    alcedo_app::mock_extras::mock_meeting_invite_ics(chrono::Utc::now())
}

pub fn mock_seed_meeting_invite(
    envelopes: &[Envelope],
    attachments_by_id: &mut HashMap<MessageId, Vec<BodyAttachment>>,
    cid_cache: &CidCache,
) {
    use sha2::{Digest, Sha256};

    let Some(envelope) = envelopes
        .iter()
        .find(|env| env.subject == "Meeting moved to Thursday")
    else {
        return;
    };
    let ics = mock_meeting_invite_ics();
    let bytes = ics.into_bytes();
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    let size = bytes.len() as u64;
    cid_cache
        .borrow_mut()
        .insert(sha256.clone(), (bytes, "text/calendar".to_string()));
    attachments_by_id.insert(
        envelope.id,
        vec![BodyAttachment {
            filename: "invite.ics".to_string(),
            mime: "text/calendar".to_string(),
            sha256,
            size,
        }],
    );
}
