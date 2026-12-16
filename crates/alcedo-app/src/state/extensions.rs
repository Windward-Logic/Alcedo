//! The extensions' part of the screen: their sidebar rows and sections, their
//! views, their menu items and Preferences pages, and the routing of their
//! payloads.
//!
//! - A payload goes only to the extension it names: an engine event to that
//!   extension's rules, a page request to them, and what the rules ask for
//!   to that extension's engine side, page or host side.
//! - Nothing reaches the page unless the rules put it in `ExtOutcome::web`.
//! - A page request is refused when no extension has its name or when it
//!   weighs more than [`EXTENSION_PAYLOAD_MAX`]. Logs carry names, never
//!   payloads.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    AccountId, Envelope, ExtensionListId, ExtensionMessage, ListUnsubscribe, MessageId, UiCommand,
};
use alcedo_i18n::tr;

use super::reader::ReaderSlot;
use super::{AppState, Effect, IntentError, Outcome, contacts, intents, notices};
use crate::contract::{
    ExtensionGroupDto, ExtensionListDto, ExtensionRowDto, ExtensionSectionDto, ExtensionTabDto,
    HeaderToggleDto, MenuAnchor, MenuDto, MenuItemDto, MenuSectionDto, MenuSectionStyle,
    MenuTarget, PatchKind, PreferencesTab, ViewKey,
};
use crate::extension_rules::{
    EXTENSION_PAYLOAD_MAX, ExtActionSpec, ExtOutcome, ExtensionRules, SECTION_TITLE_MAX_CHARS,
    ViewLeave,
};
use crate::extension_views::MailViewSpec;
use crate::folder_bar::extension_sections;
use crate::folder_menu::FOLDER_SYNC;

/// Prefix of an extension's menu actions: `ext:<extension>:<action>`.
const ACTION_PREFIX: &str = "ext:";

/// The most of an unknown extension name an error keeps.
const NAME_SHOWN_CHARS: usize = 64;

/// The extensions' rules, in the order the app gave them, the sidebar rows as
/// last sent and what they were last told of the reader. Owned by
/// [`AppState`] alone.
#[derive(Default)]
pub(super) struct Extensions {
    rules: Vec<Box<dyn ExtensionRules + Send>>,
    shown_rows: Vec<ExtensionRowDto>,
    /// The extension view and main reader message of the last
    /// `reader_message_changed`.
    told_reader: (Option<ExtensionListId>, Option<MessageId>),
}

impl Extensions {
    /// # Panics
    /// If two extensions share a name, or a name holds `:`. Names route
    /// payloads and are cut out of `<extension>:<id>` action ids, so a build
    /// with such a set must not start.
    pub(super) fn new(rules: Vec<Box<dyn ExtensionRules + Send>>) -> Self {
        let mut names = HashSet::new();
        for name in rules.iter().map(|rules| rules.name()) {
            assert!(!name.contains(':'), "extension name {name:?} holds ':'");
            assert!(names.insert(name), "two extensions are named {name:?}");
        }
        let mut extensions = Self {
            rules,
            shown_rows: Vec::new(),
            told_reader: (None, None),
        };
        // What the first snapshot holds is not news to send.
        extensions.shown_rows = extensions.rows();
        extensions
    }

