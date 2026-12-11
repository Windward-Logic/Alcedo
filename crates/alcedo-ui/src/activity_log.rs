//! Session activity log: ring buffer, formatters, and Activity dialog.

use alcedo_i18n::{tr, trs};
use std::cell::RefCell;
use std::rc::Rc;

use crate::settings::{activity_log_filter, set_activity_log_filter};
pub use alcedo_core::redact_url_userinfo;
use chrono::{DateTime, Local, Utc};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::gtk::gio;

pub use alcedo_app::activity_log::{
    ActivityEntry, ActivityOutcome, KIND_ACCOUNT, KIND_ALL, KIND_CONTACTS, KIND_FAILURE, KIND_MAIL,
    KIND_SYNC, account_debug, category_label, format_row_title, format_send_detail, matches_filter,
    outcome_label, server_host, should_log_status,
};

/// The window's log: the shared list of entries, a limit read from GSettings
/// at each push, and a redraw hook for the open dialog.
pub struct ActivityLog {
    entries: RefCell<alcedo_app::activity_log::ActivityLog>,
    on_change: RefCell<Option<Rc<dyn Fn()>>>,
}

impl ActivityLog {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            entries: RefCell::new(alcedo_app::activity_log::ActivityLog::default()),
            on_change: RefCell::new(None),
        })
    }

    pub fn push(&self, entry: ActivityEntry) {
        self.entries
            .borrow_mut()
            .push(entry, crate::settings::activity_log_limit() as usize);
        self.notify_changed();
    }

    pub fn clear(&self) {
        self.entries.borrow_mut().clear();
        self.notify_changed();
    }

    pub fn snapshot(&self) -> Vec<ActivityEntry> {
        self.entries.borrow().snapshot()
    }

    pub fn last_sync_title(&self) -> Option<String> {
        self.entries.borrow().last_sync_title()
    }

    pub fn trim_to_limit(&self) {
        self.entries
            .borrow_mut()
            .trim_to(crate::settings::activity_log_limit() as usize);
        self.notify_changed();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.borrow().is_empty()
    }

    fn notify_changed(&self) {
        if let Some(cb) = self.on_change.borrow().as_ref() {
            cb();
        }
    }

    fn set_on_change(&self, callback: Option<Rc<dyn Fn()>>) {
        *self.on_change.borrow_mut() = callback;
    }
}

/// A new entry stamped with the current time.
pub fn entry(
    kind_category: u32,
    outcome: ActivityOutcome,
    title: impl Into<String>,
    detail: impl Into<String>,
) -> ActivityEntry {
    ActivityEntry::new(Utc::now(), kind_category, outcome, title, detail)
}

pub fn format_account_debug(
    _email: &str,
    imap_host: &str,
    imap_port: u16,
    smtp_host: &str,
    smtp_port: u16,
    auth_label: &str,
    raw: &str,
) -> String {
    alcedo_app::activity_log::format_account_debug(
        imap_host, imap_port, smtp_host, smtp_port, auth_label, raw,
    )
}

pub fn format_activity_time(at: DateTime<Utc>, now_local_tz: DateTime<Local>) -> String {
    alcedo_app::activity_log::format_activity_time(at, &now_local_tz.timezone())
}

pub fn format_activity_export(entries: &[ActivityEntry], exported_at: DateTime<Local>) -> String {
    alcedo_app::activity_log::format_activity_export(entries, exported_at)
}

pub fn suggested_activity_filename(exported_at: DateTime<Local>) -> String {
    alcedo_app::activity_log::suggested_activity_filename(exported_at)
}

fn category_icon(kind: u32) -> &'static str {
    if kind & KIND_MAIL != 0 {
        "mail-sent-symbolic"
    } else if kind & KIND_SYNC != 0 {
        "view-refresh-symbolic"
    } else if kind & KIND_ACCOUNT != 0 {
        "avatar-default-symbolic"
    } else if kind & KIND_CONTACTS != 0 {
        "contact-new-symbolic"
    } else {
        "dialog-information-symbolic"
    }
}

struct ActivityDialogUi {
    stack: gtk::Stack,
    listbox: gtk::ListBox,
    _empty_page: adw::StatusPage,
    _filtered_empty_page: adw::StatusPage,
    clear_btn: gtk::Button,
    copy_btn: gtk::Button,
    save_btn: gtk::Button,
    toasts: adw::ToastOverlay,
    filter_buttons: Vec<(gtk::CheckButton, u32)>,
}

