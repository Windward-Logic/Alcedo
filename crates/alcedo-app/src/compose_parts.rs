//! The files and pictures a message being written carries, and the rules for
//! taking them in: what a pasted picture may be, how many pictures may go
//! inline, which files get a warning. Rules only. Reading a file from disk is
//! `attachment_reader`'s job and showing a picture is the page's.

use std::collections::{HashMap, HashSet, VecDeque};

use alcedo_core::{
    AttachmentLists, ComposeAttachment, ComposeInline, MAX_COMPOSE_INLINES, raster_image_mime,
};
use sha2::{Digest, Sha256};

use crate::compose_attachments::{split_at_inline_limit, update_parked};

/// The largest picture taken from the clipboard: 10 MB. Screenshots and photos
/// pasted from other programs are a few MB; a bigger one is a file to attach,
/// and the webview has to copy these bytes twice before Rust sees them.
pub const MAX_PASTED_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// The largest file read from disk: 100 MB. Mail servers refuse messages far
/// below it (about 25 MB, which the size warning follows), so a bigger file
/// only costs memory.
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// The most files taken from one pick or drop.
pub const MAX_FILES_AT_ONCE: usize = 50;

/// Why a pasted picture was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteError {
    /// Nothing came across.
    Empty,
    /// Over [`MAX_PASTED_IMAGE_BYTES`].
    TooLarge,
    /// The bytes are not a picture the editor can show.
    NotAnImage,
}

/// An attachment, with the number the page names it by.
#[derive(Debug)]
pub struct Attached {
    pub id: u32,
    pub part: ComposeAttachment,
    /// Hashed once, when the file was added: the local draft names files by it.
    pub sha256: String,
}

/// What a message carries besides its text.
#[derive(Debug, Default)]
pub struct ComposeParts {
    last_id: u32,
    attachments: Vec<Attached>,
    /// Pictures shown in the body, by content id.
    inlines: HashMap<String, ComposeInline>,
    /// Content ids of pictures in `inlines` that the body no longer mentions,
    /// oldest first: kept for an undo, never sent.
    parked: VecDeque<String>,
    /// The SHA-256 of each picture in `inlines`, which is what the body shows
    /// it by (`/cid/<sha256>`). Kept so no draw hashes a picture again.
    shas: HashMap<String, String>,
}

impl ComposeParts {
    pub fn attachments(&self) -> &[Attached] {
        &self.attachments
    }

    /// Add a file; the page names it by the returned number from now on.
    pub fn attach(&mut self, part: ComposeAttachment) -> u32 {
        self.last_id += 1;
        let sha256 = sha256_of(&part.bytes);
        self.attachments.push(Attached {
            id: self.last_id,
            part,
            sha256,
        });
        self.last_id
    }

