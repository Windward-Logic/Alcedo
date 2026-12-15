//! The extensions' part of the screen: their sidebar rows, their views, their
//! menu items and Preferences pages, and the routing of their payloads.
//!
//! - A payload goes only to the extension it names: an engine event to that
//!   extension's rules, a page request to them, and what the rules ask for
//!   to that extension's engine side, page or host side.
//! - Nothing reaches the page unless the rules put it in `ExtOutcome::web`.
//! - A page request is refused when no extension has its name or when it
//!   weighs more than [`EXTENSION_PAYLOAD_MAX`]. Logs carry names, never
//!   payloads.

use std::collections::HashMap;

use alcedo_core::{AccountId, ExtensionListId, ExtensionMessage, UiCommand};

use super::{AppState, Effect, IntentError, Outcome, contacts, intents, notices};
use crate::contract::{
    ExtensionListDto, ExtensionRowDto, ExtensionSectionDto, ExtensionTabDto, HeaderToggleDto,
    MenuDto, MenuItemDto, MenuSectionDto, MenuSectionStyle, PatchKind, ViewKey,
};
use crate::extension_rules::{
    EXTENSION_PAYLOAD_MAX, ExtActionSpec, ExtOutcome, ExtensionRules, ViewLeave,
};
use crate::extension_views::MailViewSpec;
use crate::folder_bar::extension_sections;

/// Prefix of an extension's menu actions: `ext:<extension>:<action>`.
const ACTION_PREFIX: &str = "ext:";

/// The most of an unknown extension name an error keeps.
const NAME_SHOWN_CHARS: usize = 64;

/// The extensions' rules, in the order the app gave them, and the sidebar
/// rows as last sent. Owned by [`AppState`] alone.
#[derive(Default)]
pub(super) struct Extensions {
    rules: Vec<Box<dyn ExtensionRules + Send>>,
    shown_rows: Vec<ExtensionRowDto>,
}

impl Extensions {
    pub(super) fn new(rules: Vec<Box<dyn ExtensionRules + Send>>) -> Self {
        let mut extensions = Self {
            rules,
            shown_rows: Vec::new(),
        };
        // What the first snapshot holds is not news to send.
        extensions.shown_rows = extensions.rows();
        extensions
    }

    fn named_mut(&mut self, name: &str) -> Option<&mut Box<dyn ExtensionRules + Send>> {
        self.rules.iter_mut().find(|rules| rules.name() == name)
    }

    /// Every extension's views, each with its extension's name.
    fn views(&self) -> Vec<(&'static str, MailViewSpec)> {
        self.rules
            .iter()
            .flat_map(|rules| {
                let name = rules.name();
                rules.mail_views().into_iter().map(move |spec| (name, spec))
            })
            .collect()
    }

    /// The extension that shows the view `id`, and the view.
    fn view(&self, id: ExtensionListId) -> Option<(&'static str, MailViewSpec)> {
        self.views().into_iter().find(|(_, spec)| spec.id == id)
    }

    /// The sidebar rows: the views without a section, then each section's,
    /// as GNOME's folder bar orders them.
    fn rows(&self) -> Vec<ExtensionRowDto> {
        let views = self.views();
        let names: HashMap<ExtensionListId, &'static str> =
            views.iter().map(|(name, spec)| (spec.id, *name)).collect();
        let specs: Vec<MailViewSpec> = views.into_iter().map(|(_, spec)| spec).collect();
        let row = |spec: &MailViewSpec| ExtensionRowDto {
            id: spec.id,
            extension: names.get(&spec.id).copied().unwrap_or_default().to_string(),
            title: spec.title.clone(),
            icon: spec.icon_name.to_string(),
            tooltip: spec.tooltip.clone(),
            unread: spec.unread,
            section: spec.section.as_ref().map(|section| ExtensionSectionDto {
                title: section.title.clone(),
                collapsed: section.collapsed,
            }),
        };
        let mut rows: Vec<ExtensionRowDto> = specs
            .iter()
            .filter(|spec| spec.section.is_none())
            .map(row)
            .collect();
        for (_, grouped) in extension_sections(&specs) {
            rows.extend(grouped.into_iter().map(row));
        }
        rows
    }
}

/// The sidebar rows now.
pub(super) fn rows(state: &AppState) -> Vec<ExtensionRowDto> {
    state.extensions.rows()
}

/// What a hook asked for, carried out for the extension `name`. A view the
/// hook names that the extension does not show is let go.
fn apply(state: &mut AppState, name: &'static str, outcome: ExtOutcome, out: &mut Outcome) {
    let ExtOutcome {
        engine,
        web,
        host,
        show_view,
        toast,
        views_changed: changed,
    } = outcome;
    out.commands.extend(engine.into_iter().map(|payload| {
        UiCommand::Extension(ExtensionMessage {
            extension: name.to_string(),
            payload,
        })
    }));
    for payload in web {
        out.patch(PatchKind::Extension {
            extension: name.to_string(),
            payload: Box::new(payload),
        });
    }
    out.effects
        .extend(host.into_iter().map(|payload| Effect::Extension {
            extension: name.to_string(),
            payload,
        }));
    if changed {
        views_changed(state, out);
    }
    if let Some(text) = toast {
        notices::say(state, text, out);
    }
    if let Some(id) = show_view {
        match state.extensions.view(id) {
            Some((owner, _)) if owner == name => {
                intents::switch_view(state, ViewKey::Extension { id }, out);
            }
            _ => tracing::warn!(extension = name, "extension asked to show a view it lacks"),
        }
    }
}

