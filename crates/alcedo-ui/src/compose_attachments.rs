//! Compose attachment chips, file dialogs, and inline image helpers.

use alcedo_i18n::{n_, tr, trf, trm, trs};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use alcedo_core::{
    ComposeAttachment, ComposeFormat, ComposeInline, MAX_COMPOSE_INLINES, attachment_kind,
    attachment_size_warning, filename_is_safe,
};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::gio;
use relm4::gtk::glib;
use relm4::gtk::prelude::{ButtonExt, EventControllerExt, TextBufferExt, WidgetExt};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub use alcedo_app::compose_attachments::{
    MAX_PARKED_INLINE_BYTES, MAX_PARKED_INLINES, attachment_name, format_part_size,
    referenced_inline_cids_html, referenced_inline_cids_in_text, referenced_inline_cids_markdown,
    referenced_only, remove_markdown_inline_tokens, split_at_inline_limit, split_dropped_paths,
    strip_cid_images, update_parked,
};

use crate::compose_html::ComposeHtmlEditor;
use crate::compose_toolbar::as_one_undo_step;

pub fn cid_from_widget_name(name: &str) -> Option<&str> {
    name.strip_prefix("alcedo-cid:")
}

fn read_compose_file(path: &Path) -> Result<ComposeAttachment, &'static str> {
    let filename = compose_basename(path)?;
    if !filename_is_safe(&filename) {
        return Err(trs!("Could not read file"));
    }

    let bytes = std::fs::read(path).map_err(|_| "Could not read file")?;

    Ok(ComposeAttachment {
        filename,
        mime: "application/octet-stream".to_string(),
        bytes,
    })
}

fn read_inline_image(path: &Path) -> Result<ComposeInline, &'static str> {
    let filename = compose_basename(path)?;
    if !filename_is_safe(&filename) {
        return Err(trs!("Could not read file"));
    }

    let bytes = std::fs::read(path).map_err(|_| "Could not read file")?;

    Ok(ComposeInline {
        content_id: format!("{}@alcedo.mail", Uuid::new_v4()),
        filename,
        mime: "application/octet-stream".to_string(),
        bytes,
    })
}

const READ_FAILED: &str = n_!("Could not read file");

/// Read files to attach without blocking the GTK thread. Results are in the
/// order of `paths`.
async fn load_compose_files(paths: Vec<PathBuf>) -> Vec<Result<ComposeAttachment, &'static str>> {
    let count = paths.len();
    crate::blocking_io::run(move || paths.iter().map(|path| read_compose_file(path)).collect())
        .await
        .unwrap_or_else(|| vec![Err(trm!(READ_FAILED)); count])
}

/// Read an image to insert inline without blocking the GTK thread.
pub async fn load_inline_image(path: PathBuf) -> Result<ComposeInline, &'static str> {
    crate::blocking_io::run(move || read_inline_image(&path))
        .await
        .unwrap_or(Err(trm!(READ_FAILED)))
}

/// Read images to insert inline without blocking the GTK thread. Results are
/// in the order of `paths`.
async fn load_inline_images(paths: Vec<PathBuf>) -> Vec<Result<ComposeInline, &'static str>> {
    let count = paths.len();
    crate::blocking_io::run(move || paths.iter().map(|path| read_inline_image(path)).collect())
        .await
        .unwrap_or_else(|| vec![Err(trm!(READ_FAILED)); count])
}

/// Whether a file counts as an image for inline insertion: the same test the
/// Insert image dialog's "Images" filter applies.
pub fn is_inline_image_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let (content_type, _) = gio::content_type_guess(Some(name), None);
    gio::content_type_is_mime_type(&content_type, "image/*")
        || crate::settings::attachment_lists().filename_is_typical_inline_image(name)
}

pub fn inline_image_client_warning(filename: &str) -> Option<String> {
    alcedo_app::compose_attachments::inline_image_client_warning(
        filename,
        &crate::settings::attachment_lists(),
    )
}