fn dialog_parent(parent: &gtk::Widget) -> Option<gtk::Window> {
    parent
        .root()
        .and_then(|root| root.downcast::<gtk::Window>().ok())
}

thread_local! {
    static OPEN_DIALOG: RefCell<Option<adw::Dialog>> = const { RefCell::new(None) };
}

/// Present the Activity dialog (singleton).
pub fn present_activity_dialog(parent: &impl IsA<gtk::Widget>, log: &Rc<ActivityLog>) {
    if let Some(existing) = OPEN_DIALOG.with(|cell| cell.borrow().clone()) {
        existing.present(Some(parent.as_ref()));
        return;
    }

    let close_btn = gtk::Button::builder()
        .label(tr!("Close"))
        .css_classes(["suggested-action"])
        .build();
    let clear_btn = gtk::Button::builder()
        .label(tr!("Clear"))
        .tooltip_text(tr!("Clear activity log"))
        .build();
    let copy_btn = gtk::Button::builder()
        .label(tr!("Copy"))
        .tooltip_text(tr!("Copy activity log"))
        .build();
    let save_btn = gtk::Button::builder()
        .label(tr!("Save…"))
        .tooltip_text(tr!("Save activity log to a file"))
        .build();

    let header = adw::HeaderBar::new();
    header.set_show_start_title_buttons(false);
    header.set_show_end_title_buttons(false);
    let title_label = gtk::Label::builder()
        .label(tr!("Activity"))
        .css_classes(["title"])
        .build();
    header.set_title_widget(Some(&title_label));
    header.pack_start(&close_btn);
    header.pack_end(&clear_btn);
    header.pack_end(&save_btn);
    header.pack_end(&copy_btn);

    let filter_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    filter_box.update_property(&[gtk::accessible::Property::Label(&tr!("Activity filters"))]);

    let filter_specs: [(&str, u32); 5] = [
        (trs!("Mail"), KIND_MAIL),
        (trs!("Sync"), KIND_SYNC),
        (trs!("Accounts"), KIND_ACCOUNT),
        (trs!("Contacts"), KIND_CONTACTS),
        (trs!("Failures"), KIND_FAILURE),
    ];
    let mut filter_buttons = Vec::new();
    for (label, bit) in filter_specs {
        let button = gtk::CheckButton::builder().label(label).build();
        filter_box.append(&button);
        filter_buttons.push((button, bit));
    }

    let listbox = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .activate_on_single_click(false)
        .build();
    listbox.update_property(&[gtk::accessible::Property::Label(&tr!("Activity entries"))]);

    let list_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .hexpand(true)
        .child(&listbox)
        .build();

    let empty_page = adw::StatusPage::builder()
        .title(tr!("No activity yet"))
        .description(tr!("Actions you take in Alcedo show up here."))
        .build();
    let filtered_empty_page = adw::StatusPage::builder()
        .title(tr!("No matching activity"))
        .description(tr!("Turn on a filter to see those entries."))
        .build();

    let stack = gtk::Stack::new();
    stack.add_named(&list_scroll, Some("list"));
    stack.add_named(&empty_page, Some("empty"));
    stack.add_named(&filtered_empty_page, Some("filtered-empty"));

    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.append(&filter_box);
    body.append(&stack);

    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&body));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&toast_overlay));

    let dialog = adw::Dialog::builder()
        .title(tr!("Activity"))
        .content_width(720)
        .content_height(520)
        .default_widget(&close_btn)
        .child(&toolbar)
        .build();

    let ui = Rc::new(ActivityDialogUi {
        stack,
        listbox,
        _empty_page: empty_page,
        _filtered_empty_page: filtered_empty_page,
        clear_btn: clear_btn.clone(),
        copy_btn: copy_btn.clone(),
        save_btn: save_btn.clone(),
        toasts: toast_overlay.clone(),
        filter_buttons,
    });

    let log_for_ui = log.clone();
    let ui_for_rebuild = ui.clone();
    let rebuild = Rc::new(move || rebuild_activity_list(&ui_for_rebuild, &log_for_ui));
    rebuild();

    let rebuild_for_change = rebuild.clone();
    log.set_on_change(Some(Rc::new(move || rebuild_for_change())));

    let log_for_copy = log.clone();
    let toasts_for_copy = ui.toasts.clone();
    copy_btn.connect_clicked(move |_| {
        let text = format_activity_export(&log_for_copy.snapshot(), Local::now());
        crate::notifications::copy_text_to_clipboard(&text);
        toasts_for_copy.add_toast(crate::toast::plain(&tr!("Activity log copied")));
    });

    let log_for_save = log.clone();
    let toasts_for_save = ui.toasts.clone();
    let dialog_for_save = dialog.clone();
    save_btn.connect_clicked(move |_| {
        let exported_at = Local::now();
        let text = format_activity_export(&log_for_save.snapshot(), exported_at);
        let filename = suggested_activity_filename(exported_at);

        let file_dialog = gtk::FileDialog::new();
        file_dialog.set_title(&tr!("Save activity log"));
        file_dialog.set_initial_name(Some(&filename));
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(trs!("Text file")));
        filter.add_mime_type("text/plain");
        filter.add_pattern("*.txt");
        file_dialog.set_default_filter(Some(&filter));

        let parent_window = dialog_parent(dialog_for_save.as_ref());
        let toasts = toasts_for_save.clone();
        file_dialog.save(
            parent_window.as_ref(),
            None::<&gio::Cancellable>,
            move |result| match result {
                Ok(file) => {
                    let Some(path) = file.path() else {
                        toasts.add_toast(crate::toast::plain(&tr!("Could not save activity log")));
                        return;
                    };
                    gtk::glib::spawn_future_local(async move {
                        let written =
                            crate::blocking_io::run(move || std::fs::write(&path, text.as_bytes()));
                        let message = match written.await {
                            Some(Ok(())) => trs!("Activity log saved"),
                            _ => trs!("Could not save activity log"),
                        };
                        toasts.add_toast(crate::toast::plain(message));
                    });
                }
                Err(err) if err.matches(gio::IOErrorEnum::Cancelled) => {}
                Err(_) => {
                    toasts.add_toast(crate::toast::plain(&tr!("Could not save activity log")));
                }
            },
        );
    });

    let log_for_clear = log.clone();
    let rebuild_for_clear = rebuild.clone();
    let dialog_for_clear = dialog.clone();
    clear_btn.connect_clicked(move |_| {
        let confirm = adw::AlertDialog::builder()
            .heading(tr!("Clear activity log?"))
            .body(tr!(
                "This removes all entries for this session. This cannot be undone."
            ))
            .build();
        confirm.add_response("cancel", &tr!("Cancel"));
        confirm.add_response("clear", &tr!("Clear"));
        confirm.set_response_appearance("clear", adw::ResponseAppearance::Destructive);
        confirm.set_default_response(Some("cancel"));
        confirm.set_close_response("cancel");
        let log_for_clear = log_for_clear.clone();
        let rebuild_for_clear = rebuild_for_clear.clone();
        confirm.choose(
            Some(&dialog_for_clear),
            None::<&gtk::gio::Cancellable>,
            move |response| {
                if response.as_str() == "clear" {
                    log_for_clear.clear();
                    rebuild_for_clear();
                }
            },
        );
    });

    sync_filter_buttons(&ui.filter_buttons);
    for (button, bit) in &ui.filter_buttons {
        let bit = *bit;
        let rebuild_for_toggle = rebuild.clone();
        button.connect_toggled(move |btn| {
            let mask = activity_log_filter() as u32;
            let new_mask = if btn.is_active() {
                mask | bit
            } else {
                mask & !bit
            };
            set_activity_log_filter(new_mask as i32);
            rebuild_for_toggle();
        });
    }

    close_btn.connect_clicked({
        let dialog = dialog.clone();
        move |_| {
            dialog.close();
        }
    });

    let log_for_close = log.clone();
    dialog.connect_closed(move |_| {
        log_for_close.set_on_change(None);
        OPEN_DIALOG.with(|cell| *cell.borrow_mut() = None);
    });

    OPEN_DIALOG.with(|cell| *cell.borrow_mut() = Some(dialog.clone()));
    dialog.present(Some(parent.as_ref()));
}

