//! The one question on screen before something that cannot be undone: erasing
//! mail, or deleting, emptying or date-deleting a folder. Destructive commands
//! leave only through an accepted question.

use alcedo_core::{ComposeFormat, Folder, FolderId, MessageId};
use alcedo_i18n::{ntr, tr, trf};
use chrono::{DateTime, NaiveDate, TimeZone};

use super::replying::{self, Reply};
use super::{
    AppState, IntentError, Outcome, activity, composing, deleting, drafting, folding, intents,
};
use crate::contract::{ConfirmDto, DateFieldDto, PatchKind};
use crate::delete_text::{mixed_delete_dialog_copy, permanent_delete_dialog_copy};
use crate::folder_text::{
    QuestionText, delete_before_date_label, delete_before_question, delete_folder_question,
    empty_folder_question,
};
use crate::pending_delete::DeleteSplit;

/// The format a date field sends and is filled with.
const DATE_FIELD: &str = "%Y-%m-%d";

#[derive(Debug)]
pub(super) enum Ask {
    /// A delete with something permanent in it; Delete Permanently has nothing
    /// to send to Trash.
    Delete(DeleteSplit),
    DeleteFolder(FolderId),
    EmptyFolder(FolderId),
    /// A link whose text names `named` but which opens `url`.
    OpenLink {
        url: String,
        named: String,
    },
    /// Empty the activity log.
    ClearActivity,
    /// Close the composer `0`, which holds something.
    DiscardDraft(u32),
    /// Close the composer `composer`, which holds something, to reply to or
    /// forward `message` instead.
    ReplaceDraft {
        composer: u32,
        message: MessageId,
        reply: Reply,
    },
    /// Switch `composer` to `format`, which drops its formatting.
    SwitchFormat {
        composer: u32,
        format: ComposeFormat,
    },
    /// The drafts an earlier session left on this computer: restore them,
    /// discard them, or (Escape) decide at the next start.
    RestoreDrafts,
    /// `today` fills the date field.
    DeleteBefore {
        folder: FolderId,
        today: NaiveDate,
    },
}

#[derive(Debug)]
pub(super) struct Question {
    id: u32,
    ask: Ask,
}

pub(super) fn ask(state: &mut AppState, ask: Ask, out: &mut Outcome) {
    let id = state.overlays.next_id();
    state.overlays.question = Some(Question { id, ask });
    out.patch(confirm_patch(state));
}

/// An answer to a question no longer asked does nothing. A date that cannot be
/// read keeps the question open.
pub(super) fn answer<Tz: TimeZone>(
    state: &mut AppState,
    id: u32,
    accept: bool,
    other: bool,
    date: Option<&str>,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some(question) = state.overlays.question.as_ref().filter(|q| q.id == id) else {
        return Ok(());
    };
    let through = match question.ask {
        Ask::DeleteBefore { .. } if accept => Some(
            date.and_then(|date| NaiveDate::parse_from_str(date, DATE_FIELD).ok())
                .ok_or(IntentError::InvalidDate)?,
        ),
        _ => None,
    };
    let Some(question) = state.overlays.question.take() else {
        return Ok(());
    };
    out.patch(confirm_patch(state));
    if matches!(question.ask, Ask::RestoreDrafts) {
        drafting::answer_recovery(state, accept, other, out);
        return Ok(());
    }
    if !accept {
        return Ok(());
    }
    match question.ask {
        Ask::Delete(split) => deleting::delete_asked_about(state, split, now, out),
        // Checked when it was asked about, so it parses again.
        Ask::OpenLink { url, .. } => {
            let link = intents::parse_link(&url)?;
            intents::carry_out_link(state, link, out);
        }
        Ask::ClearActivity => activity::clear(state),
        Ask::DiscardDraft(composer) => composing::close(state, composer, out),
        Ask::ReplaceDraft {
            composer,
            message,
            reply,
        } => {
            composing::close(state, composer, out);
            replying::open(state, message, reply, now, out)?;
        }
        Ask::SwitchFormat { composer, format } => {
            composing::switch_format(state, composer, format, out);
        }
        Ask::RestoreDrafts => {}
        Ask::DeleteFolder(folder) => folding::delete_folder(state, folder, out),
        Ask::EmptyFolder(folder) => folding::empty_folder(state, folder, out),
        Ask::DeleteBefore { folder, .. } => {
            if let Some(through) = through {
                folding::delete_before(state, folder, through, out);
            }
        }
    }
    Ok(())
}

