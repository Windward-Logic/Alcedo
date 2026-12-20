//! The echo extension's screen rules: pure decisions, no I/O.

use alcedo_app::activity_log::ActivityOutcome;
use alcedo_app::contract::PreferencesTab;
use alcedo_app::extension_rules::{
    ActionIcon, ComposerBodyChange, ComposerFacts, ComposerSend, ComposerToolIcon,
    ComposerToolSpec, DateTimeAnswer, DateTimeChip, DateTimePreset, DateTimeQuestion,
    DateTimeSummary, ExtActionSpec, ExtActivity, ExtActivityKind, ExtDocument, ExtNotification,
    ExtOutcome, ExtToastButton, ExtensionGroupSpec, ExtensionPageSpec, ExtensionPageTarget,
    ExtensionRefusal, ExtensionRules, InviteFacts, SearchSaveContext, SelectedMessage, SentFacts,
    SpaceSpec, UndoToast,
};
use alcedo_app::extension_views::{MailViewSpec, ViewSection};
use alcedo_app::mock_rich::HOSTILE_CASES;
use alcedo_core::{AccountId, ComposeDraft, ComposeFormat, Envelope, ExtensionListId, MessageId};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Event, HostAnswer, HostRequest, LIST, NAME, Request, STARRED, UNREAD};

/// The action id of the row menu's "Echo".
const ECHO_ACTION: &str = "echo";
/// The action id of the row menu's "Echo when…".
const WHEN_ACTION: &str = "when";
/// The action id of the sent toast's "Echo sent".
const SENT_ACTION: &str = "sent";
/// The action id of the Send menu's "Echo later…".
const LATER_ACTION: &str = "later";
/// The earliest year a typed date and time may have.
const FIRST_YEAR: i32 = 2030;
/// The action id of a saved search row's "Echo menu".
const MENU_ACTION: &str = "menu";
/// The action id of the save menu's "Save as echo…".
const SAVE_ACTION: &str = "save";
/// The sidebar section of the two saved searches.
const SECTION: &str = "Echo searches";
/// The web components of the groups under General and under Composing.
const GROUP: &str = "group";
const COMPOSING_GROUP: &str = "composing";
/// The action id of the main menu's "Echo guide".
const GUIDE_ACTION: &str = "guide";
/// The composer tool "Echo tool", and its letter for Ctrl+Shift.
const TOOL: &str = "tool";
const TOOL_LETTER: char = 'e';
/// The "Echo space" on the rail, and its web component.
const SPACE: &str = "space";
/// The id of the echo space's document, which holds the hostile cases.
const DOCUMENT: &str = "hostile";
/// The address every hostile case tries to reach, as the mock server's tracker
/// is swapped for the end-to-end run's counter (raw TCP on this port).
const COUNTED_TRACKER: &str = "https://127.0.0.1:18443";
/// The address of the document's `mailto:` link, which must start a message.
const DOCUMENT_MAIL_ADDRESS: &str = "echo-notes@example.com";
/// The file names of invitations echo always takes ("Add to Calendar").
const INVITE_FILE_PREFIX: &str = "echo-";
/// What echo opens its own Preferences page with, from the echo space.
const PAGE_FOCUS: &str = "echo-focus";
/// What "Echo upper" adds to an HTML body, which the app must take out.
const HOSTILE_TAIL: &str = r#"<p onclick="echo()">echo</p><script>echo()</script>"#;

/// What the composer panel asks of the tool after it opened.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum ToolRequest {
    /// "Echo upper": the body upper-cased, with a script and a handler.
    Upper,
}