fn sync_filter_buttons(buttons: &[(gtk::CheckButton, u32)]) {
    let mask = activity_log_filter() as u32;
    for (button, bit) in buttons {
        let active = mask & *bit != 0;
        if button.is_active() != active {
            button.set_active(active);
        }
    }
}

fn rebuild_activity_list(ui: &ActivityDialogUi, log: &Rc<ActivityLog>) {
    ui.clear_btn.set_sensitive(!log.is_empty());
    ui.copy_btn.set_sensitive(!log.is_empty());
    ui.save_btn.set_sensitive(!log.is_empty());

    let mask = activity_log_filter() as u32;
    let entries: Vec<_> = log
        .snapshot()
        .into_iter()
        .filter(|entry| matches_filter(entry.kind, mask))
        .collect();

    while let Some(child) = ui.listbox.first_child() {
        ui.listbox.remove(&child);
    }

    if log.is_empty() {
        ui.stack.set_visible_child_name("empty");
        return;
    }

    if entries.is_empty() {
        ui.stack.set_visible_child_name("filtered-empty");
        return;
    }

    ui.stack.set_visible_child_name("list");
    let now_local = Local::now();
    for entry in entries {
        ui.listbox.append(&activity_row(&entry, now_local));
    }
}

fn activity_row(entry: &ActivityEntry, now_local: DateTime<Local>) -> gtk::Widget {
    let title = format_row_title(&entry.account, &entry.title);
    if entry.debug.is_empty() {
        let row = adw::ActionRow::builder()
            .title(&title)
            .use_markup(false)
            .activatable(false)
            .build();
        apply_activity_row_chrome(&row, entry, now_local);
        return row.upcast();
    }

    let row = adw::ExpanderRow::builder()
        .title(&title)
        .use_markup(false)
        .build();
    let debug_label = gtk::Label::builder()
        .label(&entry.debug)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .margin_start(12)
        .margin_end(12)
        .margin_bottom(12)
        .css_classes(["caption", "dim-label"])
        .build();
    row.add_row(&debug_label);
    apply_expander_row_chrome(&row, entry, now_local);
    row.upcast()
}

