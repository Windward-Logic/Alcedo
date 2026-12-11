//! Operator and value autocomplete for the mail search field.

use alcedo_i18n::tr;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alcedo_app::search_suggestions::{
    Suggestion, SuggestionContext, SuggestionIcon, TokenSpan, apply_insert, highlight_needle,
    split_matches, suggestions_for_token, token_span, token_text,
};
use alcedo_core::{Address, Folder};
use relm4::gtk;
use relm4::gtk::glib;
use relm4::gtk::prelude::*;

use crate::folder_bar::folder_icon_name;
use crate::recipient_row::ContactBook;

struct CompleteState {
    suggestions: Vec<Suggestion>,
    span: TokenSpan,
}

/// GtkSearchEntry is not itself focusable; typing happens on the inner GtkText.
fn search_text_widget(entry: &gtk::SearchEntry) -> gtk::Widget {
    entry
        .delegate()
        .and_then(|delegate| delegate.dynamic_cast::<gtk::Widget>().ok())
        .unwrap_or_else(|| entry.clone().upcast())
}

fn widget_contains_focus(widget: &impl IsA<gtk::Widget>) -> bool {
    let widget = widget.as_ref();
    if widget.has_focus() {
        return true;
    }
    let mut child = widget.first_child();
    while let Some(node) = child {
        if widget_contains_focus(&node) {
            return true;
        }
        child = node.next_sibling();
    }
    false
}

fn search_field_is_active(entry: &gtk::SearchEntry) -> bool {
    search_text_widget(entry).has_focus() || widget_contains_focus(entry)
}

