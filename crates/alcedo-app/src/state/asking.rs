//! The question on screen before something that cannot be undone: erasing
//! mail, or deleting, emptying or date-deleting a folder. Destructive commands
//! leave only through an accepted question. The main window asks one at a
//! time, in the order asked; a composer in a window of its own has its own,
//! about that message, so a question in one window never hides another's.

use std::collections::VecDeque;

use alcedo_core::{ComposeFormat, Folder, FolderId, MessageId};
use alcedo_i18n::{ntr, tr, trf};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

use super::composing::Place;
use super::desktop::attachments_open::{self, AttachmentCall, FileRef};
use super::desktop::launch;
use super::reader_extras::unsubscribe;
use super::replying::{self, Reply};
use super::sending::{self, Confirmed};
use super::{
    AppState, IntentError, Outcome, activity, composing, deleting, drafting, extensions, folding,
    intents, message_windows, notices,
};
use crate::contract::{
    ConfirmDto, DateFieldDto, DateTimeChoice, DateTimeSummaryDto, PatchKind, TimeChipDto,
    TimeFieldDto,
};
use crate::delete_text::{mixed_delete_dialog_copy, permanent_delete_dialog_copy};
use crate::draft_rules::RecoveryChoice;
use crate::extension_rules::{DateTimeAnswer, DateTimeQuestion};
use crate::folder_text::{
    QuestionText, delete_before_date_label, delete_before_question, delete_folder_question,
    empty_folder_question,
};
use crate::pending_delete::DeleteSplit;
use crate::send_rules::pre_send_question;
use alcedo_core::compose_status::queued_send_recovery_text;

/// The format a date field sends and is filled with.
const DATE_FIELD: &str = "%Y-%m-%d";
/// The same of a time field.
const TIME_FIELD: &str = "%H:%M";

#[derive(Debug, PartialEq)]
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
    /// Close the composer `composer`, which holds something, for the
    /// message a `mailto:` link from another program asked for (the link
    /// waits in the launch area).
    ReplaceDraftForLink {
        composer: u32,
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
    /// Open or save files of the open `message` of which `risky` may be
    /// unsafe; "Enable" enables those for this run, then does `then`.
    RiskyAttachment {
        message: MessageId,
        risky: Vec<FileRef>,
        then: AttachmentCall,
    },
    /// An attachment did not pass the check before it was opened; `body`
    /// says why. One button.
    CantOpenAttachment {
        body: String,
    },
    /// Unsubscribe from the list `message` came from.
    Unsubscribe(MessageId),
    /// The date and time an extension asks for, in the window `origin`.
    ExtensionDateTime {
        extension: &'static str,
        origin: notices::Place,
        question: Box<DateTimeQuestion>,
    },
}

#[derive(Debug)]
pub(super) struct Question {
    id: u32,
    ask: Ask,
}

impl Ask {
    /// The message being written that the question is about, wherever it
    /// is asked.
    fn about_composer(&self) -> Option<u32> {
        match self {
            Ask::DiscardDraft(composer)
            | Ask::SendFromOtherAccount(composer)
            | Ask::SendUnfinished(composer)
            | Ask::SwitchFormat { composer, .. }
            | Ask::ReplaceDraft { composer, .. }
            | Ask::ReplaceDraftForLink { composer } => Some(*composer),
            Ask::ExtensionDateTime { question, .. } => question.composer,
            _ => None,
        }
    }

    /// The message being written that the question is about. A Reply over
    /// it is asked in the main window, where the reply goes.
    fn composer(&self) -> Option<u32> {
        match self {
            Ask::DiscardDraft(composer)
            | Ask::SendFromOtherAccount(composer)
            | Ask::SendUnfinished(composer)
            | Ask::SwitchFormat { composer, .. } => Some(*composer),
            Ask::ExtensionDateTime {
                question, origin, ..
            } => question.composer.or(match origin {
                notices::Place::Composer(composer) => Some(*composer),
                _ => None,
            }),
            _ => None,
        }
    }
}

impl Ask {
    /// The mail the question is about, when the mail has a window of its own
    /// the question is asked in (GNOME parents such a dialog to that window).
    fn message(&self) -> Option<MessageId> {
        match self {
            Ask::Unsubscribe(message) => Some(*message),
            Ask::ExtensionDateTime {
                question,
                origin: notices::Place::MessageWindow(message),
                ..
            } if question.composer.is_none() => Some(*message),
            _ => None,
        }
    }
}