fn apply_activity_row_chrome(
    row: &adw::ActionRow,
    entry: &ActivityEntry,
    now_local: DateTime<Local>,
) {
    if !entry.detail.is_empty() {
        row.set_subtitle(&entry.detail);
        row.set_tooltip_text(Some(&entry.detail));
    }
    let (prefix, ok, time) = activity_row_chrome(entry, now_local);
    row.add_prefix(&prefix);
    if let Some(ok) = ok {
        row.add_suffix(&ok);
    }
    row.add_suffix(&time);
    if entry.outcome == ActivityOutcome::Failure {
        row.add_css_class("error");
    }
}

fn apply_expander_row_chrome(
    row: &adw::ExpanderRow,
    entry: &ActivityEntry,
    now_local: DateTime<Local>,
) {
    if !entry.detail.is_empty() {
        row.set_subtitle(&entry.detail);
        row.set_tooltip_text(Some(&entry.detail));
    }
    let (prefix, ok, time) = activity_row_chrome(entry, now_local);
    row.add_prefix(&prefix);
    if let Some(ok) = ok {
        row.add_suffix(&ok);
    }
    row.add_suffix(&time);
    if entry.outcome == ActivityOutcome::Failure {
        row.add_css_class("error");
    }
}

fn activity_row_chrome(
    entry: &ActivityEntry,
    now_local: DateTime<Local>,
) -> (gtk::Image, Option<gtk::Image>, gtk::Label) {
    let icon_name = if entry.outcome == ActivityOutcome::Failure {
        "dialog-error-symbolic"
    } else {
        category_icon(entry.kind)
    };
    let prefix = gtk::Image::from_icon_name(icon_name);
    prefix.set_pixel_size(16);
    let ok = if entry.outcome == ActivityOutcome::Success {
        let ok = gtk::Image::from_icon_name("emblem-ok-symbolic");
        ok.set_pixel_size(12);
        Some(ok)
    } else {
        None
    };
    let time = gtk::Label::builder()
        .label(format_activity_time(entry.at, now_local))
        .css_classes(["caption", "dim-label"])
        .build();
    (prefix, ok, time)
}
