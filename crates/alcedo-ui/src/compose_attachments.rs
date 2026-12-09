//! Compose attachment chips, file dialogs, and inline image helpers.

use alcedo_i18n::{n_, tr, trf, trm, trs};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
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

use crate::compose_html::ComposeHtmlEditor;
use crate::compose_toolbar::as_one_undo_step;

pub fn format_part_size(size: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    if size >= MB {
        trf!(
            "{size} MB",
            size = format!("{:.1}", size as f64 / MB as f64)
        )
    } else if size >= KB {
        trf!(
            "{size} KB",
            size = format!("{:.0}", size as f64 / KB as f64)
        )
    } else {
        // TRANSLATORS: a file size in bytes.
        trf!("{size} B", size = size)
    }
}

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

/// Images the body no longer mentions stay in the draft, so an undo can bring
/// them back. At most this many are kept...
const MAX_PARKED_INLINES: usize = 10;
/// ...and at most this many bytes of them.
const MAX_PARKED_INLINE_BYTES: usize = 25 * 1024 * 1024;

/// Split `items` into those that fit under the inline-image limit, given
/// `existing` inlines already in the draft, and the overflow.
fn split_at_inline_limit<T>(mut items: Vec<T>, existing: usize, limit: usize) -> (Vec<T>, Vec<T>) {
    let room = limit.saturating_sub(existing).min(items.len());
    let overflow = items.split_off(room);
    (items, overflow)
}

/// Split dropped files into images to show inline and files to attach.
/// Nothing goes inline unless the drop landed on a body that can show images.
pub fn split_dropped_paths(
    paths: Vec<PathBuf>,
    inline_allowed: bool,
    is_inline_image: impl Fn(&Path) -> bool,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    if !inline_allowed {
        return (Vec::new(), paths);
    }
    paths.into_iter().partition(|path| is_inline_image(path))
}

pub fn inline_image_client_warning(filename: &str) -> Option<String> {
    let lists = crate::settings::attachment_lists();
    if lists.filename_is_typical_inline_image(filename) {
        return None;
    }
    let kind = alcedo_core::extension_of(filename)
        .map(|ext| ext.to_ascii_uppercase())
        .unwrap_or_else(|| "This".to_string());
    Some(format!(
        "{kind} images may not display in some email clients."
    ))
}

fn compose_basename(path: &Path) -> Result<String, &'static str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .filter(|name| {
            !name.contains("..")
                && path
                    .components()
                    .all(|component| !matches!(component, Component::ParentDir))
        })
        .ok_or_else(|| trs!("Could not read file"))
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

pub fn referenced_inline_cids_html(html: &str) -> HashSet<String> {
    let mut cids = HashSet::new();
    let lower = html.to_ascii_lowercase();
    let mut cursor = 0;

    while let Some(rel) = lower[cursor..].find("<img") {
        let start = cursor + rel;
        let end = lower[start..]
            .find('>')
            .map(|index| start + index + 1)
            .unwrap_or(html.len());
        let tag = &html[start..end];

        if let Some(data_cid) = parse_data_cid(tag) {
            cids.insert(data_cid);
        } else if let Some(src) = parse_img_src(tag) {
            let trimmed = src.trim();
            if let Some(cid) = trimmed.strip_prefix("cid:") {
                let cid = cid.trim_start_matches('<').trim_end_matches('>');
                if !cid.is_empty() {
                    cids.insert(cid.to_string());
                }
            }
        }

        cursor = end;
    }

    cids
}

fn parse_data_cid(tag: &str) -> Option<String> {
    parse_attr(tag, "data-cid")
}

fn parse_img_src(tag: &str) -> Option<String> {
    parse_attr(tag, "src")
}