fn compose_basename(path: &Path) -> Result<String, &'static str> {
    attachment_name(path).ok_or_else(|| trs!("Could not read file"))
}

pub fn show_composer_toast(widget: &gtk::Widget, message: &str) {
    let mut ancestor = widget.parent();
    while let Some(parent) = ancestor {
        if let Ok(overlay) = parent.clone().downcast::<adw::ToastOverlay>() {
            overlay.add_toast(crate::toast::plain(message));
            return;
        }
        ancestor = parent.parent();
    }
}

pub fn build_attachments_box() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .css_classes(["alcedo-composer-attachments"])
        .visible(false)
        .halign(gtk::Align::Start)
        .build()
}

pub fn refresh_attachment_chips(
    box_: &gtk::Box,
    attachments: &[ComposeAttachment],
    on_remove: Rc<dyn Fn(usize)>,
) {
    while let Some(child) = box_.first_child() {
        box_.remove(&child);
    }

    if attachments.is_empty() {
        box_.set_visible(false);
        return;
    }

    box_.set_visible(true);
    for (index, attachment) in attachments.iter().enumerate() {
        let chip = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(0)
            .valign(gtk::Align::Center)
            .css_classes(["alcedo-attachment-chip"])
            .build();
        let icon = crate::icons::attachment_image(
            attachment_kind(&attachment.mime, &attachment.filename),
            12,
        );
        let size_text = format_part_size(attachment.bytes.len() as u64);
        // Middle ellipsis keeps the extension; the size sits in its own label so
        // a long name cannot push it out of view.
        let label = gtk::Label::builder()
            .label(&attachment.filename)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(28)
            .css_classes(["alcedo-attachment-chip-label"])
            .build();
        let size_label = gtk::Label::builder()
            .label(&size_text)
            .css_classes(["alcedo-attachment-chip-size"])
            .build();
        chip.set_tooltip_text(Some(&format!("{} ({size_text})", attachment.filename)));
        let close_btn = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(trf!("Remove {filename}", filename = attachment.filename))
            .css_classes(["flat", "circular", "alcedo-recipient-chip-remove"])
            .build();
        let on_remove = on_remove.clone();
        close_btn.connect_clicked(move |_| on_remove(index));
        chip.append(&icon);
        chip.append(&label);
        chip.append(&size_label);
        chip.append(&close_btn);
        box_.append(&chip);
    }
}

fn build_image_filter() -> gtk::FileFilter {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(trs!("Images")));
    filter.add_mime_type("image/*");
    for ext in crate::settings::attachment_lists().typical_inline_image_extensions {
        filter.add_pattern(&format!("*.{ext}"));
    }
    filter
}

fn build_all_files_filter() -> gtk::FileFilter {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(trs!("All files")));
    filter.add_pattern("*");
    filter
}

fn dialog_parent(widget: &gtk::Widget) -> Option<gtk::Window> {
    widget
        .root()
        .and_then(|root| root.downcast::<gtk::Window>().ok())
}

pub fn open_attach_dialog(
    parent: &gtk::Widget,
    multiple: bool,
    images_only: bool,
    on_paths: impl Fn(Vec<PathBuf>) + 'static,
) {
    let dialog = gtk::FileDialog::new();
    dialog.set_title(if images_only {
        trs!("Insert image")
    } else {
        trs!("Attach files")
    });
    if images_only {
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        let images = build_image_filter();
        filters.append(&images);
        filters.append(&build_all_files_filter());
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&images));
    }
    let parent_window = dialog_parent(parent);

    if multiple {
        dialog.open_multiple(
            parent_window.as_ref(),
            None::<&gio::Cancellable>,
            move |result| {
                if let Ok(model) = result {
                    let paths = list_model_paths(&model);
                    if !paths.is_empty() {
                        on_paths(paths);
                    }
                }
            },
        );
    } else {
        dialog.open(
            parent_window.as_ref(),
            None::<&gio::Cancellable>,
            move |result| {
                if let Ok(file) = result
                    && let Some(path) = file.path()
                {
                    on_paths(vec![path]);
                }
            },
        );
    }
}