pub(super) fn ask(state: &mut AppState, ask: Ask, out: &mut Outcome) {
    let id = state.overlays.next_id();
    let question = Question { id, ask };
    if let Some(message) = question
        .ask
        .message()
        .filter(|message| state.window_readers.contains_key(message))
    {
        // Asked once per window; the main window's own question is not
        // touched, so one in a window never hides the other.
        state.overlays.message_questions.insert(message, question);
        message_windows::changed(state, message, out);
        return;
    }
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
            // A second question waits for the first. GNOME's dialogs would
            // cover it instead; here the question under the pointer never
            // changes before it is answered. The same question asked again
            // (a link clicked twice behind it, a key pressed twice before it
            // showed) is asked once.
            let questions = &mut state.overlays.questions;
            if questions.iter().any(|asked| asked.ask == question.ask) {
                return;
            }
            questions.push_back(question);
            out.patch(confirm_patch(state));
        }
    }
}

/// Ask what `extension` wants to know: in the composer's window the question
/// names, else in the window `origin`.
pub(super) fn ask_date_time(
    state: &mut AppState,
    extension: &'static str,
    question: DateTimeQuestion,
    origin: notices::Place,
    out: &mut Outcome,
) {
    let question = Box::new(question);
    ask(
        state,
        Ask::ExtensionDateTime {
            extension,
            origin,
            question,
        },
        out,
    );
}

/// Whether a question before sending `composer` is open or waiting, and the
/// message is still being written.
pub(super) fn asks_before_send(state: &AppState, composer: u32) -> bool {
    let is_about = |question: &Question| {
        matches!(
            question.ask,
            Ask::SendFromOtherAccount(id) | Ask::SendUnfinished(id) if id == composer
        )
    };
    state.composing.get(composer).is_some()
        && (state.overlays.questions.iter().any(is_about)
            || state
                .overlays
                .window_questions
                .get(&composer)
                .is_some_and(is_about))
}

/// Whether a question is open over the main window, or waiting there.
pub(super) fn is_asking(state: &AppState) -> bool {
    !state.overlays.questions.is_empty()
}

/// What the questions are about may have changed (a folder went): the main
/// window shows what can still be asked, and a recovery question that waited
/// for a free window is asked now.
pub(super) fn redraw(state: &mut AppState, out: &mut Outcome) {
    if is_asking(state) {
        drop_unaskable(state);
        out.patch(confirm_patch(state));
    }
    drafting::ask_about_recovered(state, out);
    sending::ask_about_queued(state, out);
}

/// Questions about a folder or a message that is gone can no longer be
/// asked; they are dropped, so they do not hold up those behind them.
fn drop_unaskable(state: &mut AppState) {
    let questions = std::mem::take(&mut state.overlays.questions);
    let askable: VecDeque<Question> = questions
        .into_iter()
        .filter(|question| state.question_dto(question).is_some())
        .collect();
    state.overlays.questions = askable;
}

/// Where the question `id` is asked: the main window, or the window of the
/// composer named.
#[derive(Clone, Copy)]
enum Asked {
    Main,
    Window(u32),
    MessageWindow(MessageId),
}

fn find_question(state: &AppState, id: u32) -> Option<(Asked, &Question)> {
    if let Some(question) = state.overlays.questions.iter().find(|q| q.id == id) {
        return Some((Asked::Main, question));
    }
    if let Some((message, question)) = state
        .overlays
        .message_questions
        .iter()
        .find(|(_, question)| question.id == id)
    {
        return Some((Asked::MessageWindow(*message), question));
    }
    state
        .overlays
        .window_questions
        .iter()
        .find(|(_, question)| question.id == id)
        .map(|(window, question)| (Asked::Window(*window), question))
}

fn take_question(
    state: &mut AppState,
    id: u32,
    asked: Asked,
    out: &mut Outcome,
) -> Option<Question> {
    match asked {
        // The next question is shown once the answer has been carried out:
        // the answer may take away what it is about.
        Asked::Main => {
            let questions = &mut state.overlays.questions;
            questions
                .iter()
                .position(|q| q.id == id)
                .and_then(|at| questions.remove(at))
        }
        Asked::Window(window) => {
            let question = state.overlays.window_questions.remove(&window);
            composing::patch(state, window, out);
            question
        }
        Asked::MessageWindow(message) => {
            let question = state.overlays.message_questions.remove(&message);
            message_windows::changed(state, message, out);
            question
        }
    }
}

/// The window of the mail `message` closed: its question goes with it.
pub(super) fn forget_message_window(state: &mut AppState, message: MessageId) {
    state.overlays.message_questions.remove(&message);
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
        // Only `AnswerDateTime` answers it; Cancel comes through here.
        Ask::ExtensionDateTime { .. } if accept => return Err(IntentError::InvalidDate),
        Ask::DeleteBefore { .. } if accept => Some(
            date.and_then(|date| NaiveDate::parse_from_str(date, DATE_FIELD).ok())
                .ok_or(IntentError::InvalidDate)?,
        ),
        _ => None,
    };
    let Some(question) = take_question(state, id, asked, out) else {
        return Ok(());
    };
    let answered = answer_question(state, question.ask, accept, other, through, now, out);
    after_answer(state, asked, out);
    answered
}

