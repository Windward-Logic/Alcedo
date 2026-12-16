//! The echo extension's screen rules: pure decisions, no I/O.

use alcedo_app::contract::PreferencesTab;
use alcedo_app::extension_rules::{
    ExtActionSpec, ExtOutcome, ExtensionGroupSpec, ExtensionPageSpec, ExtensionRefusal,
    ExtensionRules, SearchSaveContext,
};
use alcedo_app::extension_views::{MailViewSpec, ViewSection};
use alcedo_core::{Envelope, ExtensionListId, MessageId};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Event, LIST, NAME, Request, STARRED, UNREAD};

/// The action id of the row menu's "Echo".
const ECHO_ACTION: &str = "echo";
/// The action id of a saved search row's "Echo menu".
const MENU_ACTION: &str = "menu";
/// The action id of the save menu's "Save as echo…".
const SAVE_ACTION: &str = "save";
/// The sidebar section of the two saved searches.
const SECTION: &str = "Echo searches";
/// The web component of the group under General.
const GROUP: &str = "group";

/// What the page asks of the rules alone; the engine side never sees it.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum PageRequest {
    /// Asked by the reader bar and the group each time they are mounted.
    GetState,
    SetSwitch {
        on: bool,
    },
}

pub struct EchoRules {
    /// The saved searches in sidebar order.
    searches: Vec<ExtensionListId>,
    is_folded: bool,
    /// The message the reader bar is for: one opened in the "Echo" list.
    bar_message: Option<MessageId>,
    is_switch_on: bool,
}

impl Default for EchoRules {
    fn default() -> Self {
        Self {
            searches: vec![STARRED, UNREAD],
            is_folded: false,
            bar_message: None,
            is_switch_on: false,
        }
    }
}

impl EchoRules {
    fn bar_state(&self) -> Value {
        json!({ "type": "Bar", "message": self.bar_message })
    }

    fn switch_state(&self) -> Value {
        json!({ "type": "Switch", "on": self.is_switch_on })
    }

    fn answer(&mut self, request: PageRequest) -> ExtOutcome {
        let web = match request {
            PageRequest::GetState => vec![self.bar_state(), self.switch_state()],
            PageRequest::SetSwitch { on } => {
                self.is_switch_on = on;
                vec![self.switch_state()]
            }
        };
        ExtOutcome {
            web,
            ..ExtOutcome::default()
        }
    }

    fn search_view(&self, id: ExtensionListId) -> MailViewSpec {
        let (title, query) = if id == STARRED {
            ("Echo starred", "is:starred")
        } else {
            ("Echo unread", "is:unread")
        };
        MailViewSpec {
            title: title.into(),
            icon_name: "search",
            tooltip: query.into(),
            search_query: Some(query.into()),
            section: Some(ViewSection {
                title: SECTION.into(),
                collapsed: self.is_folded,
            }),
            reorderable: true,
            empty_title: "No messages",
            ..echo_view(id)
        }
    }
}

/// The plain "Echo" list, which the other views start from.
fn echo_view(id: ExtensionListId) -> MailViewSpec {
    MailViewSpec {
        id,
        title: "Echo".into(),
        icon_name: "mail",
        tooltip: "The first messages of the Inbox, from the echo extension".into(),
        unread: 0,
        status_detail: String::new(),
        column_scope: NAME.into(),
        search_query: None,
        section: None,
        reorderable: false,
        restore_on_start: false,
        inbox_like: false,
        sort_newest_first: true,
        loading: false,
        empty_title: "Nothing echoed yet",
        empty_description: None,
        header_toggle: None,
        handles_delete: false,
    }
}

fn action(id: &str, label: &str) -> ExtActionSpec {
    ExtActionSpec {
        id: id.into(),
        label: label.into(),
        needs_one_message: false,
    }
}

fn toast(text: impl Into<String>) -> ExtOutcome {
    ExtOutcome {
        toast: Some(text.into()),
        ..ExtOutcome::default()
    }
}

fn redraw() -> ExtOutcome {
    ExtOutcome {
        views_changed: true,
        ..ExtOutcome::default()
    }
}