    fn named(&self, name: &str) -> Option<&(dyn ExtensionRules + Send)> {
        self.rules
            .iter()
            .find(|rules| rules.name() == name)
            .map(AsRef::as_ref)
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
            reorderable: spec.reorderable,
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
        commands,
        engine,
        web,
        host,
        show_view,
        toast,
        views_changed: changed,
        focus_search,
    } = outcome;
    out.commands.extend(commands);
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
    // Last, so the field of the view just shown takes the keyboard.
    if focus_search {
        out.patch(PatchKind::FocusSearch { select_all: false });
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
        // The save menu of the search on screen is the extensions' too.
        if state.search.is_some() {
            out.patch(PatchKind::ListChanged {
                list: state.list_meta(),
            });
        }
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

/// A click on the header of the sidebar section titled `title`.
pub(super) fn section_toggled(
    state: &mut AppState,
    title: &str,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    if title.chars().count() > SECTION_TITLE_MAX_CHARS {
        tracing::warn!("over-long sidebar section title refused");
        return Err(IntentError::SectionTitleTooLong);
    }
    tell_all(state, out, |rules| rules.section_toggled(title));
    Ok(())
}

/// Mail or contacts changed.
pub(super) fn mail_changed(state: &mut AppState, out: &mut Outcome) {
    tell_all(state, out, |rules| rules.mail_changed());
}

fn tell_all(
    state: &mut AppState,
    out: &mut Outcome,
    mut hook: impl FnMut(&mut Box<dyn ExtensionRules + Send>) -> ExtOutcome,
) {
    for index in 0..state.extensions.rules.len() {
        let rules = &mut state.extensions.rules[index];
        let name = rules.name();
        let outcome = hook(rules);
        apply(state, name, outcome, out);
    }
}

/// The address book is new or changed.
pub(super) fn contacts_changed(state: &mut AppState, out: &mut Outcome) {
    if state.extensions.rules.is_empty() {
        return;
    }
    let contacts = state.contacts.clone();
    tell_all(state, out, |rules| rules.contacts_changed(&contacts));
}

/// Tell the rules when the main reader's message, or the extension view it is
/// read in, is not what they were last told. Called after every change to the
/// screen, so no way of opening or closing a message can miss it. As with a
/// view's own hooks, a view asked for here is let go.
pub(super) fn reader_changed(state: &mut AppState, out: &mut Outcome) {
    if state.extensions.rules.is_empty() {
        return;
    }
    let view = match state.view {
        ViewKey::Extension { id } => Some(id),
        _ => None,
    };
    let shown = state.envelope_of(ReaderSlot::Main);
    let now = (view, shown.map(|envelope| envelope.id));
    if now == state.extensions.told_reader {
        return;
    }
    let message = shown.cloned();
    state.extensions.told_reader = now;
    tell_all(state, out, |rules| ExtOutcome {
        show_view: None,
        ..rules.reader_message_changed(view, message.as_ref())
    });
}

/// Whether any extension wants the sender of a reply approved.
pub(super) fn approves_on_reply(
    state: &AppState,
    from: &str,
    list_unsubscribe: &ListUnsubscribe,
) -> bool {
    state
        .extensions
        .rules
        .iter()
        .any(|rules| rules.approve_contact_on_reply(from, Some(list_unsubscribe), &state.contacts))
}

/// Whether no extension holds back the notification of `envelope`.
pub(super) fn allows_notification(state: &AppState, envelope: &Envelope) -> bool {
    state
        .extensions
        .rules
        .iter()
        .all(|rules| rules.allow_notification(envelope, &state.contacts))
}

/// The row `dragged` dropped on the row `target`: told to their extension,
/// when one extension shows both and both can be moved.
pub(super) fn views_reordered(
    state: &mut AppState,
    dragged: ExtensionListId,
    target: ExtensionListId,
    out: &mut Outcome,
) {
    let (Some((name, spec)), Some((owner, target_spec))) = (
        state.extensions.view(dragged),
        state.extensions.view(target),
    ) else {
        tracing::debug!("reorder of an extension view that is gone ignored");
        return;
    };
    if name != owner || !spec.reorderable || !target_spec.reorderable {
        tracing::debug!(extension = name, "extension rows cannot be reordered so");
        return;
    }
    let Some(rules) = state.extensions.named_mut(name) else {
        return;
    };
    let outcome = rules.views_reordered(dragged, target);
    apply(state, name, outcome, out);
}

/// The query that fills the view `id`, when a saved search does.
pub(super) fn search_query(state: &AppState, id: ExtensionListId) -> Option<String> {
    state.extensions.view(id)?.1.search_query
}

/// Whether the view `id` behaves like the unified inbox.
pub(super) fn is_inbox_like(state: &AppState, id: ExtensionListId) -> bool {
    state
        .extensions
        .view(id)
        .is_some_and(|(_, spec)| spec.inbox_like)
}

/// The menu of the row of view `id`: its extension's items, after Sync when
/// the view is inbox-like. `None` when there is nothing to offer.
pub(super) fn view_menu_dto(state: &AppState, id: ExtensionListId) -> Option<MenuDto> {
    let (name, spec) = state.extensions.view(id)?;
    let sync = spec.inbox_like.then(|| MenuItemDto {
        action: FOLDER_SYNC.to_string(),
        label: tr!("Sync"),
        enabled: !state.accounts.is_empty(),
        checked: None,
        shortcut: None,
        submenu: None,
    });
    let own: Vec<MenuItemDto> = state
        .extensions
        .named(name)?
        .view_menu(id)
        .into_iter()
        .map(|spec| item(name, &spec, true))
        .collect();
    let sections: Vec<MenuSectionDto> = [sync.into_iter().collect(), own]
        .into_iter()
        .filter(|items: &Vec<MenuItemDto>| !items.is_empty())
        .map(list_section)
        .collect();
    (!sections.is_empty()).then_some(MenuDto {
        anchor: MenuAnchor::Pointer,
        sections,
        back_label: tr!("Back"),
    })
}

/// The save menu of the search on screen.
pub(super) fn save_items(state: &AppState) -> Vec<MenuItemDto> {
    let Some(search) = state.search_save_context() else {
        return Vec::new();
    };
    state
        .extensions
        .rules
        .iter()
        .flat_map(|rules| {
            let name = rules.name();
            rules
                .search_save_actions(&search)
                .into_iter()
                .map(move |spec| item(name, &spec, true))
        })
        .collect()
}

fn list_section(items: Vec<MenuItemDto>) -> MenuSectionDto {
    MenuSectionDto {
        title: None,
        style: MenuSectionStyle::List,
        items,
    }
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
        menu.sections.push(list_section(items));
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

/// Run `ext:<extension>:<action>`: a view action of the row whose menu is
/// open (`menu`), a message action on the selected messages, an address action
/// on the open popover's address, or a save action on the search on screen. An
/// action no extension offers, or one not offered now, is `UnknownAction`.
pub(super) fn run_action(
    state: &mut AppState,
    action: &str,
    menu: Option<MenuTarget>,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let (extension, id) = action
        .strip_prefix(ACTION_PREFIX)
        .and_then(|rest| rest.split_once(':'))
        .ok_or(IntentError::UnknownAction)?;
    let row = match menu {
        Some(MenuTarget::View {
            view: ViewKey::Extension { id },
        }) => state
            .extensions
            .view(id)
            .filter(|(owner, _)| *owner == extension)
            .map(|_| id),
        _ => None,
    };
    let selection: Vec<_> = state.selected_rows().iter().map(|row| row.id).collect();
    let account = open_message_account(state);
    let popover_email = contacts::popover_email(state).ok();
    let search = state.search_save_context();
    let Some(rules) = state.extensions.named_mut(extension) else {
        return Err(IntentError::UnknownAction);
    };
    let name = rules.name();
    let offered = |specs: Vec<ExtActionSpec>| specs.into_iter().find(|spec| spec.id == id);
    let outcome = if let Some(view) = row.filter(|view| offered(rules.view_menu(*view)).is_some()) {
        tracing::info!(extension = name, action = id, "extension view action");
        rules.run_view_action(id, view)
    } else if let Some(spec) = offered(rules.message_actions()) {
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
    } else if let Some(search) =
        search.filter(|search| offered(rules.search_save_actions(search)).is_some())
    {
        tracing::info!(
            extension = name,
            action = id,
            "extension search save action"
        );
        rules.run_search_save_action(id, &search)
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

    /// The extensions' groups on the built-in tab `tab`, in order.
    pub(super) fn extension_group_dtos(&self, tab: PreferencesTab) -> Vec<ExtensionGroupDto> {
        self.extensions
            .rules
            .iter()
            .flat_map(|rules| {
                let name = rules.name();
                rules
                    .preferences_groups()
                    .into_iter()
                    .filter(move |group| group.tab == tab)
                    .map(move |group| ExtensionGroupDto {
                        id: format!("{name}:{}", group.id),
                        extension: name.to_string(),
                        group: group.id,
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