fn list_model_paths(model: &gio::ListModel) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for index in 0..model.n_items() {
        if let Some(item) = model.item(index)
            && let Ok(file) = item.downcast::<gio::File>()
            && let Some(path) = file.path()
        {
            paths.push(path);
        }
    }
    paths
}

const FILE_DROP_CLASS: &str = "alcedo-composer-file-drop";

/// Files dropped on a composer, with the drop point in `origin`'s coordinates.
pub struct FileDrop {
    pub paths: Vec<PathBuf>,
    pub origin: gtk::Widget,
    pub x: f64,
    pub y: f64,
}

fn set_file_drop_highlight(target: &gtk::DropTarget, highlighted: bool) {
    let Some(widget) = target.widget() else {
        return;
    };
    if highlighted {
        widget.add_css_class(FILE_DROP_CLASS);
    } else {
        widget.remove_css_class(FILE_DROP_CLASS);
    }
}

/// Handle files dropped anywhere on `target_widget`.
///
/// Text fields and the HTML body accept the same drag in the bubble phase and
/// would insert the path as text. Capture runs first, so this handler always
/// gets the drop and decides from the drop point what to do with it.
pub fn install_file_drop(target_widget: &gtk::Widget, on_drop: impl Fn(FileDrop) + 'static) {
    let drop_target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    drop_target.set_propagation_phase(gtk::PropagationPhase::Capture);

    // The highlighted widget is read from the controller: capturing
    // `target_widget` would be a cycle that keeps a closed composer alive.
    drop_target.connect_enter(|target, _, _| {
        set_file_drop_highlight(target, true);
        gdk::DragAction::COPY
    });
    drop_target.connect_leave(|target| set_file_drop_highlight(target, false));
    drop_target.connect_drop(move |target, value, x, y| {
        set_file_drop_highlight(target, false);
        let Some(origin) = target.widget() else {
            return false;
        };
        let Ok(file_list) = value.get::<gdk::FileList>() else {
            return false;
        };
        let paths: Vec<PathBuf> = file_list
            .files()
            .into_iter()
            .filter_map(|file| file.path())
            .collect();
        if paths.is_empty() {
            return false;
        }
        on_drop(FileDrop {
            paths,
            origin,
            x,
            y,
        });
        true
    });
    target_widget.add_controller(drop_target);
}

/// Move the Markdown body's cursor to the drop point. False when the point is
/// outside the body.
pub fn place_markdown_cursor_at(body_view: &gtk::TextView, drop: &FileDrop) -> bool {
    let point = gtk::graphene::Point::new(drop.x as f32, drop.y as f32);
    let Some(local) = drop.origin.compute_point(body_view, &point) else {
        return false;
    };
    let (x, y) = (f64::from(local.x()), f64::from(local.y()));
    if !body_view.is_drawable() || !body_view.contains(x, y) {
        return false;
    }
    let (bx, by) =
        body_view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
    if let Some(iter) = body_view.iter_at_location(bx, by) {
        body_view.buffer().place_cursor(&iter);
    }
    true
}

fn inline_to_attachment(inline: ComposeInline) -> ComposeAttachment {
    ComposeAttachment {
        filename: inline.filename,
        mime: inline.mime,
        bytes: inline.bytes,
    }
}

pub fn image_from_bytes(bytes: &[u8]) -> Option<gtk::Image> {
    let texture = gdk::Texture::from_bytes(&glib::Bytes::from(bytes)).ok()?;
    let image = gtk::Image::from_paintable(Some(&texture));
    image.set_pixel_size(160);
    image.add_css_class("alcedo-composer-inline-image");
    Some(image)
}