/// What the page asks of the rules alone; the engine side never sees it.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum PageRequest {
    /// Asked by the reader bar and the group each time they are mounted.
    GetState,
    SetSwitch {
        on: bool,
    },
    /// The reader bar's "Echo notify".
    Notify,
    /// The Echo page's "Echo host": the host side answers the rules.
    AskHost,
    /// Asked by the echo space each time it is mounted.
    GetSpace,
    /// The Echo page's "Echo takes invites" switch.
    SetTakeInvites {
        on: bool,
    },
    /// The echo space's "Echo settings": its Preferences page, at a focus.
    OpenPage,
    /// The echo space's "Echo activity": Activity Log rows and a toast with
    /// a button.
    ShowActivity,
    /// The Echo page's "Echo pick": the host side asks for a file.
    PickFile,
}

pub struct EchoRules {
    /// The saved searches in sidebar order.
    searches: Vec<ExtensionListId>,
    is_folded: bool,
    /// The message the reader bar is for: one opened in the "Echo" list.
    bar_message: Option<MessageId>,
    /// The account of the message last read, which the echo draft is from.
    read_account: Option<AccountId>,
    is_switch_on: bool,
    /// How often "Echo activity" was pressed, which its toast button hands back.
    activity_presses: u32,
    /// How often the space hooks were called, which the echo space shows.
    space_shown: u32,
    space_left: u32,
    /// The person's own addresses and the network, as last told.
    addresses: Vec<String>,
    online: Option<bool>,
    /// Whether it takes every invitation's "Add to Calendar", not only
    /// files named `echo-…`. Set on its page: the end-to-end runs cannot
    /// set the app's environment, and the free path stays tested with it off.
    takes_invites: bool,
}

