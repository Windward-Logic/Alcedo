//! The question on screen before something that cannot be undone: erasing
//! mail, or deleting, emptying or date-deleting a folder. Destructive commands
//! leave only through an accepted question. The main window has one; a
//! composer in a window of its own has its own, about that message, so a
//! question in one window never hides another's.

use alcedo_core::{ComposeFormat, Folder, FolderId, MessageId};
use alcedo_i18n::{ntr, tr, trf};
use chrono::{DateTime, NaiveDate, TimeZone};

use super::composing::Place;
use super::replying::{self, Reply};
use super::sending::{self, Confirmed};
use super::{
    AppState, IntentError, Outcome, activity, composing, deleting, drafting, folding, intents,
};
use crate::contract::{ConfirmDto, DateFieldDto, PatchKind};
use crate::delete_text::{mixed_delete_dialog_copy, permanent_delete_dialog_copy};
use crate::draft_rules::RecoveryChoice;
use crate::folder_text::{
    QuestionText, delete_before_date_label, delete_before_question, delete_folder_question,
    empty_folder_question,
};
use crate::pending_delete::DeleteSplit;
use crate::send_rules::pre_send_question;
use alcedo_core::compose_status::queued_send_recovery_text;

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
    /// Send `composer` from its account, which is not the one on screen?
    SendFromOtherAccount(u32),
    /// Send `composer`, which has no subject or mentions a missing
    /// attachment?
    SendUnfinished(u32),
    /// The sends an earlier session did not finish: restore them, discard
    /// them, or (Escape) decide at the next start.
    FinishSending,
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

impl Ask {
    /// The message being written that the question is about. A Reply over
    /// it is asked in the main window, where the reply goes.
    fn composer(&self) -> Option<u32> {
        match self {
            Ask::DiscardDraft(composer)
            | Ask::SendFromOtherAccount(composer)
            | Ask::SendUnfinished(composer)
            | Ask::SwitchFormat { composer, .. } => Some(*composer),
            _ => None,
        }
    }
}

pub(super) fn ask(state: &mut AppState, ask: Ask, out: &mut Outcome) {
    let id = state.overlays.next_id();
    let question = Question { id, ask };
    match question
        .ask
        .composer()
        .filter(|composer| state.composing.is_window(*composer))
    {
        Some(window) => {
            state.overlays.window_questions.insert(window, question);
            composing::patch(state, window, out);
        }
        None => {
            state.overlays.question = Some(question);
            out.patch(confirm_patch(state));
        }
    }
}

/// Where the question `id` is asked: the main window, or the window of the
/// composer named.
#[derive(Clone, Copy)]
enum Asked {
    Main,
    Window(u32),
}

fn find_question(state: &AppState, id: u32) -> Option<(Asked, &Question)> {
    if let Some(question) = state.overlays.question.as_ref().filter(|q| q.id == id) {
        return Some((Asked::Main, question));
    }
    state
        .overlays
        .window_questions
        .iter()
        .find(|(_, question)| question.id == id)
        .map(|(window, question)| (Asked::Window(*window), question))
}

fn take_question(state: &mut AppState, asked: Asked, out: &mut Outcome) -> Option<Question> {
    match asked {
        Asked::Main => {
            let question = state.overlays.question.take();
            out.patch(confirm_patch(state));
            question
        }
        Asked::Window(window) => {
            let question = state.overlays.window_questions.remove(&window);
            composing::patch(state, window, out);
            question
        }
    }
}

/// The window of `composer` closed: its question goes with it.
pub(super) fn forget_window(state: &mut AppState, composer: u32) {
    state.overlays.window_questions.remove(&composer);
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
    let Some((asked, question)) = find_question(state, id) else {
        return Ok(());
    };
    let through = match question.ask {
        Ask::DeleteBefore { .. } if accept => Some(
            date.and_then(|date| NaiveDate::parse_from_str(date, DATE_FIELD).ok())
                .ok_or(IntentError::InvalidDate)?,
        ),
        _ => None,
    };
    let Some(question) = take_question(state, asked, out) else {
        return Ok(());
    };
    answer_question(state, question.ask, accept, other, through, now, out)?;
    // A recovery question that waited for this one is asked now.
    drafting::ask_about_recovered(state, out);
    sending::ask_about_queued(state, out);
    Ok(())
}