pub fn insert_inline_image_at_iter(
    body_view: &gtk::TextView,
    iter: &mut gtk::TextIter,
    inline: &ComposeInline,
) -> bool {
    let Some(image) = image_from_bytes(&inline.bytes) else {
        return false;
    };
    image.set_widget_name(&format!("alcedo-cid:{}", inline.content_id));
    let buffer = body_view.buffer();
    let anchor = buffer.create_child_anchor(iter);
    body_view.add_child_at_anchor(&image, &anchor);
    true
}

pub fn insert_html_inline_at_cursor(editor: &ComposeHtmlEditor, inline: &ComposeInline) -> bool {
    insert_html_inlines_at_cursor(editor, std::slice::from_ref(inline));
    true
}

/// One insertion for every image, so the editor's single HTML snapshot
/// afterwards references all of them.
fn insert_html_inlines_at_cursor(editor: &ComposeHtmlEditor, inlines: &[ComposeInline]) {
    let mut tags = String::new();
    for inline in inlines {
        editor.cache_inline(inline);
        let sha256 = format!("{:x}", Sha256::digest(&inline.bytes));
        tags.push_str(&format!(
            r#"<img src="alcedo-cid://{sha256}" alt="" data-cid="{}">"#,
            inline.content_id
        ));
    }
    if !tags.is_empty() {
        editor.insert_html(&tags);
    }
}

pub fn referenced_inline_cids(
    body_view: &gtk::TextView,
    format: ComposeFormat,
    html_editor: &ComposeHtmlEditor,
) -> HashSet<String> {
    match format {
        ComposeFormat::Html => referenced_inline_cids_html(&html_editor.html_for_cid_scan()),
        ComposeFormat::Markdown => {
            let text = body_view.buffer().text(
                &body_view.buffer().start_iter(),
                &body_view.buffer().end_iter(),
                false,
            );
            referenced_inline_cids_markdown(&text)
        }
        ComposeFormat::Plain => HashSet::new(),
    }
}

pub fn drain_html_inline_images(
    html_editor: &ComposeHtmlEditor,
    inlines: &mut HashMap<String, ComposeInline>,
) -> Vec<ComposeInline> {
    let cids = referenced_inline_cids_html(&html_editor.html_for_cid_scan());
    let mut drained = Vec::new();
    for cid in cids {
        if let Some(inline) = inlines.remove(&cid) {
            drained.push(inline);
        }
    }

    let html = html_editor.html_for_cid_scan();
    let stripped = strip_cid_images(&html);
    html_editor.set_html(&stripped);

    drained
}

#[derive(Clone)]
pub struct ComposePartsState {
    pub attachments: Rc<RefCell<Vec<ComposeAttachment>>>,
    pub inlines: Rc<RefCell<HashMap<String, ComposeInline>>>,
    /// Attach requests whose files are still being read on a worker thread.
    /// GTK-thread only; sending waits until this is zero.
    pending_reads: Rc<Cell<usize>>,
    /// Ids of inline images in `inlines` that the body no longer mentions,
    /// oldest first. GTK-thread only.
    parked: Rc<RefCell<VecDeque<String>>>,
}

impl Default for ComposePartsState {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposePartsState {
    pub fn new() -> Self {
        Self {
            attachments: Rc::new(RefCell::new(Vec::new())),
            inlines: Rc::new(RefCell::new(HashMap::new())),
            pending_reads: Rc::new(Cell::new(0)),
            parked: Rc::new(RefCell::new(VecDeque::new())),
        }
    }

    /// True while picked or dropped files are still being read, so a send
    /// now would leave them out.
    pub fn is_reading_files(&self) -> bool {
        self.pending_reads.get() > 0
    }

    pub fn clear(&self) {
        self.attachments.borrow_mut().clear();
        self.inlines.borrow_mut().clear();
        self.parked.borrow_mut().clear();
    }