impl Default for EchoRules {
    fn default() -> Self {
        Self {
            searches: vec![STARRED, UNREAD],
            is_folded: false,
            bar_message: None,
            read_account: None,
            is_switch_on: false,
            activity_presses: 0,
            space_shown: 0,
            space_left: 0,
            addresses: Vec::new(),
            online: None,
            takes_invites: false,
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

    /// What the Echo page shows of the own addresses, the network and its
    /// invitation switch.
    fn facts_state(&self) -> Value {
        json!({
            "type": "Facts",
            "addresses": self.addresses,
            "online": self.online,
            "takesInvites": self.takes_invites,
        })
    }

    fn facts(&self) -> ExtOutcome {
        ExtOutcome {
            web: vec![self.facts_state()],
            ..ExtOutcome::default()
        }
    }

    fn space_state(&self) -> ExtOutcome {
        ExtOutcome {
            web: vec![json!({
                "type": "Space",
                "shown": self.space_shown,
                "left": self.space_left,
            })],
            ..ExtOutcome::default()
        }
    }

    fn answer(&mut self, request: PageRequest) -> ExtOutcome {
        let web = match request {
            PageRequest::GetState => {
                vec![self.bar_state(), self.switch_state(), self.facts_state()]
            }
            PageRequest::SetTakeInvites { on } => {
                self.takes_invites = on;
                vec![self.facts_state()]
            }
            PageRequest::OpenPage => {
                return ExtOutcome {
                    open_extension_page: Some(ExtensionPageTarget {
                        page: NAME.into(),
                        focus: Some(PAGE_FOCUS.into()),
                    }),
                    ..ExtOutcome::default()
                };
            }
            PageRequest::ShowActivity => return self.activity(),
            PageRequest::SetSwitch { on } => {
                self.is_switch_on = on;
                vec![self.switch_state()]
            }
            PageRequest::Notify => return self.notice(),
            PageRequest::AskHost => return host_request(&HostRequest::Hello),
            PageRequest::PickFile => return host_request(&HostRequest::PickFile),
            PageRequest::GetSpace => {
                return ExtOutcome {
                    documents: vec![hostile_document()],
                    ..self.space_state()
                };
            }
        };
        ExtOutcome {
            web,
            ..ExtOutcome::default()
        }
    }

    /// A notification that opens the message the reader bar is for.
    fn notice(&self) -> ExtOutcome {
        ExtOutcome {
            notify: Some(ExtNotification {
                title: "Echo notice".into(),
                body: "From the echo bar".into(),
                open_message: self.bar_message,
                tag: NAME.into(),
                shown_while_attended: false,
            }),
            ..ExtOutcome::default()
        }
    }

    /// "Echo activity": a row that repeats are not written for (its key is
    /// the same each time), a row with an address that holds a made-up
    /// password, which the app must take out, and a toast whose "Show"
    /// button comes back to `toast_button_pressed` with the press's number.
    fn activity(&mut self) -> ExtOutcome {
        self.activity_presses += 1;
        let row = |title: &str, key: Option<&str>| ExtActivity {
            kind: ExtActivityKind::Sync,
            outcome: ActivityOutcome::Success,
            account: "Echo account".into(),
            title: title.into(),
            detail: String::new(),
            debug: "kind: echo".into(),
            repeat_key: key.map(str::to_string),
        };
        ExtOutcome {
            activity: vec![
                row("Echo up to date", Some("ok")),
                row(
                    "Echo reached https://echo-user:pw-PLANTED@echo.example/feed",
                    None,
                ),
            ],
            toast_button: Some(ExtToastButton {
                text: "Echo toast with button".into(),
                label: "Show".into(),
                payload: json!(self.activity_presses),
            }),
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
            // Delete in a saved search is the app's.
            handles_delete: false,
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
        handles_delete: true,
    }
}

/// A page that tries everything the policy and the sandbox must stop: all ten
/// hostile cases of the mock mails, pointed at the run's request counter,
/// and three that plant a function, a dialog and a style a script would
/// change. The extension does no sanitising, which is the point: the app's
/// policy is the only wall. It ends with a plain link, which must reach the
/// opener through the app's link rules and nothing else.
fn hostile_document() -> ExtDocument {
    let cases: String = HOSTILE_CASES
        .iter()
        .map(|case| {
            format!(
                "<div class=\"case\" data-case=\"{}\">{}</div>",
                case.name, case.html
            )
        })
        .collect();
    let planted = format!(
        "<script>window.plantedScript = function () {{}}; alert('echo'); \
         new Image().src = '{COUNTED_TRACKER}/hit?planted-script'</script>\
         <img src=\"x\" onerror=\"window.plantedHandler = function () {{}}\">\
         <a id=\"script-link\" href=\"javascript:window.plantedLink = function () {{}}\">script link</a>"
    );
    let html = format!(
        "<html><head><title>Echo document</title>\
         <style>#probe {{ color: rgb(1, 2, 3); }}</style></head><body>\
         <h1 id=\"probe\">Echo document</h1>{planted}{cases}\
         <p><a id=\"plain-link\" href=\"https://example.org/echo-link\">plain link</a></p>\
         <p><a id=\"mail-link\" href=\"mailto:{DOCUMENT_MAIL_ADDRESS}\" rel=\"noopener noreferrer\">mail link</a></p>\
         <p><a id=\"file-link\" href=\"file:///etc/hostname\">file link</a></p>\
         </body></html>"
    )
    .replace("https://tracker.invalid", COUNTED_TRACKER);
    ExtDocument {
        id: DOCUMENT.into(),
        html,
    }
}

fn action(id: &str, label: &str) -> ExtActionSpec {
    ExtActionSpec {
        id: id.into(),
        label: label.into(),
        needs_one_message: false,
    }
}

/// `request` for the host side.
fn host_request(request: &HostRequest) -> ExtOutcome {
    ExtOutcome {
        host: serde_json::to_value(request).into_iter().collect(),
        ..ExtOutcome::default()
    }
}

fn toast(text: impl Into<String>) -> ExtOutcome {
    ExtOutcome {
        toast: Some(text.into()),
        ..ExtOutcome::default()
    }
}

/// What a date and time question of "Echo later…" carries: the composer it is
/// about, which a question asked again must name again.
#[derive(serde::Serialize, Deserialize)]
struct LaterToken {
    later: u32,
}

/// The question "Echo when…" asks, or "Echo later…" for the message in
/// `composer`, with why the last answer would not do.
fn when_question(message: Option<&str>, composer: Option<u32>) -> ExtOutcome {
    let presets = DateTime::from_timestamp(1_893_974_400, 0)
        .map(|at| DateTimePreset {
            label: "Echo Monday".into(),
            at,
        })
        .into_iter()
        .collect();
    ExtOutcome {
        ask_date_time: Some(DateTimeQuestion {
            heading: "Echo when?".into(),
            confirm_label: "Echo it".into(),
            message: message.map(str::to_string),
            presets,
            default: NaiveDate::from_ymd_opt(FIRST_YEAR, 1, 2)
                .and_then(|date| date.and_hms_opt(9, 0, 0))
                .unwrap_or_default(),
            time_chips: NaiveTime::from_hms_opt(18, 0, 0)
                .map(|time| DateTimeChip {
                    label: "Echo 18:00".into(),
                    time,
                })
                .into_iter()
                .collect(),
            summary: None,
            composer,
            token: composer
                .and_then(|later| serde_json::to_value(LaterToken { later }).ok())
                .unwrap_or(Value::Null),
        }),
        ..ExtOutcome::default()
    }
}

/// A message "activating" a row of the "Echo" list opens.
fn echo_draft(account: AccountId) -> ComposeDraft {
    ComposeDraft {
        account_id: account,
        to: vec!["echo@example.com".into()],
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: "Echo draft".into(),
        body_text: "Echo body".into(),
        format: ComposeFormat::Plain,
        request_mdn: false,
        tracking_pixel_url: None,
        attachments: Vec::new(),
        inlines: Vec::new(),
        collect_outgoing_contacts: false,
        in_reply_to: None,
        references: None,
        thread_id: None,
        approve_contact_email: None,
        sign: false,
        encrypt: false,
        autocrypt_header: None,
        identity_id: None,
        custom_from: None,
        imap_draft: None,
        reaction_emoji: None,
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
        vec![
            action(ECHO_ACTION, "Echo"),
            action(WHEN_ACTION, "Echo when…"),
        ]
    }

    fn message_action_enabled(
        &self,
        id: &str,
        view: Option<ExtensionListId>,
        _selection: &[SelectedMessage],
    ) -> bool {
        id != ECHO_ACTION || view == Some(LIST)
    }

    fn run_message_action_with(&mut self, id: &str, selection: &[SelectedMessage]) -> ExtOutcome {
        match id {
            ECHO_ACTION => toast(format!("Echo: {} message(s)", selection.len())),
            WHEN_ACTION => when_question(None, None),
            _ => ExtOutcome::default(),
        }
    }

    fn describe_date_time(&self, _token: &Value, chosen: NaiveDateTime) -> Option<DateTimeSummary> {
        // Never refused: the end-to-end run has a refusal of its own, on answering.
        Some(DateTimeSummary {
            text: format!("Echo would be at {}", chosen.format("%Y-%m-%d %H:%M")),
            is_refused: false,
        })
    }

    fn answered(&mut self, token: Value, answer: DateTimeAnswer) -> ExtOutcome {
        let composer = LaterToken::deserialize(&token)
            .ok()
            .map(|token| token.later);
        let when: NaiveDateTime = match answer {
            DateTimeAnswer::Preset(at) => DateTime::<Utc>::naive_utc(&at),
            DateTimeAnswer::Custom(typed) if typed.year() < FIRST_YEAR => {
                return when_question(Some("Echo needs 2030 or later"), composer);
            }
            DateTimeAnswer::Custom(typed) => typed,
        };
        let when = when.format("%Y-%m-%d %H:%M").to_string();
        if let Some(composer) = composer {
            // Keeps nothing: the time goes with the message and back.
            return ExtOutcome {
                send_composer: Some(ComposerSend {
                    composer,
                    payload: Value::String(when),
                }),
                ..ExtOutcome::default()
            };
        }
        ExtOutcome {
            undo_toast: Some(UndoToast {
                text: format!("Echo at {when}"),
                payload: Value::String(when),
            }),
            ..ExtOutcome::default()
        }
    }

    fn send_menu(&self) -> Vec<ExtActionSpec> {
        vec![action(LATER_ACTION, "Echo later…")]
    }

    fn run_send_action(&mut self, id: &str, composer: u32) -> ExtOutcome {
        if id != LATER_ACTION {
            return ExtOutcome::default();
        }
        when_question(None, Some(composer))
    }

    fn composer_tools(&self) -> Vec<ComposerToolSpec> {
        vec![ComposerToolSpec {
            id: TOOL.into(),
            label: "Echo tool (Ctrl+Shift+E)".into(),
            icon: ComposerToolIcon::Preview,
            shortcut: Some(TOOL_LETTER),
        }]
    }

    /// Pressed: the composer's panel shows the body's length (never the
    /// body). "Echo upper": the body comes back upper-cased; in HTML with a
    /// script and a handler the app must take out.
    fn run_composer_tool(
        &mut self,
        tool: &str,
        composer: &ComposerFacts,
        payload: Option<Value>,
    ) -> ExtOutcome {
        if tool != TOOL {
            return ExtOutcome::default();
        }
        let Some(payload) = payload else {
            return ExtOutcome {
                web: vec![json!({
                    "type": "Tool",
                    "composer": composer.composer,
                    "length": composer.body.chars().count(),
                })],
                ..ExtOutcome::default()
            };
        };
        match ToolRequest::deserialize(&payload) {
            Ok(ToolRequest::Upper) => {
                let mut body = composer.body.to_uppercase();
                if composer.format == ComposeFormat::Html {
                    body.push_str(HOSTILE_TAIL);
                }
                ExtOutcome {
                    set_composer_body: Some(ComposerBodyChange {
                        composer: composer.composer,
                        body,
                    }),
                    ..ExtOutcome::default()
                }
            }
            Err(_) => ExtOutcome::default(),
        }
    }

    fn send_with_draft(&mut self, _payload: Value, draft: ComposeDraft) -> ExtOutcome {
        toast(format!("Echo later: {}", draft.subject))
    }

    fn send_cancelled(&mut self, _payload: Value) -> ExtOutcome {
        toast("Echo later cancelled")
    }

    fn undo(&mut self, payload: Value) -> ExtOutcome {
        let when = payload.as_str().unwrap_or_default();
        toast(format!("Echo undone: {when}"))
    }

    fn toast_button_pressed(&mut self, payload: Value) -> ExtOutcome {
        toast(format!("Echo shown: {payload}"))
    }

    fn delete_in_view(&mut self, view: ExtensionListId, _ids: &[MessageId]) -> Option<ExtOutcome> {
        (view == LIST).then(|| toast("Echo delete"))
    }

    fn activate_in_view(&mut self, view: ExtensionListId, _id: MessageId) -> Option<ExtOutcome> {
        let account = self.read_account.filter(|_| view == LIST)?;
        Some(ExtOutcome {
            open_draft: Some(echo_draft(account)),
            ..ExtOutcome::default()
        })
    }

    fn sent_toast_action(&self, _sent: &SentFacts) -> Option<ExtActionSpec> {
        Some(action(SENT_ACTION, "Echo sent"))
    }

    fn run_sent_toast_action(&mut self, id: &str, sent: &SentFacts) -> ExtOutcome {
        if id != SENT_ACTION {
            return ExtOutcome::default();
        }
        let thread = if sent.thread_id.is_some() {
            "thread"
        } else {
            "no thread"
        };
        toast(format!("Echo sent ran: {thread}"))
    }

    fn preferences_pages(&self) -> Vec<ExtensionPageSpec> {
        vec![ExtensionPageSpec {
            id: NAME.into(),
            title: "Echo".into(),
            icon: "mail".into(),
        }]
    }

    fn spaces(&self) -> Vec<SpaceSpec> {
        vec![SpaceSpec {
            id: SPACE.into(),
            title: "Echo space".into(),
            icon: ActionIcon::Calendar,
            palette_label: "Show Echo space".into(),
        }]
    }

    fn space_shown(&mut self, id: &str) -> ExtOutcome {
        if id != SPACE {
            return ExtOutcome::default();
        }
        self.space_shown += 1;
        self.space_state()
    }

    fn space_left(&mut self, id: &str) -> ExtOutcome {
        if id != SPACE {
            return ExtOutcome::default();
        }
        self.space_left += 1;
        self.space_state()
    }

    fn own_addresses_changed(&mut self, addresses: &[String]) -> ExtOutcome {
        self.addresses = addresses.to_vec();
        self.facts()
    }

    fn network_changed(&mut self, online: bool) -> ExtOutcome {
        self.online = Some(online);
        self.facts()
    }

    /// Takes an invitation named `echo-…`, or any while its switch is on, with
    /// a toast naming its first event; otherwise the app opens the file.
    fn add_invite_to_calendar(&mut self, invite: &InviteFacts) -> Option<ExtOutcome> {
        let named_for_echo = invite
            .file
            .as_ref()
            .is_some_and(|file| file.name.starts_with(INVITE_FILE_PREFIX));
        if !named_for_echo && !self.takes_invites {
            return None;
        }
        let summary = invite
            .drafts
            .first()
            .map_or("no event", |draft| draft.summary.as_str());
        let file = if invite.file.is_some() {
            "file"
        } else {
            "no file"
        };
        Some(toast(format!("Echo took invite: {summary} ({file})")))
    }

    fn reader_message_changed(
        &mut self,
        view: Option<ExtensionListId>,
        message: Option<&Envelope>,
    ) -> ExtOutcome {
        self.read_account = message
            .map(|envelope| envelope.account_id)
            .or(self.read_account);
        self.bar_message = message
            .filter(|_| view == Some(LIST))
            .map(|envelope| envelope.id);
        ExtOutcome {
            web: vec![self.bar_state()],
            ..ExtOutcome::default()
        }
    }

    fn preferences_groups(&self) -> Vec<ExtensionGroupSpec> {
        vec![
            ExtensionGroupSpec {
                id: GROUP.into(),
                tab: PreferencesTab::General,
            },
            ExtensionGroupSpec {
                id: COMPOSING_GROUP.into(),
                tab: PreferencesTab::Composing,
            },
        ]
    }

    fn help_actions(&self) -> Vec<ExtActionSpec> {
        vec![action(GUIDE_ACTION, "Echo guide")]
    }

    fn run_help_action(&mut self, id: &str) -> ExtOutcome {
        if id != GUIDE_ACTION {
            return ExtOutcome::default();
        }
        host_request(&HostRequest::GuideLength)
    }

    fn host_replied(&mut self, payload: Value) -> ExtOutcome {
        match serde_json::from_value::<HostAnswer>(payload) {
            Ok(HostAnswer::Hi) => toast("Echo host replied"),
            Err(_) => ExtOutcome::default(),
        }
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
    use alcedo_app::extension_rules::{DOCUMENT_MAX_BYTES, is_document_id};

    use super::*;

    #[test]
    fn the_echo_document_holds_every_hostile_case_and_fits_the_app_limits() {
        let document = hostile_document();
        assert!(is_document_id(&document.id));
        assert!(document.html.len() <= DOCUMENT_MAX_BYTES);
        for case in HOSTILE_CASES {
            let wanted = case
                .html
                .replace("https://tracker.invalid", COUNTED_TRACKER);
            assert!(document.html.contains(&wanted), "{}", case.name);
        }
        assert!(
            !document.html.contains("tracker.invalid"),
            "every address is the counter's"
        );
        for link in [
            r#"id="plain-link""#,
            r#"id="mail-link" href="mailto:echo-notes@example.com""#,
            r#"id="file-link" href="file:"#,
        ] {
            assert!(document.html.contains(link), "{link}");
        }
    }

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