fn answer_question<Tz: TimeZone>(
    state: &mut AppState,
    ask: Ask,
    accept: bool,
    other: bool,
    through: Option<NaiveDate>,
    now: &DateTime<Tz>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    match ask {
        Ask::RestoreDrafts => drafting::answer_recovery(state, recovery_choice(accept, other), out),
        Ask::FinishSending => sending::answer_queued(state, recovery_choice(accept, other), out),
        _ if !accept => {}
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
            replying::open(state, message, reply, Place::Inline, now, out)?;
        }
        Ask::SwitchFormat { composer, format } => {
            composing::switch_format(state, composer, format, out);
        }
        Ask::SendFromOtherAccount(composer) => {
            sending::go_on(state, composer, Confirmed::OtherAccount, out);
        }
        Ask::SendUnfinished(composer) => {
            sending::go_on(state, composer, Confirmed::Unfinished, out);
        }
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

/// A recovery question's three buttons: Restore (accept), Discard (the
/// other button) and Escape (neither), which decides at the next start.
fn recovery_choice(accept: bool, other: bool) -> RecoveryChoice {
    if other {
        RecoveryChoice::Discard
    } else if accept {
        RecoveryChoice::Restore
    } else {
        RecoveryChoice::DecideLater
    }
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
    /// The main window's question. `None` when nothing is asked, or the
    /// folder asked about is gone.
    pub(super) fn confirm_dto(&self) -> Option<ConfirmDto> {
        self.question_dto(self.overlays.question.as_ref()?)
    }

    /// The question over the window of `composer`, if it has one.
    pub(super) fn window_confirm_dto(&self, composer: u32) -> Option<ConfirmDto> {
        self.question_dto(self.overlays.window_questions.get(&composer)?)
    }

    fn question_dto(&self, question: &Question) -> Option<ConfirmDto> {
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
            Ask::FinishSending => {
                let (title, body) = queued_send_recovery_text(self.queued_recovered_count());
                QuestionText {
                    title,
                    body,
                    accept_label: tr!("Restore"),
                }
            }
            Ask::SendFromOtherAccount(composer) => self.other_account_question(*composer)?,
            Ask::SendUnfinished(composer) => self.unfinished_question(*composer)?,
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
                // GNOME's words for the question before an unfinished message.
                Ask::SendUnfinished(_) => tr!("Keep Editing"),
                // Escape is its "not now"; it has no button.
                Ask::RestoreDrafts | Ask::FinishSending => String::new(),
                _ => tr!("Cancel"),
            },
            other_label: matches!(question.ask, Ask::RestoreDrafts | Ask::FinishSending)
                .then(|| tr!("Discard")),
            date,
            detail,
            // Every other question is about removing mail or a draft; the
            // restore questions' suggested answer keeps a message, and the
            // send questions' sends one.
            is_destructive: !matches!(
                question.ask,
                Ask::OpenLink { .. }
                    | Ask::RestoreDrafts
                    | Ask::FinishSending
                    | Ask::SendFromOtherAccount(_)
                    | Ask::SendUnfinished(_)
            ),
        })
    }

    /// GNOME's question before a send from an account other than the one on
    /// screen. `None` once the message is gone.
    fn other_account_question(&self, id: u32) -> Option<QuestionText> {
        let composer = self.composing.composer.as_ref().filter(|c| c.id == id)?;
        let viewing = composing::account_of(self, self.view)
            .and_then(|viewing| self.accounts.iter().find(|a| a.id == viewing))
            .map(|account| account.email.clone())
            .unwrap_or_else(|| tr!("another account"));
        let from = crate::recipients::Recipient::read(&composer.from)
            .address
            .map(|address| address.email)
            .unwrap_or_else(|| composer.from.trim().to_string());
        Some(QuestionText {
            title: tr!("Send from a different account?"),
            body: trf!(
                "This will send from {from_email}. You're viewing {viewing}.",
                from_email = from,
                viewing = viewing
            ),
            accept_label: tr!("Send anyway"),
        })
    }

    /// GNOME's question before a message with no subject or a missing
    /// attachment.
    fn unfinished_question(&self, id: u32) -> Option<QuestionText> {
        let composer = self.composing.composer.as_ref().filter(|c| c.id == id)?;
        let (title, body) = pre_send_question(
            composer.subject(),
            &composer.body,
            composer.parts.attachments().len(),
        )?;
        Some(QuestionText {
            title: title.to_string(),
            body,
            accept_label: tr!("Send Anyway"),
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
