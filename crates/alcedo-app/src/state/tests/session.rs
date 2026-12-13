//! The state and a mock engine together, for tests of what the engine answers.

use super::*;
use crate::contract::{ComposerDto, ConfirmDto, ToastDto};
use crate::mock_engine::EngineState;

/// The state and an engine, with the commands between them held until
/// [`Session::answer`], as over a slow connection.
pub(super) struct Session {
    pub engine: EngineState,
    pub state: AppState,
    pub unsent: Vec<UiCommand>,
}

impl Session {
    pub fn new(fixture: MockFixture, view: ViewKey) -> Self {
        let mut session = Self {
            state: state_with(&fixture, view),
            engine: EngineState::new(fixture),
            unsent: Vec::new(),
        };
        let start = session.state.start();
        session.unsent.extend(start.commands);
        session.answer();
        session
    }

    /// The state started again from `settings`, as a restart reads them.
    pub fn restarted(fixture: MockFixture, settings: SettingsDto) -> Self {
        let mut session = Self {
            state: state_from(&fixture, settings),
            engine: EngineState::new(fixture),
            unsent: Vec::new(),
        };
        let start = session.state.start();
        session.unsent.extend(start.commands);
        session.answer();
        session
    }

    /// The first account's inbox of the demo data, first row open.
    pub fn inbox() -> Self {
        let fixture = MockFixture::standard(base());
        let inbox = inbox_of(&fixture, 0).id;
        Self::new(fixture, ViewKey::Folder { id: inbox })
    }

    pub fn apply(&mut self, intent: Intent) -> Outcome {
        let out = self.state.apply_intent(intent, &base()).unwrap();
        self.unsent.extend(out.commands.iter().cloned());
        out
    }

    /// Deliver every held command, and those the replies cause.
    pub fn answer(&mut self) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        while !self.unsent.is_empty() {
            for command in std::mem::take(&mut self.unsent) {
                for event in self.engine.handle(command) {
                    let out = self.state.apply_event(event, &base());
                    self.unsent.extend(out.commands.iter().cloned());
                    outcomes.push(out);
                }
            }
        }
        outcomes
    }

    pub fn ids(&self) -> Vec<MessageId> {
        self.state.list.ids().collect()
    }

    pub fn row(&self, row: usize) -> MessageId {
        self.state.list.get(row).expect("a row").id
    }

    pub fn selected(&self) -> Vec<MessageId> {
        self.state.selected_rows().iter().map(|e| e.id).collect()
    }

    pub fn toasts(&self) -> Vec<ToastDto> {
        self.state.snapshot(0, &base()).toasts
    }

    pub fn toast_texts(&self) -> Vec<String> {
        self.toasts().into_iter().map(|t| t.text).collect()
    }

    pub fn question(&self) -> Option<ConfirmDto> {
        self.state.snapshot(0, &base()).confirm
    }

    /// The messages written in windows of their own, by id.
    pub fn windows(&self) -> Vec<ComposerDto> {
        self.state.snapshot(0, &base()).windows
    }

    /// The window of `id`, which must be open.
    pub fn window(&self, id: u32) -> ComposerDto {
        self.windows()
            .into_iter()
            .find(|window| window.id == id)
            .expect("a composer window")
    }

    /// Answer the question on screen.
    pub fn reply(&mut self, accept: bool) -> Outcome {
        let id = self.question().expect("a question").id;
        self.apply(Intent::AnswerConfirm {
            id,
            accept,
            date: None,
            other: false,
        })
    }
}

/// The composer windows `out` opens or brings forward, with their titles.
pub(super) fn shown_windows(out: &Outcome) -> Vec<(u32, String)> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ShowComposerWindow { composer, title } => Some((*composer, title.clone())),
            _ => None,
        })
        .collect()
}

/// The composer windows `out` closes.
pub(super) fn closed_windows(out: &Outcome) -> Vec<u32> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::CloseComposerWindow { composer } => Some(*composer),
            _ => None,
        })
        .collect()
}

pub(super) fn select_rows(session: &mut Session, rows: &[usize]) {
    let ids: Vec<MessageId> = rows.iter().map(|row| session.row(*row)).collect();
    session.apply(Intent::Select {
        ids: vec![ids[0]],
        mode: SelectMode::Replace,
    });
    for id in &ids[1..] {
        session.apply(Intent::Select {
            ids: vec![*id],
            mode: SelectMode::Toggle,
        });
    }
    session.answer();
}

pub(super) fn special_folder(
    fixture: &MockFixture,
    account: usize,
    special: SpecialUse,
) -> FolderId {
    fixture.folders[account]
        .1
        .iter()
        .find(|folder| folder.special == special)
        .expect("fixture folder")
        .id
}
