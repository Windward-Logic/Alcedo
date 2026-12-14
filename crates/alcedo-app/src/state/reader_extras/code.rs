//! The verification-code box and its Copy (Phase 7, task 7.6), as GNOME's
//! `verification_code.rs`: the code the shared detector finds in the open
//! message, shown when "Show verification codes" is on. Copy puts the code on
//! the clipboard through the clipboard seam, then does what the notification's
//! Copy does ([`notifying::code_copied`]): "Code copied", or the message to
//! Trash with Undo when "Delete verification codes after copying" is on.
//!
//! The detector runs once, when the body arrives, not on every patch. The code
//! itself is never logged, only its length.

use std::collections::HashMap;

use alcedo_core::MessageId;
use alcedo_html::{extract_verification_code, format_code_display};
use alcedo_i18n::tr;

use super::envelope_of_message;
use crate::contract::CodeBoxDto;
use crate::mail_document::MailBody;
use crate::state::desktop::notifying;
use crate::state::{AppState, Effect, IntentError, Outcome};

/// The code found in each shown message, `None` when it has none.
#[derive(Debug, Default)]
pub struct CodeBoxes {
    found: HashMap<MessageId, Option<String>>,
}

/// Look for a code in the body of `id`, which a reader shows. What no reader
/// shows any more is forgotten, so this holds codes of open messages only.
pub(in crate::state) fn detect(state: &mut AppState, id: MessageId, mail: &MailBody) {
    let subject = envelope_of_message(state, id)
        .map(|envelope| envelope.display_subject())
        .unwrap_or_default();
    let html = (!mail.html.trim().is_empty()).then_some(mail.html.as_str());
    let code = extract_verification_code(&subject, &mail.text, html).map(|found| found.code);
    let mut found = std::mem::take(&mut state.extras.code.found);
    found.insert(id, code);
    found.retain(|message, _| state.reader_of(*message).is_some() || *message == id);
    state.extras.code.found = found;
}

pub(in crate::state) fn dto(state: &AppState, id: MessageId) -> Option<CodeBoxDto> {
    if !state.settings.show_verification_codes {
        return None;
    }
    let code = state.extras.code.found.get(&id)?.as_deref()?;
    Some(CodeBoxDto {
        text: format_code_display(code),
        copy_label: tr!("Copy"),
    })
}

pub(in crate::state) fn copy(
    state: &mut AppState,
    id: MessageId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let code = state
        .extras
        .code
        .found
        .get(&id)
        .cloned()
        .flatten()
        .filter(|_| state.settings.show_verification_codes)
        .ok_or(IntentError::UnknownMessage)?;
    let envelope = envelope_of_message(state, id)
        .cloned()
        .ok_or(IntentError::UnknownMessage)?;
    tracing::debug!(length = code.len(), "a verification code was copied");
    out.effects.push(Effect::CopyText { text: code });
    notifying::code_copied(state, &envelope, out);
    Ok(())
}