/// The question before a link whose text points somewhere else. It names the
/// host or address the link really goes to, which a long address can bury.
fn open_link_question(url: &str, named: &str) -> QuestionText {
    let target = url::Url::parse(url)
        .ok()
        .map(|url| match url.host_str() {
            Some(host) => host.to_string(),
            None => url.path().to_string(),
        })
        .unwrap_or_else(|| url.to_string());
    QuestionText {
        title: tr!("Open This Link?"),
        body: trf!(
            // TRANSLATORS: {named} is the address a link's text shows; {target} is where it really goes.
            "The link’s text says {named}, but it goes to {target}.",
            named = named,
            target = target
        ),
        accept_label: tr!("Open Link"),
    }
}

/// The question before HTML formatting is dropped, as Gmail, Outlook and
/// Apple Mail ask it.
fn switch_format_question(format: ComposeFormat) -> QuestionText {
    QuestionText {
        title: match format {
            ComposeFormat::Markdown => tr!("Switch to Markdown?"),
            ComposeFormat::Plain | ComposeFormat::Html => tr!("Switch to Plain Text?"),
        },
        body: tr!("The text is kept, but bold, links, lists and other formatting are removed."),
        accept_label: tr!("Switch"),
    }
}

/// The question at start-up about the drafts a crash left (GNOME's words).
fn restore_drafts_question(count: usize) -> QuestionText {
    let (title, body) = if count == 1 {
        (
            tr!("Restore unsent message?"),
            tr!("Alcedo saved a draft from your last session."),
        )
    } else {
        (
            ntr!(
                "Restore {n} unsent message?",
                "Restore {n} unsent messages?",
                count
            ),
            tr!("Alcedo saved drafts from your last session."),
        )
    };
    QuestionText {
        title,
        body,
        accept_label: tr!("Restore"),
    }
}

fn confirm_patch(state: &AppState) -> PatchKind {
    PatchKind::Confirm {
        confirm: state.confirm_dto(),
    }
}

impl AppState {
    /// `None` when nothing is asked, or the folder asked about is gone.
    pub(super) fn confirm_dto(&self) -> Option<ConfirmDto> {
        let question = self.overlays.question.as_ref()?;
        let mut date = None;
        let mut detail = None;
        let text = match &question.ask {
            Ask::OpenLink { url, named } => {
                detail = Some(url.clone());
                open_link_question(url, named)
            }
            Ask::ClearActivity => QuestionText {
                title: tr!("Clear activity log?"),
                body: tr!("This removes all entries for this session. This cannot be undone."),
                accept_label: tr!("Clear"),
            },
            Ask::Delete(split) => {
                let (title, body, accept_label) = if split.is_mixed() {
                    mixed_delete_dialog_copy(split.len())
                } else {
                    permanent_delete_dialog_copy(split.len())
                };
                QuestionText {
                    title,
                    body,
                    accept_label,
                }
            }
            Ask::DiscardDraft(_) | Ask::ReplaceDraft { .. } => QuestionText {
                title: tr!("Discard draft?"),
                body: tr!("Your message has not been sent."),
                accept_label: tr!("Discard"),
            },
            Ask::SwitchFormat { format, .. } => switch_format_question(*format),
            Ask::RestoreDrafts => restore_drafts_question(self.recovered_count()),
            Ask::DeleteFolder(id) => self.folder_question(*id, delete_folder_question)?,
            Ask::EmptyFolder(id) => self.folder_question(*id, empty_folder_question)?,
            Ask::DeleteBefore { folder, today } => {
                date = Some(DateFieldDto {
                    label: delete_before_date_label(),
                    value: today.format(DATE_FIELD).to_string(),
                });
                self.folder_question(*folder, delete_before_question)?
            }
        };
        Some(ConfirmDto {
            id: question.id,
            title: text.title,
            body: text.body,
            accept_label: text.accept_label,
            cancel_label: match question.ask {
                Ask::DiscardDraft(_) | Ask::ReplaceDraft { .. } => tr!("Keep editing"),
                // Escape is its "not now"; it has no button.
                Ask::RestoreDrafts => String::new(),
                _ => tr!("Cancel"),
            },
            other_label: matches!(question.ask, Ask::RestoreDrafts).then(|| tr!("Discard")),
            date,
            detail,
            // Every other question is about removing mail or a draft; the
            // restore question's suggested answer keeps a draft.
            is_destructive: !matches!(question.ask, Ask::OpenLink { .. } | Ask::RestoreDrafts),
        })
    }

    fn folder_question(
        &self,
        id: FolderId,
        words: fn(&Folder, &[Folder]) -> QuestionText,
    ) -> Option<QuestionText> {
        let folder = self.folder(id)?;
        let siblings = self.folders.get(&folder.account_id)?;
        Some(words(folder, siblings))
    }
}
