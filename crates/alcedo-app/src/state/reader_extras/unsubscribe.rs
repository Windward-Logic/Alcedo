//! The header's Unsubscribe button and its question (Phase 7, task 7.6), as
//! GNOME does it (`mail/reader.rs`): the question says what will happen; a
//! one-click list is asked by the engine, a `mailto:` one starts a message,
//! and a web page opens through the link policy.
//!
//! Nothing here sends a request itself: one-click goes to the engine as
//! [`UiCommand::OneClickUnsubscribe`] (which refuses private hosts), and the
//! demo engine only records it. Nothing about a message is logged.

use std::collections::HashSet;

use alcedo_core::{ListUnsubscribe, MessageId, UiCommand};
use alcedo_i18n::{tr, trf};

use super::{envelope_of_message, readers_changed};
use crate::activity_log::{ActivityOutcome, KIND_MAIL};
use crate::contract::{UnsubscribeDto, UnsubscribeState};
use crate::folder_text::QuestionText;
use crate::mailto::MailtoPrefill;
use crate::state::asking::{self, Ask};
use crate::state::desktop::launch;
use crate::state::{AppState, IntentError, Outcome, intents, notices};

/// Which messages are being unsubscribed from, or were.
#[derive(Debug, Default)]
pub struct Unsubscribing {
    /// A one-click request is with the engine.
    running: HashSet<MessageId>,
    /// The engine said it worked.
    done: HashSet<MessageId>,
}

/// What the message's `List-Unsubscribe` header offers, when it offers
/// something to do.
fn offer(state: &AppState, id: MessageId) -> Option<&ListUnsubscribe> {
    state
        .reader_of(id)?
        .body
        .as_ref()?
        .list_unsubscribe
        .as_ref()
        .filter(|list| list.has_action())
}

pub(in crate::state) fn dto(state: &AppState, id: MessageId) -> UnsubscribeDto {
    let area = &state.extras.unsubscribe;
    let unsubscribe_state = if offer(state, id).is_none() {
        UnsubscribeState::Unavailable
    } else if area.done.contains(&id) {
        UnsubscribeState::Done
    } else if area.running.contains(&id) {
        UnsubscribeState::Running
    } else {
        UnsubscribeState::Available
    };
    UnsubscribeDto {
        state: unsubscribe_state,
        label: match unsubscribe_state {
            UnsubscribeState::Done => tr!("Unsubscribed"),
            _ => tr!("Unsubscribe"),
        },
    }
}

/// The button was pressed: ask first. A message that offers nothing, or is
/// already being or done, asks nothing.
pub(in crate::state) fn act(
    state: &mut AppState,
    id: MessageId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if offer(state, id).is_none() {
        return Err(IntentError::UnknownMessage);
    }
    let area = &state.extras.unsubscribe;
    if area.running.contains(&id) || area.done.contains(&id) {
        return Ok(());
    }
    asking::ask(state, Ask::Unsubscribe(id), out);
    Ok(())
}

/// GNOME's question, with the words for what the list offers.
pub(in crate::state) fn question_text(state: &AppState, id: MessageId) -> Option<QuestionText> {
    let list = offer(state, id)?;
    let sender = envelope_of_message(state, id)?
        .from
        .first()
        .map(|address| address.display_name())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| tr!("this mailing list"));
    let body = if list.one_click {
        tr!(
            "Alcedo will send an unsubscribe request for you. You may still receive a few messages while it takes effect."
        )
    } else if let Some(mailto) = &list.mailto {
        trf!(
            "Alcedo will open a message to {address}. Send it to finish unsubscribing.",
            address = mailto.address
        )
    } else {
        tr!("Alcedo will open the sender’s unsubscribe page in your browser.")
    };
    Some(QuestionText {
        // TRANSLATORS: {sender} is a sender's name, or "this mailing list".
        title: trf!("Unsubscribe from {sender}?", sender = sender),
        body,
        accept_label: tr!("Unsubscribe"),
    })
}

/// The question was accepted: one-click, else a message to the list's
/// address, else the list's page.
pub(in crate::state) fn go(state: &mut AppState, id: MessageId, out: &mut Outcome) {
    let Some(list) = offer(state, id).cloned() else {
        return;
    };
    if list.one_click {
        // A second question for the same mail (one in the main window, one in
        // the mail's own) must not send the request twice.
        let area = &mut state.extras.unsubscribe;
        if area.done.contains(&id) || !area.running.insert(id) {
            return;
        }
        out.commands.push(UiCommand::OneClickUnsubscribe(id));
        readers_changed(state, id, out);
        return;
    }
    if let Some(mailto) = list.mailto {
        launch::open_link(
            state,
            MailtoPrefill {
                to: mailto.address,
                subject: mailto.subject.unwrap_or_else(|| "unsubscribe".to_string()),
                body: mailto.body.unwrap_or_default(),
                ..MailtoPrefill::default()
            },
            out,
        );
        return;
    }
    if let Some(url) = list.https {
        match intents::parse_link(&url) {
            Ok(link) => intents::carry_out_link(state, link, out),
            Err(error) => {
                tracing::debug!(%error, "an unsubscribe address was refused");
                notices::say_for_message(
                    state,
                    id,
                    tr!("Could not unsubscribe. Try the link in the message."),
                    out,
                );
            }
        }
    }
}

/// The engine's word on a one-click unsubscribe.
pub(in crate::state) fn finished(
    state: &mut AppState,
    id: MessageId,
    ok: bool,
    message: String,
    out: &mut Outcome,
) {
    let area = &mut state.extras.unsubscribe;
    area.running.remove(&id);
    if ok {
        area.done.insert(id);
    }
    let account = envelope_of_message(state, id)
        .and_then(|envelope| {
            state
                .accounts
                .iter()
                .find(|account| account.id == envelope.account_id)
        })
        .map(|account| account.email.clone())
        .unwrap_or_default();
    state.record_activity(
        KIND_MAIL,
        if ok {
            ActivityOutcome::Success
        } else {
            ActivityOutcome::Failure
        },
        message.clone(),
        &account,
        String::new(),
    );
    notices::say_for_message(state, id, message, out);
    readers_changed(state, id, out);
}