pub fn attach_search_autocomplete(
    entry: &gtk::SearchEntry,
    book: Rc<RefCell<ContactBook>>,
    sent: Rc<RefCell<Vec<Address>>>,
    folders: Rc<RefCell<Vec<(String, Vec<Folder>)>>>,
) {
    let listbox = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .activate_on_single_click(true)
        .can_focus(true)
        .css_classes(["alcedo-autocomplete"])
        .build();
    listbox.update_property(&[gtk::accessible::Property::Label(&tr!(
        "Search operator suggestions"
    ))]);

    let popover = gtk::Popover::builder()
        .autohide(false)
        .can_focus(false)
        .has_arrow(false)
        .css_classes(["alcedo-autocomplete-popover"])
        .child(&listbox)
        .build();
    popover.set_parent(entry);

    let state = Rc::new(RefCell::new(CompleteState {
        suggestions: Vec::new(),
        span: TokenSpan { start: 0, end: 0 },
    }));
    let inserting = Rc::new(Cell::new(false));
    let ignore_focus_leave = Rc::new(Cell::new(false));

    let refresh = {
        let entry = entry.clone();
        let popover = popover.clone();
        let listbox = listbox.clone();
        let book = book.clone();
        let sent = sent.clone();
        let folders = folders.clone();
        let state = state.clone();
        let inserting = inserting.clone();
        Rc::new(move || {
            if inserting.get() || !search_field_is_active(&entry) {
                return;
            }
            let text = entry.text().to_string();
            let cursor = entry.position().max(0) as usize;
            let span = token_span(&text, cursor);
            let token = token_text(&text, span);
            let today = chrono::Local::now()
                .date_naive()
                .format("%Y-%m-%d")
                .to_string();
            let items = {
                let folders = folders.borrow();
                let by_account: Vec<(&str, &[Folder])> = folders
                    .iter()
                    .map(|(email, folders)| (email.as_str(), folders.as_slice()))
                    .collect();
                suggestions_for_token(
                    &token,
                    &SuggestionContext {
                        contacts: &book.borrow().contacts,
                        sent: &sent.borrow(),
                        folders: &by_account,
                        today: &today,
                    },
                )
            };
            while let Some(row) = listbox.row_at_index(0) {
                listbox.remove(&row);
            }
            if items.is_empty() {
                popover.popdown();
                state.borrow_mut().suggestions.clear();
                return;
            }
            let highlight = highlight_needle(&token);
            for item in &items {
                listbox.append(&suggestion_row(item, &highlight));
            }
            listbox.unselect_all();
            state.borrow_mut().suggestions = items;
            state.borrow_mut().span = span;
            popover.popup();
        })
    };

    let apply_index = {
        let entry = entry.clone();
        let popover = popover.clone();
        let state = state.clone();
        let inserting = inserting.clone();
        let refresh = refresh.clone();
        Rc::new(move |index: usize| {
            let (insert, span) = {
                let state = state.borrow();
                let Some(item) = state.suggestions.get(index) else {
                    return false;
                };
                (item.insert.clone(), state.span)
            };
            let text = entry.text().to_string();
            let (rewritten, cursor) = apply_insert(&text, span, &insert);
            inserting.set(true);
            entry.set_text(&rewritten);
            entry.set_position(cursor as i32);
            inserting.set(false);
            popover.popdown();
            refresh();
            true
        })
    };

    let text_widget = search_text_widget(entry);

    entry.connect_changed({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    entry.connect_search_changed({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    text_widget.connect_notify_local(Some("cursor-position"), {
        let refresh = refresh.clone();
        move |_, _| refresh()
    });

    let key_controller = gtk::EventControllerKey::new();
    key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    key_controller.connect_key_pressed({
        let popover = popover.clone();
        let listbox = listbox.clone();
        let apply_index = apply_index.clone();
        move |_, key, _, modifiers| {
            if !popover.is_visible() {
                return glib::Propagation::Proceed;
            }
            if key == gtk::gdk::Key::Escape {
                popover.popdown();
                return glib::Propagation::Stop;
            }
            if matches!(
                key,
                gtk::gdk::Key::Up
                    | gtk::gdk::Key::Down
                    | gtk::gdk::Key::KP_Up
                    | gtk::gdk::Key::KP_Down
            ) {
                navigate_list(&listbox, key);
                return glib::Propagation::Stop;
            }
            let shift = modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK);
            if key == gtk::gdk::Key::Tab && !shift {
                let index = listbox
                    .selected_row()
                    .map(|row| row.index() as usize)
                    .unwrap_or(0);
                if apply_index(index) {
                    return glib::Propagation::Stop;
                }
            }
            if matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter)
                && let Some(row) = listbox.selected_row()
                && apply_index(row.index() as usize)
            {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    });
    text_widget.add_controller(key_controller);

    let focus = gtk::EventControllerFocus::new();
    focus.connect_leave({
        let popover = popover.clone();
        let listbox = listbox.clone();
        let entry = entry.clone();
        let ignore_focus_leave = ignore_focus_leave.clone();
        move |_| {
            if ignore_focus_leave.get() {
                return;
            }
            let popover = popover.clone();
            let listbox = listbox.clone();
            let entry = entry.clone();
            glib::idle_add_local(move || {
                if search_field_is_active(&entry) || listbox.has_focus() {
                    return glib::ControlFlow::Break;
                }
                if popover.is_visible() {
                    popover.popdown();
                }
                glib::ControlFlow::Break
            });
        }
    });
    text_widget.add_controller(focus);

    listbox.connect_row_activated({
        let apply_index = apply_index.clone();
        let ignore_focus_leave = ignore_focus_leave.clone();
        move |_, row| {
            ignore_focus_leave.set(true);
            let index = row.index();
            if index >= 0 {
                apply_index(index as usize);
            }
            ignore_focus_leave.set(false);
        }
    });
}

fn suggestion_icon_name(icon: &SuggestionIcon) -> &'static str {
    match icon {
        SuggestionIcon::Operator => "edit-find-symbolic",
        SuggestionIcon::Person => "avatar-default-symbolic",
        SuggestionIcon::Folder(special) => folder_icon_name(special),
        SuggestionIcon::Size => "drive-harddisk-symbolic",
        SuggestionIcon::Date => "x-office-calendar-symbolic",
    }
}

fn suggestion_row(item: &Suggestion, needle: &str) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.set_can_focus(false);
    let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    box_.add_css_class("alcedo-autocomplete-row");
    box_.set_valign(gtk::Align::Center);

    let icon = gtk::Image::from_icon_name(suggestion_icon_name(&item.icon));
    icon.add_css_class("alcedo-autocomplete-icon");
    icon.set_valign(gtk::Align::Center);
    box_.append(&icon);

    let text_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    text_box.set_hexpand(true);
    let label = gtk::Label::builder()
        .use_markup(true)
        .label(highlight_query(&item.label, needle))
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["alcedo-autocomplete-label"])
        .build();
    text_box.append(&label);
    if let Some(subtitle) = &item.subtitle {
        let sub = gtk::Label::builder()
            .label(subtitle)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["dim-label", "caption"])
            .build();
        text_box.append(&sub);
    }
    box_.append(&text_box);
    row.set_child(Some(&box_));
    row
}

/// Pango markup for `text` with the matches of `query` in bold.
pub(crate) fn highlight_query(text: &str, query: &str) -> String {
    split_matches(text, query)
        .into_iter()
        .map(|(part, matched)| {
            if matched {
                format!("<b>{}</b>", pango_escape(part))
            } else {
                pango_escape(part)
            }
        })
        .collect()
}

pub(crate) fn pango_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\'' => out.push_str("&apos;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn navigate_list(listbox: &gtk::ListBox, key: gtk::gdk::Key) {
    let mut count = 0;
    while listbox.row_at_index(count).is_some() {
        count += 1;
    }
    if count == 0 {
        return;
    }
    let current = listbox.selected_row().map(|row| row.index()).unwrap_or(-1);
    let next = match key {
        gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down => {
            if current < 0 {
                Some(0)
            } else {
                Some((current + 1).min(count - 1))
            }
        }
        gtk::gdk::Key::Up | gtk::gdk::Key::KP_Up => {
            if current <= 0 {
                None
            } else {
                Some(current - 1)
            }
        }
        _ => None,
    };
    match next {
        Some(index) => {
            if let Some(row) = listbox.row_at_index(index) {
                listbox.select_row(Some(&row));
            }
        }
        None => listbox.unselect_all(),
    }
}
