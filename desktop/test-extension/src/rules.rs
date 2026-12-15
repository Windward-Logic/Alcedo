//! The echo extension's screen rules: pure decisions, no I/O.

use alcedo_app::extension_rules::{
    ExtActionSpec, ExtOutcome, ExtensionPageSpec, ExtensionRefusal, ExtensionRules,
};
use alcedo_app::extension_views::MailViewSpec;
use alcedo_core::{ExtensionListId, MessageId};
use serde_json::{Value, json};

use crate::{Event, LIST, NAME, Request};

/// The action id of the row menu's "Echo".
const ECHO_ACTION: &str = "echo";

#[derive(Default)]
pub struct EchoRules;

impl ExtensionRules for EchoRules {
    fn name(&self) -> &'static str {
        NAME
    }

    fn mail_views(&self) -> Vec<MailViewSpec> {
        vec![MailViewSpec {
            id: LIST,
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
        }]
    }

    fn view_opened(&mut self, id: ExtensionListId) -> ExtOutcome {
        ExtOutcome {
            engine: vec![to_value(&Request::Fill { list: id })],
            ..ExtOutcome::default()
        }
    }

    fn message_actions(&self) -> Vec<ExtActionSpec> {
        vec![ExtActionSpec {
            id: ECHO_ACTION.into(),
            label: "Echo".into(),
            needs_one_message: false,
        }]
    }

    fn run_message_action(&mut self, id: &str, selection: &[MessageId]) -> ExtOutcome {
        if id != ECHO_ACTION {
            return ExtOutcome::default();
        }
        ExtOutcome {
            toast: Some(format!("Echo: {} message(s)", selection.len())),
            ..ExtOutcome::default()
        }
    }

    fn preferences_pages(&self) -> Vec<ExtensionPageSpec> {
        vec![ExtensionPageSpec {
            id: NAME.into(),
            title: "Echo".into(),
            icon: "mail".into(),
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
        // Only a ping comes from the page; the list is filled by the rules.
        match serde_json::from_value::<Request>(payload) {
            Ok(ping @ Request::Ping { .. }) => Ok(ExtOutcome {
                engine: vec![to_value(&ping)],
                ..ExtOutcome::default()
            }),
            _ => Err(ExtensionRefusal {
                reason: "the echo page only sends ping",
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
    fn opening_the_echo_view_asks_the_engine_to_fill_it() {
        let outcome = EchoRules.view_opened(LIST);
        assert_eq!(outcome.engine, [json!({ "type": "Fill", "list": LIST })]);
    }

    #[test]
    fn the_page_cannot_ask_for_a_fill() {
        let fill = json!({ "type": "Fill", "list": LIST });
        assert!(EchoRules.on_web_intent(fill).is_err());
    }
}