    /// Take a file away. One that is gone already (an old click) changes nothing.
    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.attachments.len();
        self.attachments.retain(|attached| attached.id != id);
        self.attachments.len() != before
    }

    /// Keep the pictures the body mentions; park those it no longer does.
    pub fn park(&mut self, referenced: &HashSet<String>) {
        update_parked(&mut self.inlines, &mut self.parked, referenced);
        self.shas.retain(|cid, _| self.inlines.contains_key(cid));
    }

    /// Drop the pictures named by `cids` for good, shown or parked.
    pub fn forget(&mut self, cids: &HashSet<String>) {
        self.inlines.retain(|cid, _| !cids.contains(cid));
        self.parked.retain(|cid| !cids.contains(cid));
        self.shas.retain(|cid, _| !cids.contains(cid));
    }

    /// Add pictures up to the per-message limit; returns `(accepted, overflow)`.
    /// Pictures the body no longer mentions do not use up the limit.
    pub fn add_inlines(
        &mut self,
        images: Vec<ComposeInline>,
        referenced: &HashSet<String>,
    ) -> (Vec<ComposeInline>, Vec<ComposeInline>) {
        self.park(referenced);
        let (accepted, overflow) =
            split_at_inline_limit(images, self.live_inline_count(), MAX_COMPOSE_INLINES);
        for image in &accepted {
            self.inlines.insert(image.content_id.clone(), image.clone());
            self.shas
                .insert(image.content_id.clone(), sha256_of(&image.bytes));
        }
        (accepted, overflow)
    }

    /// The pictures the body shows, in the order of their content ids, which
    /// is a fixed order a draft can be compared in.
    pub fn live_inlines(&self) -> Vec<&ComposeInline> {
        let mut shown: Vec<&ComposeInline> = self
            .inlines
            .iter()
            .filter(|(cid, _)| !self.parked.contains(*cid))
            .map(|(_, image)| image)
            .collect();
        shown.sort_by(|a, b| a.content_id.cmp(&b.content_id));
        shown
    }

    /// The address (`/cid/<sha256>`) each held picture is shown from, by content id.
    pub fn shas(&self) -> &HashMap<String, String> {
        &self.shas
    }

    /// The pictures the body is thought to show.
    pub fn live_inline_count(&self) -> usize {
        self.inlines
            .keys()
            .filter(|cid| !self.parked.contains(*cid))
            .count()
    }

    /// The body stopped being HTML or Markdown: the pictures it mentioned
    /// become attachments (GNOME does the same), and the rest are dropped for
    /// good. Returns their content ids.
    pub fn drain_to_attachments(&mut self, referenced: &HashSet<String>) -> Vec<String> {
        let mut drained: Vec<ComposeInline> = self
            .inlines
            .drain()
            .map(|(_, image)| image)
            .filter(|image| referenced.contains(&image.content_id))
            .collect();
        // A map has no order; keep the result the same on every run.
        drained.sort_by(|a, b| {
            a.filename
                .cmp(&b.filename)
                .then(a.content_id.cmp(&b.content_id))
        });
        self.parked.clear();
        self.shas.clear();
        let mut cids = Vec::with_capacity(drained.len());
        for image in drained {
            cids.push(image.content_id.clone());
            self.attach(ComposeAttachment {
                filename: image.filename,
                mime: image.mime,
                bytes: image.bytes,
            });
        }
        cids
    }

    /// Whether leaving the message would lose a file or a picture.
    pub fn has_parts(&self) -> bool {
        !self.attachments.is_empty() || self.live_inline_count() > 0
    }

    /// Bytes of what would be sent: the attachments and the pictures shown.
    pub fn total_bytes(&self) -> u64 {
        let attached: usize = self
            .attachments
            .iter()
            .map(|attached| attached.part.bytes.len())
            .sum();
        let shown: usize = self
            .inlines
            .iter()
            .filter(|(cid, _)| !self.parked.contains(*cid))
            .map(|(_, image)| image.bytes.len())
            .sum();
        (attached + shown) as u64
    }
}

/// A file as an attachment. GNOME sends files as `application/octet-stream`.
pub fn attachment_of(filename: String, bytes: Vec<u8>) -> ComposeAttachment {
    ComposeAttachment {
        filename,
        mime: "application/octet-stream".to_string(),
        bytes,
    }
}

/// `bytes` as a picture to show in the body, typed by what they are, not by
/// what the file is called. Not a picture the editor can show: the name and
/// bytes come back, to attach instead.
pub fn inline_of(filename: String, bytes: Vec<u8>) -> Result<ComposeInline, (String, Vec<u8>)> {
    let Some(mime) = raster_image_mime(&bytes) else {
        return Err((filename, bytes));
    };
    Ok(ComposeInline {
        content_id: content_id_of(&bytes),
        filename,
        mime: mime.to_string(),
        bytes,
    })
}

/// A picture from the clipboard. The sender's claimed type is never used.
pub fn pasted_image(bytes: Vec<u8>) -> Result<ComposeInline, PasteError> {
    if bytes.is_empty() {
        return Err(PasteError::Empty);
    }
    if bytes.len() > MAX_PASTED_IMAGE_BYTES {
        return Err(PasteError::TooLarge);
    }
    let Some(mime) = raster_image_mime(&bytes) else {
        return Err(PasteError::NotAnImage);
    };
    Ok(ComposeInline {
        content_id: content_id_of(&bytes),
        filename: format!("image.{}", image_extension(mime)),
        mime: mime.to_string(),
        bytes,
    })
}

