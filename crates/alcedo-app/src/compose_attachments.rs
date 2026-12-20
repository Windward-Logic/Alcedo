//! The composer's attachment and inline-image rules that need no window: which
//! inline images a body mentions, which unmentioned ones are kept for an undo,
//! how many may go inline, what a drop does with each file, and the labels.
//! Both front ends call them; the GNOME composer's copies moved here with their
//! tests.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use alcedo_core::{AttachmentLists, ComposeFormat, ComposeInline, extension_of};
use alcedo_i18n::trf;

/// Images the body no longer mentions stay in the draft, so an undo can bring
/// them back. At most this many are kept...
pub const MAX_PARKED_INLINES: usize = 10;

/// ...and at most this many bytes of them.
pub const MAX_PARKED_INLINE_BYTES: usize = 25 * 1024 * 1024;

/// Split `items` into those that fit under the inline-image limit, given
/// `existing` inlines already in the draft, and the overflow.
pub fn split_at_inline_limit<T>(
    mut items: Vec<T>,
    existing: usize,
    limit: usize,
) -> (Vec<T>, Vec<T>) {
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

pub fn strip_cid_images(html: &str) -> String {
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

/// A file's size as a chip shows it: bytes, KB or MB, as GNOME's chips do.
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

/// The warning for an inline image of a type some mail programs do not show,
/// or `None` for the types most of them do.
pub fn inline_image_client_warning(filename: &str, lists: &AttachmentLists) -> Option<String> {
    if lists.filename_is_typical_inline_image(filename) {
        return None;
    }
    let kind = extension_of(filename)
        .map(|ext| ext.to_ascii_uppercase())
        .unwrap_or_else(|| "This".to_string());
    Some(format!(
        "{kind} images may not display in some email clients."
    ))
}

/// The name an attachment goes by: the last part of `path`, refused when it
/// is empty, not text, or could climb out of a folder.
pub fn attachment_name(path: &Path) -> Option<String> {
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
}

/// Raster picture types the HTML editor can show; the same family GNOME's
/// Insert image dialog offers, minus SVG (markup the page would have to run).
const PICTURE_EXTENSIONS: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "avif",
];

/// Whether a file name is a picture to show inline: a raster picture type, or
/// one of the typical inline extensions from settings.
pub fn looks_like_inline_image(filename: &str, lists: &AttachmentLists) -> bool {
    if lists.filename_is_typical_inline_image(filename) {
        return true;
    }
    extension_of(filename).is_some_and(|ext| PICTURE_EXTENSIONS.contains(&ext.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // A new body removed "a" for good.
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

    #[test]
    fn a_body_mentions_the_images_it_holds() {
        let html = r#"<p>hi</p><img src="alcedo-cid://aaa" alt="" data-cid="one@alcedo.mail"><img src="cid:two@x">"#;
        assert_eq!(
            referenced_inline_cids_html(html),
            set_of(&["one@alcedo.mail", "two@x"])
        );
    }

    #[test]
    fn a_markdown_body_mentions_the_images_it_holds() {
        let text = "a ![x](cid:one@alcedo.mail) b ![y](cid:two@x \"title\") ![z](https://x/a.png)";
        assert_eq!(
            referenced_inline_cids_markdown(text),
            set_of(&["one@alcedo.mail", "two@x"])
        );
    }

    #[test]
    fn stripping_cid_images_keeps_ordinary_images() {
        let html = r#"<img src="https://x/a.png"><img src="alcedo-cid://a" data-cid="g">"#;
        assert_eq!(strip_cid_images(html), r#"<img src="https://x/a.png">"#);
    }

    #[test]
    fn a_name_that_climbs_out_of_a_folder_is_refused() {
        assert_eq!(
            attachment_name(Path::new("/tmp/a/report.pdf")).as_deref(),
            Some("report.pdf")
        );
        assert_eq!(attachment_name(Path::new("/tmp/a/..")), None);
        assert_eq!(attachment_name(Path::new("/")), None);
        assert_eq!(attachment_name(Path::new("/tmp/a..b/x..y")), None);
    }

    #[test]
    fn chip_sizes_use_bytes_then_kb_then_mb() {
        assert_eq!(format_part_size(25), "25 B");
        assert_eq!(format_part_size(180 * 1024), "180 KB");
        assert_eq!(format_part_size(3 * 1024 * 1024 / 2), "1.5 MB");
    }

    #[test]
    fn only_untypical_inline_types_get_the_client_warning() {
        let lists = AttachmentLists::defaults();
        assert_eq!(inline_image_client_warning("a.PNG", &lists), None);
        assert_eq!(
            inline_image_client_warning("a.bmp", &lists).as_deref(),
            Some("BMP images may not display in some email clients.")
        );
    }

    #[test]
    fn the_inline_extensions_from_settings_decide_what_is_typical() {
        let mut lists = AttachmentLists::defaults();
        lists.typical_inline_image_extensions = vec!["bmp".to_string()];
        assert_eq!(inline_image_client_warning("a.bmp", &lists), None);
        assert!(inline_image_client_warning("a.png", &lists).is_some());
        assert!(looks_like_inline_image("a.bmp", &lists));
    }

    #[test]
    fn pictures_go_inline_and_other_files_do_not() {
        let lists = AttachmentLists::defaults();
        for name in ["a.png", "b.JPG", "c.webp", "d.tiff"] {
            assert!(looks_like_inline_image(name, &lists), "{name}");
        }
        for name in ["a.svg", "b.pdf", "c", "d.txt"] {
            assert!(!looks_like_inline_image(name, &lists), "{name}");
        }
    }
}