    /// Keep images the body no longer mentions (an undo may bring them back),
    /// within the parked limits. `ComposeToolbar::apply_body` drops them for
    /// good when a new body is loaded. Returns the ids the body mentions.
    pub fn park_unreferenced_inlines(
        &self,
        body_view: &gtk::TextView,
        format: ComposeFormat,
        html_editor: &ComposeHtmlEditor,
    ) -> HashSet<String> {
        let referenced = referenced_inline_cids(body_view, format, html_editor);
        let evicted = update_parked(
            &mut self.inlines.borrow_mut(),
            &mut self.parked.borrow_mut(),
            &referenced,
        );
        if !evicted.is_empty() {
            tracing::debug!(count = evicted.len(), "evicted parked inline images");
        }
        referenced
    }

    /// Inline images the body mentions, as of the last park.
    pub fn live_inline_count(&self) -> usize {
        let parked = self.parked.borrow();
        self.inlines
            .borrow()
            .keys()
            .filter(|cid| !parked.contains(*cid))
            .count()
    }

    /// Attachment plus inline-image bytes currently in the draft. Parked
    /// images are not sent, so they do not count.
    fn total_part_bytes(&self) -> u64 {
        let attachments: u64 = self
            .attachments
            .borrow()
            .iter()
            .map(|item| item.bytes.len() as u64)
            .sum();
        let parked = self.parked.borrow();
        let inlines: u64 = self
            .inlines
            .borrow()
            .iter()
            .filter(|(cid, _)| !parked.contains(*cid))
            .map(|(_, item)| item.bytes.len() as u64)
            .sum();
        attachments + inlines
    }

    /// The server has the final say on size, so going over the expected
    /// limit only warns; the part is still added.
    fn warn_if_over_size_limit(&self, toast_host: &gtk::Widget) {
        if let Some(message) = attachment_size_warning(self.total_part_bytes(), None) {
            show_composer_toast(toast_host, &message);
        }
    }

    pub fn try_add_attachment(
        &self,
        attachment: ComposeAttachment,
        toast_host: &gtk::Widget,
    ) -> bool {
        self.attachments.borrow_mut().push(attachment);
        self.warn_if_over_size_limit(toast_host);
        true
    }

    pub fn try_add_inline(
        &self,
        inline: ComposeInline,
        toast_host: &gtk::Widget,
        body_view: &gtk::TextView,
        format: ComposeFormat,
        html_editor: &ComposeHtmlEditor,
    ) -> Option<ComposeInline> {
        let (mut accepted, overflow) =
            self.add_inlines(vec![inline], toast_host, body_view, format, html_editor);
        if !overflow.is_empty() {
            show_composer_toast(toast_host, &tr!("Too many inline images (max 10)"));
        }
        accepted.pop()
    }

    /// Register inline images up to the per-message limit and return
    /// `(accepted, overflow)`.
    ///
    /// Parks once before adding: the body's HTML snapshot catches up only
    /// after an insertion, so parking between images would shelve the ones
    /// added earlier in the same batch. Parked images do not use up the limit.
    fn add_inlines(
        &self,
        inlines: Vec<ComposeInline>,
        toast_host: &gtk::Widget,
        body_view: &gtk::TextView,
        format: ComposeFormat,
        html_editor: &ComposeHtmlEditor,
    ) -> (Vec<ComposeInline>, Vec<ComposeInline>) {
        self.park_unreferenced_inlines(body_view, format, html_editor);
        let existing = self.live_inline_count();
        let (accepted, overflow) = split_at_inline_limit(inlines, existing, MAX_COMPOSE_INLINES);
        {
            let mut map = self.inlines.borrow_mut();
            for inline in &accepted {
                map.insert(inline.content_id.clone(), inline.clone());
            }
        }
        if !accepted.is_empty() {
            self.warn_if_over_size_limit(toast_host);
        }
        (accepted, overflow)
    }