impl ExtensionRules for EchoRules {
    fn name(&self) -> &'static str {
        NAME
    }

    fn mail_views(&self) -> Vec<MailViewSpec> {
        let searches = self.searches.iter().map(|id| self.search_view(*id));
        std::iter::once(echo_view(LIST)).chain(searches).collect()
    }

    fn view_opened(&mut self, id: ExtensionListId) -> ExtOutcome {
        // A saved search is filled by the app; filling it too would replace
        // its results.
        if id != LIST {
            return ExtOutcome::default();
        }
        ExtOutcome {
            engine: vec![to_value(&Request::Fill { list: id })],
            ..ExtOutcome::default()
        }
    }

    fn section_toggled(&mut self, title: &str) -> ExtOutcome {
        if title != SECTION {
            return ExtOutcome::default();
        }
        self.is_folded = !self.is_folded;
        redraw()
    }

    fn views_reordered(&mut self, dragged: ExtensionListId, target: ExtensionListId) -> ExtOutcome {
        let position = |id| self.searches.iter().position(|search| *search == id);
        let (Some(from), Some(to)) = (position(dragged), position(target)) else {
            return ExtOutcome::default();
        };
        let moved = self.searches.remove(from);
        self.searches.insert(to, moved);
        redraw()
    }

    fn view_menu(&self, id: ExtensionListId) -> Vec<ExtActionSpec> {
        if !self.searches.contains(&id) {
            return Vec::new();
        }
        vec![action(MENU_ACTION, "Echo menu")]
    }

    fn run_view_action(&mut self, id: &str, _view: ExtensionListId) -> ExtOutcome {
        if id != MENU_ACTION {
            return ExtOutcome::default();
        }
        toast("Echo menu ran")
    }

    fn search_save_actions(&self, _search: &SearchSaveContext) -> Vec<ExtActionSpec> {
        vec![action(SAVE_ACTION, "Save as echo…")]
    }

    fn run_search_save_action(&mut self, id: &str, search: &SearchSaveContext) -> ExtOutcome {
        if id != SAVE_ACTION {
            return ExtOutcome::default();
        }
        ExtOutcome {
            web: vec![json!({ "type": "SaveEcho", "query": search.query })],
            ..ExtOutcome::default()
        }
    }

    fn message_actions(&self) -> Vec<ExtActionSpec> {
        vec![action(ECHO_ACTION, "Echo")]
    }

    fn run_message_action(&mut self, id: &str, selection: &[MessageId]) -> ExtOutcome {
        if id != ECHO_ACTION {
            return ExtOutcome::default();
        }
        toast(format!("Echo: {} message(s)", selection.len()))
    }

    fn preferences_pages(&self) -> Vec<ExtensionPageSpec> {
        vec![ExtensionPageSpec {
            id: NAME.into(),
            title: "Echo".into(),
            icon: "mail".into(),
        }]
    }

    fn reader_message_changed(
        &mut self,
        view: Option<ExtensionListId>,
        message: Option<&Envelope>,
    ) -> ExtOutcome {
        self.bar_message = message
            .filter(|_| view == Some(LIST))
            .map(|envelope| envelope.id);
        ExtOutcome {
            web: vec![self.bar_state()],
            ..ExtOutcome::default()
        }
    }

    fn preferences_groups(&self) -> Vec<ExtensionGroupSpec> {
        vec![ExtensionGroupSpec {
            id: GROUP.into(),
            tab: PreferencesTab::General,
        }]
    }

    fn on_event(&mut self, payload: &Value) -> ExtOutcome {
        match serde_json::from_value::<Event>(payload.clone()) {
            Ok(Event::Pong { n }) => ExtOutcome {
                web: vec![json!({ "type": "Pong", "n": n })],
                ..ExtOutcome::default()
            },
            Err(_) => ExtOutcome::default(),
        }
    }

    fn on_web_intent(&mut self, payload: Value) -> Result<ExtOutcome, ExtensionRefusal> {
        if let Ok(request) = PageRequest::deserialize(&payload) {
            return Ok(self.answer(request));
        }
        // Of the engine's requests only a ping comes from the page; the list
        // is filled by the rules.
        match serde_json::from_value::<Request>(payload) {
            Ok(ping @ Request::Ping { .. }) => Ok(ExtOutcome {
                engine: vec![to_value(&ping)],
                ..ExtOutcome::default()
            }),
            _ => Err(ExtensionRefusal {
                reason: "the echo page does not send that",
            }),
        }
    }
}

fn to_value(request: &Request) -> Value {
    serde_json::to_value(request).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_reorder_swaps_its_rows() {
        let mut rules = EchoRules::default();
        let ids = |rules: &EchoRules| -> Vec<ExtensionListId> {
            rules.mail_views().iter().map(|view| view.id).collect()
        };
        assert_eq!(ids(&rules), [LIST, STARRED, UNREAD]);

        let outcome = rules.views_reordered(UNREAD, STARRED);

        assert!(outcome.views_changed);
        assert_eq!(ids(&rules), [LIST, UNREAD, STARRED]);
    }
}