/// The rows, the list's title and toggle, and the status bar, drawn again.
/// The view on screen is left for "Everything" when no extension shows it
/// any more.
fn views_changed(state: &mut AppState, out: &mut Outcome) {
    let rows = state.extensions.rows();
    if rows != state.extensions.shown_rows {
        state.extensions.shown_rows = rows.clone();
        out.patch(PatchKind::ExtensionRows { rows });
    }
    let ViewKey::Extension { id } = state.view else {
        return;
    };
    if state.extensions.view(id).is_none() {
        tracing::info!("the extension view on screen is gone; showing every inbox");
        intents::switch_view(state, ViewKey::Everything, out);
        return;
    }
    out.patch(PatchKind::ListChanged {
        list: state.list_meta(),
    });
    out.patch(PatchKind::Status {
        status: state.status_dto(),
    });
}

/// An engine event for the extension it names; one for no extension is
/// dropped.
pub(super) fn engine_event(state: &mut AppState, message: ExtensionMessage, out: &mut Outcome) {
    let ExtensionMessage { extension, payload } = message;
    let Some(rules) = state.extensions.named_mut(&extension) else {
        tracing::debug!(extension = %shown_name(&extension), "event for no extension dropped");
        return;
    };
    let name = rules.name();
    let outcome = rules.on_event(&payload);
    apply(state, name, outcome, out);
}

/// A request from an extension's page.
pub(super) fn web_intent(
    state: &mut AppState,
    extension: &str,
    payload: serde_json::Value,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let Some(rules) = state.extensions.named_mut(extension) else {
        let name = shown_name(extension);
        tracing::warn!(extension = %name, "request for no extension refused");
        return Err(IntentError::UnknownExtension { name });
    };
    let name = rules.name();
    if !within_cap(&payload) {
        tracing::warn!(
            extension = name,
            "extension request over the size cap refused"
        );
        return Err(IntentError::ExtensionPayloadTooLarge);
    }
    let outcome = rules.on_web_intent(payload)?;
    apply(state, name, outcome, out);
    Ok(())
}

/// At most [`EXTENSION_PAYLOAD_MAX`] bytes, as JSON.
fn within_cap(payload: &serde_json::Value) -> bool {
    serde_json::to_vec(payload).is_ok_and(|bytes| bytes.len() <= EXTENSION_PAYLOAD_MAX)
}

/// An unknown name as an error and a log may show it: cut short.
fn shown_name(name: &str) -> String {
    name.chars().take(NAME_SHOWN_CHARS).collect()
}

/// The toggle in the header of the extension view `id`, which must be on
/// screen.
pub(super) fn header_toggled(
    state: &mut AppState,
    id: ExtensionListId,
    active: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if state.view != (ViewKey::Extension { id }) {
        return Err(IntentError::UnknownExtensionView);
    }
    let (name, _) = state
        .extensions
        .view(id)
        .ok_or(IntentError::UnknownExtensionView)?;
    let Some(rules) = state.extensions.named_mut(name) else {
        return Err(IntentError::UnknownExtensionView);
    };
    let outcome = rules.header_toggled(id, active);
    apply(state, name, outcome, out);
    Ok(())
}

/// Whether some extension shows the view `id`.
pub(super) fn has_view(state: &AppState, id: ExtensionListId) -> bool {
    state.extensions.view(id).is_some()
}

/// The view on screen changed from `left` to `entered` (the same view again
/// counts as entered, not left): the extensions of either are told. A view
/// a hook asks for on entering or leaving is let go, so the two can never
/// call each other.
pub(super) fn view_switched(
    state: &mut AppState,
    left: ViewKey,
    entered: ViewKey,
    out: &mut Outcome,
) {
    if let ViewKey::Extension { id } = left
        && left != entered
    {
        let leave = if entered == ViewKey::Search {
            ViewLeave::Search
        } else {
            ViewLeave::OtherList
        };
        call_on_view(state, id, out, |rules| rules.view_left(id, leave));
    }
    if let ViewKey::Extension { id } = entered {
        call_on_view(state, id, out, |rules| rules.view_opened(id));
    }
}

fn call_on_view(
    state: &mut AppState,
    id: ExtensionListId,
    out: &mut Outcome,
    hook: impl FnOnce(&mut Box<dyn ExtensionRules + Send>) -> ExtOutcome,
) {
    let Some((name, _)) = state.extensions.view(id) else {
        return;
    };
    let Some(rules) = state.extensions.named_mut(name) else {
        return;
    };
    let outcome = ExtOutcome {
        show_view: None,
        ..hook(rules)
    };
    apply(state, name, outcome, out);
}