    /// Read image files and show them inline at the body's cursor. Images
    /// past the inline limit, and every image in plain text, are attached.
    pub fn insert_inline_images_from_paths(
        &self,
        paths: Vec<PathBuf>,
        format: ComposeFormat,
        toast_host: &gtk::Widget,
        attachments_box: &gtk::Box,
        body_view: &gtk::TextView,
        html_editor: &Rc<ComposeHtmlEditor>,
    ) {
        let parts = self.clone();
        let toast_host = toast_host.clone();
        let attachments_box = attachments_box.clone();
        let body_view = body_view.clone();
        let html_editor = html_editor.clone();
        self.pending_reads.set(self.pending_reads.get() + 1);
        glib::spawn_future_local(async move {
            let loaded = load_inline_images(paths).await;
            parts
                .pending_reads
                .set(parts.pending_reads.get().saturating_sub(1));
            let mut images = Vec::with_capacity(loaded.len());
            for result in loaded {
                match result {
                    Ok(inline) => images.push(inline),
                    Err(message) => show_composer_toast(&toast_host, message),
                }
            }
            if images.is_empty() {
                return;
            }
            let (accepted, mut overflow) = if format == ComposeFormat::Plain {
                (Vec::new(), images)
            } else {
                parts.add_inlines(images, &toast_host, &body_view, format, &html_editor)
            };
            match format {
                ComposeFormat::Html => insert_html_inlines_at_cursor(&html_editor, &accepted),
                ComposeFormat::Markdown => insert_markdown_inlines_at_cursor(&body_view, &accepted),
                ComposeFormat::Plain => {}
            }
            if let Some(warning) = accepted
                .iter()
                .find_map(|inline| inline_image_client_warning(&inline.filename))
            {
                show_composer_toast(&toast_host, &warning);
            }
            if overflow.is_empty() {
                return;
            }
            if format != ComposeFormat::Plain {
                show_composer_toast(
                    &toast_host,
                    &tr!("Too many inline images (max 10); the rest were attached"),
                );
            }
            parts.append_drained_attachments(std::mem::take(&mut overflow));
            parts.warn_if_over_size_limit(&toast_host);
            let on_remove =
                build_remove_handler(parts.attachments.clone(), attachments_box.clone());
            refresh_attachment_chips(&attachments_box, &parts.attachments.borrow(), on_remove);
        });
    }

    pub fn append_drained_attachments(&self, drained: Vec<ComposeInline>) {
        let mut attachments = self.attachments.borrow_mut();
        for inline in drained {
            attachments.push(inline_to_attachment(inline));
        }
    }

    pub fn add_attachments_from_paths(
        &self,
        paths: Vec<PathBuf>,
        toast_host: &gtk::Widget,
        attachments_box: &gtk::Box,
        body_view: &gtk::TextView,
        format: ComposeFormat,
        html_editor: &ComposeHtmlEditor,
    ) {
        self.park_unreferenced_inlines(body_view, format, html_editor);
        let parts = self.clone();
        let toast_host = toast_host.clone();
        let attachments_box = attachments_box.clone();
        // The files are read on a worker thread; a large attachment would
        // otherwise freeze the window until the read finished.
        self.pending_reads.set(self.pending_reads.get() + 1);
        glib::spawn_future_local(async move {
            let loaded_files = load_compose_files(paths).await;
            parts
                .pending_reads
                .set(parts.pending_reads.get().saturating_sub(1));
            for loaded in loaded_files {
                match loaded {
                    Ok(attachment) => {
                        parts.try_add_attachment(attachment, &toast_host);
                    }
                    Err(message) => show_composer_toast(&toast_host, message),
                }
            }
            let on_remove =
                build_remove_handler(parts.attachments.clone(), attachments_box.clone());
            refresh_attachment_chips(&attachments_box, &parts.attachments.borrow(), on_remove);
        });
    }
}

pub fn build_remove_handler(
    attachments: Rc<RefCell<Vec<ComposeAttachment>>>,
    attachments_box: gtk::Box,
) -> Rc<dyn Fn(usize)> {
    Rc::new(move |index| {
        {
            let mut list = attachments.borrow_mut();
            if index < list.len() {
                list.remove(index);
            }
        }
        let attachments = attachments.clone();
        let attachments_box = attachments_box.clone();
        glib::idle_add_local_once(move || {
            refresh_attachment_chips(
                &attachments_box,
                &attachments.borrow(),
                build_remove_handler(attachments.clone(), attachments_box.clone()),
            );
        });
    })
}

fn insert_markdown_inlines_at_cursor(body_view: &gtk::TextView, inlines: &[ComposeInline]) {
    let buffer = body_view.buffer();
    as_one_undo_step(&buffer, || {
        for (index, inline) in inlines.iter().enumerate() {
            if index > 0 {
                buffer.insert_at_cursor("\n");
            }
            insert_markdown_inline_at_cursor(body_view, inline);
        }
    });
}

pub fn insert_markdown_inline_at_cursor(body_view: &gtk::TextView, inline: &ComposeInline) {
    let buffer = body_view.buffer();
    let (mut start, mut end) = match buffer.selection_bounds() {
        Some(bounds) => bounds,
        None => {
            let insert = buffer.get_insert();
            let iter = buffer.iter_at_mark(&insert);
            (iter, iter)
        }
    };
    let token = format!("![{}](cid:{})", inline.filename, inline.content_id);
    as_one_undo_step(&buffer, || {
        if start.offset() != end.offset() {
            buffer.delete(&mut start, &mut end);
        }
        buffer.insert(&mut start, &token);
    });
}

#[cfg(test)]
mod tests {
    use super::ComposePartsState;
    use crate::compose_html::ComposeHtmlEditor;
    use alcedo_core::{ComposeFormat, ComposeInline};
    use relm4::gtk;
    use relm4::gtk::prelude::*;