/// A date and time, or a preset, for the question `id`. One that cannot be
/// read, or a preset it does not offer, keeps the question open; an answer to
/// a question no longer asked does nothing.
pub(super) fn answer_date_time(
    state: &mut AppState,
    id: u32,
    choice: &DateTimeChoice,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some((asked, question)) = find_question(state, id) else {
        return Ok(());
    };
    let Ask::ExtensionDateTime { question, .. } = &question.ask else {
        return Ok(());
    };
    let answer = date_time_answer(question, choice).ok_or(IntentError::InvalidDate)?;
    let Some(Question {
        ask:
            Ask::ExtensionDateTime {
                extension,
                origin,
                question,
            },
        ..
    }) = take_question(state, id, asked, out)
    else {
        return Ok(());
    };
    extensions::answered(state, extension, question.token, answer, origin, out);
    after_answer(state, asked, out);
    Ok(())
}

fn date_time_answer(
    question: &DateTimeQuestion,
    choice: &DateTimeChoice,
) -> Option<DateTimeAnswer> {
    match choice {
        DateTimeChoice::Preset { index } => {
            let preset = question.presets.get(usize::try_from(*index).ok()?)?;
            Some(DateTimeAnswer::Preset(preset.at))
        }
        DateTimeChoice::Custom { date, time } => {
            parse_fields(date, time).map(DateTimeAnswer::Custom)
        }
    }
}

fn parse_fields(date: &str, time: &str) -> Option<NaiveDateTime> {
    let date = NaiveDate::parse_from_str(date, DATE_FIELD).ok()?;
    let time = NaiveTime::parse_from_str(time, TIME_FIELD).ok()?;
    Some(NaiveDateTime::new(date, time))
}

/// The line under the fields of the question `id`, asked of its extension,
/// and the question shown again with it.
pub(super) fn describe_date_time(
    state: &mut AppState,
    id: u32,
    date: &str,
    time: &str,
    out: &mut Outcome,
) {
    let Some((asked, question)) = find_question(state, id) else {
        return;
    };
    let Ask::ExtensionDateTime {
        extension,
        question,
        ..
    } = &question.ask
    else {
        return;
    };
    let (extension, token) = (*extension, question.token.clone());
    let summary = parse_fields(date, time)
        .and_then(|chosen| extensions::describe_date_time(state, extension, &token, chosen));
    let Some(Ask::ExtensionDateTime { question, .. }) =
        find_question_mut(state, id, asked).map(|question| &mut question.ask)
    else {
        return;
    };
    question.summary = summary;
    match asked {
        Asked::Main => out.patch(confirm_patch(state)),
        Asked::Window(window) => composing::patch(state, window, out),
        Asked::MessageWindow(message) => message_windows::changed(state, message, out),
    }
}

fn find_question_mut(state: &mut AppState, id: u32, asked: Asked) -> Option<&mut Question> {
    let overlays = &mut state.overlays;
    match asked {
        Asked::Main => overlays.questions.iter_mut().find(|q| q.id == id),
        Asked::Window(window) => overlays.window_questions.get_mut(&window),
        Asked::MessageWindow(message) => overlays.message_questions.get_mut(&message),
    }
}

/// What every answer is followed by.
fn after_answer(state: &mut AppState, asked: Asked, out: &mut Outcome) {
    if matches!(asked, Asked::Main) {
        drop_unaskable(state);
        out.patch(confirm_patch(state));
    }
    // A recovery question that waited for this one is asked now.
    drafting::ask_about_recovered(state, out);
    sending::ask_about_queued(state, out);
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
        Ask::ReplaceDraftForLink { composer } => {
            launch::answered(state, composer, accept, out);
        }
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
        Ask::RiskyAttachment {
            message,
            risky,
            then,
        } => {
            attachments_open::enable_and_go_on(state, message, risky, then, out);
        }
        Ask::CantOpenAttachment { .. } => {}
        Ask::Unsubscribe(message) => unsubscribe::go(state, message, out),
        // Cancelled: the extension is not told.
        Ask::ExtensionDateTime { .. } => {}
    }
    Ok(())
}