fn parse_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let name_lower = name.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find(&name_lower) {
        let idx = search_from + rel;
        let before_ok = idx == 0 || {
            let prev = lower.as_bytes()[idx - 1];
            prev.is_ascii_whitespace() || prev == b'<'
        };
        if !before_ok {
            search_from = idx + 1;
            continue;
        }
        let rest = tag[idx + name.len()..].trim_start();
        let rest = rest.strip_prefix('=')?.trim_start();
        let quote = rest.chars().next()?;
        if quote == '"' || quote == '\'' {
            let rest = &rest[quote.len_utf8()..];
            let end = rest.find(quote)?;
            return Some(rest[..end].to_string());
        }
        search_from = idx + 1;
    }
    None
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

/// The inline images a body of `format` mentions. Used on a body about to be
/// loaded, before the editor holds it.
pub fn referenced_inline_cids_in_text(format: ComposeFormat, text: &str) -> HashSet<String> {
    match format {
        ComposeFormat::Html => referenced_inline_cids_html(text),
        ComposeFormat::Markdown => referenced_inline_cids_markdown(text),
        ComposeFormat::Plain => HashSet::new(),
    }
}

/// Drop each whole `![alt](cid:ID)` token whose id is in `cids`.
pub fn remove_markdown_inline_tokens(text: &str, cids: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("![") {
        out.push_str(&rest[..start]);
        let candidate = &rest[start..];
        match markdown_cid_token(candidate) {
            Some((len, cid)) if cids.iter().any(|id| id == cid) => rest = &candidate[len..],
            Some((len, _)) => {
                out.push_str(&candidate[..len]);
                rest = &candidate[len..];
            }
            None => {
                out.push_str("![");
                rest = &candidate[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// If `text` starts with `![alt](cid:ID)`, its byte length and the id.
/// A token never spans lines, so a stray `![` cannot swallow the text up to
/// a later image. The id ends at the first space, as in
/// `referenced_inline_cids_markdown`, so a title after it is allowed.
fn markdown_cid_token(text: &str) -> Option<(usize, &str)> {
    let after_alt = text.strip_prefix("![")?;
    let alt_end = after_alt.find(']')?;
    if after_alt[..alt_end].contains(['\n', '[']) {
        return None;
    }
    let target = after_alt[alt_end + 1..].strip_prefix("(cid:")?;
    let id_end = target.find(')')?;
    let inside = &target[..id_end];
    if inside.contains('\n') {
        return None;
    }
    let id = inside
        .split(|ch: char| ch.is_ascii_whitespace())
        .next()
        .unwrap_or_default();
    let len = text.len() - target.len() + id_end + 1;
    Some((len, id))
}

/// Inline images the body mentions. Only these are counted, saved and sent.
pub fn referenced_only(
    inlines: &HashMap<String, ComposeInline>,
    referenced: &HashSet<String>,
) -> Vec<ComposeInline> {
    inlines
        .iter()
        .filter(|(cid, _)| referenced.contains(*cid))
        .map(|(_, inline)| inline.clone())
        .collect()
}

/// Keep `parked` equal to the inline images the body no longer mentions,
/// oldest first, and evict the oldest while it holds too many or too many
/// bytes. Returns the evicted ids, already removed from `inlines`.
pub fn update_parked(
    inlines: &mut HashMap<String, ComposeInline>,
    parked: &mut VecDeque<String>,
    referenced: &HashSet<String>,
) -> Vec<String> {
    parked.retain(|cid| !referenced.contains(cid) && inlines.contains_key(cid));
    let already_parked: HashSet<String> = parked.iter().cloned().collect();
    let mut newly_unreferenced: Vec<&String> = inlines
        .keys()
        .filter(|cid| !referenced.contains(*cid) && !already_parked.contains(*cid))
        .collect();
    newly_unreferenced.sort();
    parked.extend(newly_unreferenced.into_iter().cloned());

    let mut parked_bytes: usize = parked.iter().map(|cid| inlines[cid].bytes.len()).sum();
    let mut evicted = Vec::new();
    while parked.len() > MAX_PARKED_INLINES || parked_bytes > MAX_PARKED_INLINE_BYTES {
        let Some(cid) = parked.pop_front() else {
            break;
        };
        if let Some(inline) = inlines.remove(&cid) {
            parked_bytes -= inline.bytes.len();
        }
        evicted.push(cid);
    }
    evicted
}

pub fn referenced_inline_cids_markdown(text: &str) -> HashSet<String> {
    let mut cids = HashSet::new();
    let mut search = text;
    while let Some(idx) = search.find("cid:") {
        let rest = &search[idx + 4..];
        let end = rest
            .find(|ch: char| ch == ')' || ch.is_ascii_whitespace())
            .unwrap_or(rest.len());
        let cid = rest[..end].trim();
        if !cid.is_empty() {
            cids.insert(cid.to_string());
        }
        search = &search[idx + 4 + end..];
    }
    cids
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

fn strip_cid_images(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;

    while let Some(rel) = lower[cursor..].find("<img") {
        let start = cursor + rel;
        out.push_str(&html[cursor..start]);
        let end = lower[start..]
            .find('>')
            .map(|index| start + index + 1)
            .unwrap_or(html.len());
        let tag = &html[start..end];
        let is_cid = parse_data_cid(tag).is_some()
            || parse_img_src(tag).is_some_and(|src| {
                let lower_src = src.to_ascii_lowercase();
                lower_src.starts_with("cid:") || lower_src.starts_with("alcedo-cid://")
            });
        if !is_cid {
            out.push_str(tag);
        }
        cursor = end;
    }

    out.push_str(&html[cursor..]);
    out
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
    use super::{
        ComposePartsState, MAX_PARKED_INLINE_BYTES, MAX_PARKED_INLINES, referenced_only,
        remove_markdown_inline_tokens, split_at_inline_limit, split_dropped_paths, update_parked,
    };
    use crate::compose_html::ComposeHtmlEditor;
    use alcedo_core::{ComposeFormat, ComposeInline};
    use relm4::gtk;
    use relm4::gtk::prelude::*;
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::path::{Path, PathBuf};

    fn inline_of(cid: &str, size: usize) -> ComposeInline {
        ComposeInline {
            content_id: cid.to_string(),
            filename: format!("{cid}.png"),
            mime: "image/png".to_string(),
            bytes: vec![0; size],
        }
    }

    fn map_of(ids: &[&str], size: usize) -> HashMap<String, ComposeInline> {
        ids.iter()
            .map(|id| (id.to_string(), inline_of(id, size)))
            .collect()
    }

    fn set_of(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn draft_sends_only_referenced_inlines() {
        let map = map_of(&["a", "b", "c"], 1);
        let mut sent: Vec<String> = referenced_only(&map, &set_of(&["a", "c", "unknown"]))
            .into_iter()
            .map(|inline| inline.content_id)
            .collect();
        sent.sort();
        assert_eq!(sent, ["a", "c"]);
    }

    #[test]
    fn update_parked_evicts_oldest_beyond_count_cap() {
        let ids: Vec<String> = (0..=MAX_PARKED_INLINES)
            .map(|i| format!("img{i:02}"))
            .collect();
        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut inlines = map_of(&id_refs, 1);
        let mut parked = VecDeque::new();
        let evicted = update_parked(&mut inlines, &mut parked, &HashSet::new());
        assert_eq!(evicted, ["img00"]);
        assert!(!inlines.contains_key("img00"));
        assert_eq!(inlines.len(), MAX_PARKED_INLINES);
        assert_eq!(parked.len(), MAX_PARKED_INLINES);
    }

    #[test]
    fn update_parked_evicts_oldest_beyond_byte_cap() {
        let half_plus = MAX_PARKED_INLINE_BYTES / 2 + 1;
        let mut inlines = map_of(&["a", "b"], half_plus);
        let mut parked: VecDeque<String> = VecDeque::new();
        let evicted = update_parked(&mut inlines, &mut parked, &HashSet::new());
        assert_eq!(evicted, ["a"]);
        assert!(inlines.contains_key("b"));
        assert_eq!(parked, ["b"]);
    }

    #[test]
    fn update_parked_unparks_image_referenced_again() {
        let mut inlines = map_of(&["a"], 1);
        let mut parked = VecDeque::new();
        update_parked(&mut inlines, &mut parked, &HashSet::new());
        assert_eq!(parked, ["a"]);
        // An undo brings the reference back.
        let evicted = update_parked(&mut inlines, &mut parked, &set_of(&["a"]));
        assert!(evicted.is_empty());
        assert!(parked.is_empty());
        // Referenced images are never evicted, however many others are parked.
        let mut crowded = map_of(&["keep", "p01", "p02", "p03", "p04", "p05", "p06"], 1);
        crowded.extend(map_of(&["p07", "p08", "p09", "p10", "p11", "p12"], 1));
        let mut parked = VecDeque::new();
        update_parked(&mut crowded, &mut parked, &set_of(&["keep"]));
        assert!(crowded.contains_key("keep"));
        assert!(!parked.iter().any(|id| id == "keep"));
    }

    #[test]
    fn update_parked_forgets_ids_already_pruned() {
        let mut inlines = map_of(&["a", "b"], 1);
        let mut parked = VecDeque::new();
        update_parked(&mut inlines, &mut parked, &HashSet::new());
        // `apply_body` removed "a" for good.
        inlines.remove("a");
        update_parked(&mut inlines, &mut parked, &HashSet::new());
        assert_eq!(parked, ["b"]);
    }

    #[test]
    fn remove_markdown_tokens_keeps_other_images_and_text() {
        let text = "![a](cid:one) text ![b](cid:two) ![not an image](https://x) [link](cid:one)";
        let out = remove_markdown_inline_tokens(text, &["one".to_string()]);
        assert_eq!(
            out,
            " text ![b](cid:two) ![not an image](https://x) [link](cid:one)"
        );
        assert_eq!(
            remove_markdown_inline_tokens("![broken(cid:one)", &["one".into()]),
            "![broken(cid:one)"
        );
    }

    #[test]
    fn remove_markdown_tokens_never_span_lines() {
        let text = "See ![note\n\nkeep me\n\n![photo.png](cid:gone)";
        assert_eq!(
            remove_markdown_inline_tokens(text, &["gone".into()]),
            "See ![note\n\nkeep me\n\n"
        );
        assert_eq!(
            remove_markdown_inline_tokens("![a](cid:gone\nkeep)", &["gone".into()]),
            "![a](cid:gone\nkeep)"
        );
    }

    #[test]
    fn remove_markdown_tokens_strips_image_with_title() {
        assert_eq!(
            remove_markdown_inline_tokens("a ![x](cid:gone \"title\") b", &["gone".into()]),
            "a  b"
        );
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

    fn is_png(path: &Path) -> bool {
        path.extension().is_some_and(|ext| ext == "png")
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn drop_on_body_shows_images_inline_and_attaches_the_rest() {
        let (inline, attach) =
            split_dropped_paths(paths(&["a.png", "notes.pdf", "b.png"]), true, is_png);
        assert_eq!(inline, paths(&["a.png", "b.png"]));
        assert_eq!(attach, paths(&["notes.pdf"]));
    }

    #[test]
    fn drop_outside_body_attaches_images_too() {
        let (inline, attach) = split_dropped_paths(paths(&["a.png", "notes.pdf"]), false, is_png);
        assert!(inline.is_empty());
        assert_eq!(attach, paths(&["a.png", "notes.pdf"]));
    }

    #[test]
    fn images_past_the_inline_limit_overflow() {
        let (accepted, overflow) = split_at_inline_limit(vec![1, 2, 3], 8, 10);
        assert_eq!(accepted, vec![1, 2]);
        assert_eq!(overflow, vec![3]);
    }

    #[test]
    fn full_draft_overflows_every_image() {
        let (accepted, overflow) = split_at_inline_limit(vec![1, 2], 10, 10);
        assert!(accepted.is_empty());
        assert_eq!(overflow, vec![1, 2]);
    }
}