    fn inline_of(cid: &str, size: usize) -> ComposeInline {
        ComposeInline {
            content_id: cid.to_string(),
            filename: format!("{cid}.png"),
            mime: "image/png".to_string(),
            bytes: vec![0; size],
        }
    }

    #[test]
    fn markdown_inline_images_undo_in_one_step() {
        crate::test_helpers::gtk_test_run(|| {
            let view = gtk::TextView::new();
            let buffer = view.buffer();
            buffer.set_text("before ");
            let images = [inline_of("one", 1), inline_of("two", 1)];
            super::insert_markdown_inlines_at_cursor(&view, &images);
            let text =
                |b: &gtk::TextBuffer| b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            assert!(text(&buffer).contains("cid:one"));
            assert!(text(&buffer).contains("cid:two"));
            buffer.undo();
            assert_eq!(text(&buffer), "before ");
        });
    }

    #[test]
    fn markdown_inline_replacing_a_selection_undoes_in_one_step() {
        crate::test_helpers::gtk_test_run(|| {
            let view = gtk::TextView::new();
            let buffer = view.buffer();
            buffer.set_text("pick me");
            buffer.select_range(&buffer.start_iter(), &buffer.end_iter());
            super::insert_markdown_inline_at_cursor(&view, &inline_of("one", 1));
            let text =
                |b: &gtk::TextBuffer| b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            assert_eq!(text(&buffer), "![one.png](cid:one)");
            buffer.undo();
            assert_eq!(text(&buffer), "pick me");
        });
    }

    #[test]
    fn inline_limit_counts_only_referenced() {
        crate::test_helpers::gtk_test_run(|| {
            let parts = ComposePartsState::new();
            let body_view = gtk::TextView::new();
            let html_editor = ComposeHtmlEditor::new(&body_view);
            let toast_host = gtk::Box::new(gtk::Orientation::Vertical, 0);
            // Ten images the body no longer mentions (deleted, kept for undo).
            for index in 0..10 {
                let cid = format!("old{index}");
                parts
                    .inlines
                    .borrow_mut()
                    .insert(cid.clone(), inline_of(&cid, 1));
            }
            let (accepted, overflow) = parts.add_inlines(
                vec![inline_of("fresh", 1)],
                toast_host.upcast_ref(),
                &body_view,
                ComposeFormat::Markdown,
                &html_editor,
            );
            assert_eq!(accepted.len(), 1);
            assert!(overflow.is_empty());
            assert_eq!(parts.live_inline_count(), 1);
        });
    }
}