/// The title, empty text and toggle of the extension view on screen.
pub(super) fn list_dto(state: &AppState) -> Option<Box<ExtensionListDto>> {
    let ViewKey::Extension { id } = state.view else {
        return None;
    };
    let (_, spec) = state.extensions.view(id)?;
    Some(Box::new(ExtensionListDto {
        title: spec.title,
        loading: spec.loading,
        empty_title: spec.empty_title.to_string(),
        empty_description: spec.empty_description.map(str::to_string),
        header_toggle: spec.header_toggle.map(|toggle| HeaderToggleDto {
            active: toggle.active,
            busy: toggle.busy,
            tooltip: toggle.tooltip,
        }),
    }))
}

/// The status bar's name and detail of the extension view `id`.
pub(super) fn status_title(state: &AppState, id: ExtensionListId) -> Option<(String, String)> {
    let (_, spec) = state.extensions.view(id)?;
    Some((spec.title, spec.status_detail))
}

/// The row menu's extension items, for the selection now.
fn message_items(state: &AppState) -> Vec<MenuItemDto> {
    let one = state.selection.len() == 1;
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .message_actions()
                .into_iter()
                .map(move |spec| item(name, &spec, !spec.needs_one_message || one))
        })
        .collect()
}

/// The row menu with the extensions' items as a last section, when there
/// are any.
pub(super) fn with_message_items(state: &AppState, mut menu: MenuDto) -> MenuDto {
    let items = message_items(state);
    if !items.is_empty() {
        menu.sections.push(MenuSectionDto {
            title: None,
            style: MenuSectionStyle::List,
            items,
        });
    }
    menu
}

/// The address popover's extension buttons.
pub(super) fn address_items(state: &AppState) -> Vec<MenuItemDto> {
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .address_actions()
                .into_iter()
                .map(move |spec| item(name, &spec, true))
        })
        .collect()
}

fn item(extension: &str, spec: &ExtActionSpec, enabled: bool) -> MenuItemDto {
    MenuItemDto {
        action: format!("{ACTION_PREFIX}{extension}:{}", spec.id),
        label: spec.label.clone(),
        enabled,
        checked: None,
        shortcut: None,
        submenu: None,
    }
}

/// Whether `action` names an extension's action (`ext:…`), which
/// [`run_action`] runs instead of the action table.
pub(super) fn is_extension_action(action: &str) -> bool {
    action.starts_with(ACTION_PREFIX)
}

/// Run `ext:<extension>:<action>`: a message action on the selected
/// messages, or an address action on the open popover's address. An action
/// no extension offers, or one not offered now, is `UnknownAction`.
pub(super) fn run_action(
    state: &mut AppState,
    action: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let (extension, id) = action
        .strip_prefix(ACTION_PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .ok_or(IntentError::UnknownAction)?;
    let selection: Vec<_> = state.selected_rows().iter().map(|row| row.id).collect();
    let account = open_message_account(state);
    let popover_email = contacts::popover_email(state).ok();
    let Some(rules) = state.extensions.named_mut(extension) else {
        return Err(IntentError::UnknownAction);
    };
    let name = rules.name();
    let offered = |specs: Vec<ExtActionSpec>| specs.into_iter().find(|spec| spec.id == id);
    let outcome = if let Some(spec) = offered(rules.message_actions()) {
        if spec.needs_one_message && selection.len() != 1 {
            return Err(IntentError::UnknownAction);
        }
        tracing::info!(extension = name, action = id, "extension message action");
        rules.run_message_action(id, &selection)
    } else if offered(rules.address_actions()).is_some() {
        let email = popover_email.ok_or(IntentError::NoSenderAddress)?;
        tracing::info!(extension = name, action = id, "extension address action");
        let outcome = rules.run_address_action(id, account, &email);
        contacts::close_sender(state);
        outcome
    } else {
        return Err(IntentError::UnknownAction);
    };
    apply(state, name, outcome, out);
    Ok(())
}

/// The account of the message open in the reader, when it is listed.
fn open_message_account(state: &AppState) -> Option<AccountId> {
    let reader = state.reader.as_ref()?;
    state
        .list
        .find(reader.id)
        .map(|envelope| envelope.account_id)
}

impl AppState {
    /// The extensions' Preferences tabs, in order.
    pub(super) fn extension_tab_dtos(&self) -> Vec<ExtensionTabDto> {
        self.extensions
            .rules
            .iter()
            .flat_map(|rules| {
                let name = rules.name();
                rules
                    .preferences_pages()
                    .into_iter()
                    .map(move |page| ExtensionTabDto {
                        id: format!("{name}:{}", page.id),
                        extension: name.to_string(),
                        page: page.id,
                        title: page.title,
                        icon: page.icon,
                    })
            })
            .collect()
    }

    pub(super) fn extension_address_items(&self) -> Vec<MenuItemDto> {
        address_items(self)
    }
}

impl AppState {
    /// A toast a host extension asked for.
    pub fn extension_toast(&mut self, text: String) -> Outcome {
        let mut out = Outcome::default();
        notices::say(self, text, &mut out);
        out
    }
}