/// The same picture twice gets the same id, so it travels once.
fn content_id_of(bytes: &[u8]) -> String {
    format!("{}@alcedo.mail", sha256_of(bytes))
}

/// The SHA-256 of `bytes`, in lower-case hex.
pub fn sha256_of(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn image_extension(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/tiff" => "tif",
        "image/x-icon" => "ico",
        "image/avif" => "avif",
        "image/heic" => "heic",
        "image/jxl" => "jxl",
        _ => "png",
    }
}

/// Whether a mail program may block or warn about this file: its name, or
/// what its first bytes say it is (a program renamed `photo.png`).
pub fn is_risky(lists: &AttachmentLists, filename: &str, bytes: &[u8]) -> bool {
    lists.attachment_is_risky(filename, "application/octet-stream", program_mime(bytes))
}

/// The type of a native program, judged by its first bytes.
fn program_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x7FELF") {
        Some("application/x-executable")
    } else if bytes.starts_with(b"MZ") {
        Some("application/x-dosexec")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n rest of a picture";

    fn file(name: &str, size: usize) -> ComposeAttachment {
        attachment_of(name.to_string(), vec![0; size])
    }

    fn picture(tag: u8) -> ComposeInline {
        let mut bytes = PNG.to_vec();
        bytes.push(tag);
        inline_of(format!("p{tag}.png"), bytes).unwrap()
    }

    fn mentioned(images: &[&ComposeInline]) -> HashSet<String> {
        images
            .iter()
            .map(|image| image.content_id.clone())
            .collect()
    }

    #[test]
    fn a_removed_file_is_gone_and_a_second_click_changes_nothing() {
        let mut parts = ComposeParts::default();
        let first = parts.attach(file("a.txt", 1));
        let second = parts.attach(file("b.txt", 2));
        assert!(parts.remove(first));
        assert!(!parts.remove(first));
        let names: Vec<_> = parts.attachments().iter().map(|a| a.id).collect();
        assert_eq!(names, [second]);
    }

    #[test]
    fn a_number_is_never_given_twice() {
        let mut parts = ComposeParts::default();
        let first = parts.attach(file("a.txt", 1));
        parts.remove(first);
        assert_ne!(parts.attach(file("a.txt", 1)), first);
    }

    #[test]
    fn a_pasted_picture_is_typed_by_its_bytes_and_named_for_its_type() {
        let image = pasted_image(PNG.to_vec()).unwrap();
        assert_eq!(image.mime, "image/png");
        assert_eq!(image.filename, "image.png");
        assert!(image.content_id.ends_with("@alcedo.mail"));
        let jpeg = pasted_image(b"\xFF\xD8\xFF\xE0 data".to_vec()).unwrap();
        assert_eq!(
            (jpeg.mime.as_str(), jpeg.filename.as_str()),
            ("image/jpeg", "image.jpg")
        );
    }

    #[test]
    fn a_pasted_picture_over_the_limit_is_refused_and_one_at_the_limit_is_not() {
        let mut at_limit = PNG.to_vec();
        at_limit.resize(MAX_PASTED_IMAGE_BYTES, 0);
        assert!(pasted_image(at_limit.clone()).is_ok());
        at_limit.push(0);
        assert_eq!(pasted_image(at_limit), Err(PasteError::TooLarge));
    }

    #[test]
    fn pasted_bytes_that_are_not_a_picture_are_refused_whatever_they_claim() {
        assert_eq!(pasted_image(Vec::new()), Err(PasteError::Empty));
        assert_eq!(
            pasted_image(b"<svg onload=x>".to_vec()),
            Err(PasteError::NotAnImage)
        );
        assert_eq!(
            pasted_image(b"MZ a program".to_vec()),
            Err(PasteError::NotAnImage)
        );
    }

    #[test]
    fn the_same_picture_twice_has_one_content_id() {
        assert_eq!(picture(1).content_id, picture(1).content_id);
        assert_ne!(picture(1).content_id, picture(2).content_id);
    }

    #[test]
    fn a_file_named_png_that_is_not_a_picture_comes_back_to_attach() {
        let (name, bytes) = inline_of("fake.png".into(), b"hello".to_vec()).unwrap_err();
        assert_eq!(
            (name.as_str(), bytes.as_slice()),
            ("fake.png", b"hello".as_slice())
        );
    }

    #[test]
    fn pictures_past_the_limit_overflow_but_unmentioned_ones_do_not_count() {
        let mut parts = ComposeParts::default();
        let first: Vec<_> = (0..10).map(picture).collect();
        let shown = mentioned(&first.iter().collect::<Vec<_>>());
        let (accepted, overflow) = parts.add_inlines(first, &HashSet::new());
        assert_eq!((accepted.len(), overflow.len()), (10, 0));
        // All ten are in the body: an eleventh has no room.
        let (accepted, overflow) = parts.add_inlines(vec![picture(10)], &shown);
        assert_eq!((accepted.len(), overflow.len()), (0, 1));
        // The body let go of them (deleted, kept for an undo): there is room.
        let (accepted, overflow) = parts.add_inlines(vec![picture(10)], &HashSet::new());
        assert_eq!((accepted.len(), overflow.len()), (1, 0));
    }

    #[test]
    fn leaving_a_body_turns_the_shown_pictures_into_attachments_and_drops_the_rest() {
        let mut parts = ComposeParts::default();
        let (shown, gone) = (picture(1), picture(2));
        parts.add_inlines(vec![shown.clone(), gone], &HashSet::new());
        let cids = parts.drain_to_attachments(&mentioned(&[&shown]));
        assert_eq!(cids, [shown.content_id]);
        let names: Vec<_> = parts
            .attachments()
            .iter()
            .map(|a| a.part.filename.as_str())
            .collect();
        assert_eq!(names, ["p1.png"]);
        assert_eq!(parts.live_inline_count(), 0);
        assert_eq!(parts.attachments()[0].part.mime, "image/png");
    }

    #[test]
    fn a_message_with_only_parked_pictures_has_nothing_to_lose() {
        let mut parts = ComposeParts::default();
        assert!(!parts.has_parts());
        let image = picture(1);
        parts.add_inlines(vec![image.clone()], &HashSet::new());
        assert!(parts.has_parts());
        parts.park(&HashSet::new());
        assert!(!parts.has_parts());
        parts.park(&mentioned(&[&image]));
        assert!(parts.has_parts());
    }

    #[test]
    fn parked_pictures_do_not_count_toward_the_size() {
        let mut parts = ComposeParts::default();
        parts.attach(file("a.bin", 100));
        let image = picture(1);
        let size = image.bytes.len() as u64;
        parts.add_inlines(vec![image], &HashSet::new());
        assert_eq!(parts.total_bytes(), 100 + size);
        parts.park(&HashSet::new());
        assert_eq!(parts.total_bytes(), 100);
    }

    #[test]
    fn programs_are_risky_by_name_and_by_their_first_bytes() {
        let lists = AttachmentLists::defaults();
        assert!(is_risky(&lists, "setup.exe", b"anything"));
        assert!(is_risky(&lists, "page.html", b"<p>"));
        assert!(is_risky(&lists, "holiday.png", b"MZ\x90\x00"));
        assert!(is_risky(&lists, "tool", b"\x7FELF\x02"));
        assert!(!is_risky(&lists, "report.pdf", b"%PDF-1.7"));
        assert!(!is_risky(&lists, "photo.png", PNG));
    }

    #[test]
    fn the_risky_lists_from_settings_decide() {
        let mut lists = AttachmentLists::defaults();
        lists.risky_extensions = vec!["pdf".to_string()];
        lists.risky_mime_types = Vec::new();
        assert!(is_risky(&lists, "report.pdf", b"%PDF"));
        assert!(!is_risky(&lists, "setup.exe", b"MZ"));
    }
}