/// The date field of an extension's question, with its time and presets.
fn date_time_fields(question: &DateTimeQuestion) -> DateFieldDto {
    DateFieldDto {
        label: tr!("Date"),
        value: question.default.format(DATE_FIELD).to_string(),
        time: Some(Box::new(TimeFieldDto {
            label: tr!("Time"),
            value: question.default.format(TIME_FIELD).to_string(),
            presets: question
                .presets
                .iter()
                .map(|preset| preset.label.clone())
                .collect(),
            chips: question
                .time_chips
                .iter()
                .map(|chip| TimeChipDto {
                    label: chip.label.clone(),
                    value: chip.time.format(TIME_FIELD).to_string(),
                })
                .collect(),
            summary: question.summary.as_ref().map(|summary| DateTimeSummaryDto {
                text: summary.text.clone(),
                is_refused: summary.is_refused,
            }),
        })),
    }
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
    /// The main window's question: the first asked that can still be. `None`
    /// when nothing is asked, or everything asked about is gone.
    pub(super) fn confirm_dto(&self) -> Option<ConfirmDto> {
        self.overlays
            .questions
            .iter()
            .find_map(|question| self.question_dto(question))
    }

    /// The question over the window of the mail `message`, if it has one.
    pub(super) fn message_window_confirm_dto(&self, message: MessageId) -> Option<ConfirmDto> {
        self.question_dto(self.overlays.message_questions.get(&message)?)
    }

    /// The question over the window of `composer`, if it has one.
    pub(super) fn window_confirm_dto(&self, composer: u32) -> Option<ConfirmDto> {
        self.question_dto(self.overlays.window_questions.get(&composer)?)
    }

    #[expect(clippy::too_many_lines)]
    fn question_dto(&self, question: &Question) -> Option<ConfirmDto> {
        // Not about a message closed since it was asked: a Reply waiting
        // behind an accepted Discard is dropped with it, and opens nothing.
        if let Some(composer) = question.ask.about_composer() {
            self.composing.get(composer)?;
        }
        let mut date = None;
        let mut detail = None;
        let text = match &question.ask {
            Ask::ExtensionDateTime { question, .. } => {
                date = Some(date_time_fields(question));
                QuestionText {
                    title: question.heading.clone(),
                    body: question.message.clone().unwrap_or_default(),
                    accept_label: question.confirm_label.clone(),
                }
            }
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
            Ask::DiscardDraft(_) | Ask::ReplaceDraft { .. } | Ask::ReplaceDraftForLink { .. } => {
                QuestionText {
                    title: tr!("Discard draft?"),
                    body: tr!("Your message has not been sent."),
                    accept_label: tr!("Discard"),
                }
            }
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
                    time: None,
                });
                self.folder_question(*folder, delete_before_question)?
            }
            Ask::RiskyAttachment { message, risky, .. } => {
                attachments_open::risky_question_text(self, *message, risky)?
            }
            Ask::CantOpenAttachment { body } => QuestionText {
                title: tr!("Can’t open attachment"),
                body: body.clone(),
                accept_label: tr!("OK"),
            },
            Ask::Unsubscribe(message) => unsubscribe::question_text(self, *message)?,
        };
        Some(ConfirmDto {
            id: question.id,
            title: text.title,
            body: text.body,
            accept_label: text.accept_label,
            cancel_label: match question.ask {
                Ask::DiscardDraft(_)
                | Ask::ReplaceDraft { .. }
                | Ask::ReplaceDraftForLink { .. } => tr!("Keep editing"),
                // GNOME's words for the question before an unfinished message.
                Ask::SendUnfinished(_) => tr!("Keep Editing"),
                // Escape is its "not now"; it has no button.
                Ask::RestoreDrafts | Ask::FinishSending => String::new(),
                // GNOME's: one button.
                Ask::CantOpenAttachment { .. } => String::new(),
                _ => tr!("Cancel"),
            },
            other_label: matches!(question.ask, Ask::RestoreDrafts | Ask::FinishSending)
                .then(|| tr!("Discard")),
            date,
            detail,
            // Every other question is about removing mail or a draft, or
            // (GNOME's red Enable) letting a risky file through; the restore
            // questions' suggested answer keeps a message, the send
            // questions' sends one, and "Can't open" only tells.
            is_destructive: !matches!(
                question.ask,
                Ask::OpenLink { .. }
                    | Ask::RestoreDrafts
                    | Ask::FinishSending
                    | Ask::SendFromOtherAccount(_)
                    | Ask::SendUnfinished(_)
                    | Ask::CantOpenAttachment { .. }
                    | Ask::Unsubscribe(_)
                    | Ask::ExtensionDateTime { .. }
            ),
        })
    }

    /// GNOME's question before a send from an account other than the one on
    /// screen. `None` once the message is gone.
    fn other_account_question(&self, id: u32) -> Option<QuestionText> {
        // Wherever it is written: in the main window or a window of its own.
        let composer = self.composing.get(id)?;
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
        // Wherever it is written: in the main window or a window of its own.
        let composer = self.composing.get(id)?;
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
