//! What kind of file an attachment is, for picking its icon and type label.

use crate::attachment::{extension_of, strip_mime_params};

/// Broad file family shown on an attachment chip. Add a variant here, a rule
/// in [`attachment_kind`], and an icon row in the UI's attachment icon table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttachmentKind {
    Pdf,
    Document,
    Spreadsheet,
    Presentation,
    Image,
    Audio,
    Video,
    Archive,
    Calendar,
    Contact,
    Email,
    Key,
    Code,
    Text,
    Generic,
}

impl AttachmentKind {
    pub const ALL: [AttachmentKind; 15] = [
        Self::Pdf,
        Self::Document,
        Self::Spreadsheet,
        Self::Presentation,
        Self::Image,
        Self::Audio,
        Self::Video,
        Self::Archive,
        Self::Calendar,
        Self::Contact,
        Self::Email,
        Self::Key,
        Self::Code,
        Self::Text,
        Self::Generic,
    ];
}

const SPREADSHEET_EXTS: &[&str] = &["xls", "xlsx", "xlsm", "ods", "csv", "tsv", "numbers"];
const PRESENTATION_EXTS: &[&str] = &["ppt", "pptx", "odp", "key"];
const DOCUMENT_EXTS: &[&str] = &["doc", "docx", "odt", "rtf", "pages", "epub"];
const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "heif", "avif", "svg", "ico",
];
const AUDIO_EXTS: &[&str] = &["mp3", "wav", "ogg", "oga", "opus", "flac", "m4a", "aac"];
const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv"];
const ARCHIVE_EXTS: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst", "iso", "dmg",
];
const CALENDAR_EXTS: &[&str] = &["ics", "ical", "ifb", "vcs"];
const CONTACT_EXTS: &[&str] = &["vcf", "vcard"];
const EMAIL_EXTS: &[&str] = &["eml", "msg"];
const KEY_EXTS: &[&str] = &[
    "asc", "gpg", "pgp", "sig", "p7s", "p7m", "pem", "crt", "cer", "der", "p12", "pfx",
];
const CODE_EXTS: &[&str] = &[
    "rs", "py", "js", "ts", "c", "h", "cpp", "hpp", "cs", "java", "kt", "go", "rb", "php", "sh",
    "swift", "sql", "json", "xml", "yaml", "yml", "toml", "html", "htm", "css",
];
const TEXT_EXTS: &[&str] = &["txt", "md", "log", "ini", "cfg"];

/// Classify by MIME type first, then by extension. Mail clients often send
/// `application/octet-stream` or `text/plain`, so the extension is the usual
/// tie-breaker. A zip MIME type also defers to an Office, OpenDocument or
/// EPUB extension, since those files are zip containers and are sometimes
/// sent as `application/zip`.
pub fn attachment_kind(mime: &str, filename: &str) -> AttachmentKind {
    let mime = strip_mime_params(mime).to_ascii_lowercase();
    let from_extension = || extension_of(filename).and_then(|ext| kind_from_extension(&ext));
    if ZIP_MIMES.contains(&mime.as_str()) {
        return from_extension()
            .filter(|kind| ZIP_CONTAINER_KINDS.contains(kind))
            .unwrap_or(AttachmentKind::Archive);
    }
    if mime == "text/plain" {
        return from_extension().unwrap_or(AttachmentKind::Text);
    }
    kind_from_mime(&mime)
        .or_else(from_extension)
        .unwrap_or(AttachmentKind::Generic)
}

const ZIP_MIMES: &[&str] = &[
    "application/zip",
    "application/x-zip",
    "application/x-zip-compressed",
];
const ZIP_CONTAINER_KINDS: &[AttachmentKind] = &[
    AttachmentKind::Document,
    AttachmentKind::Spreadsheet,
    AttachmentKind::Presentation,
];

const MIME_TABLE: [(&[&str], AttachmentKind); 8] = [
    (
        &["application/pdf", "application/x-pdf"],
        AttachmentKind::Pdf,
    ),
    (
        &["text/calendar", "application/ics", "application/x-ics"],
        AttachmentKind::Calendar,
    ),
    (
        &["text/vcard", "text/x-vcard", "text/directory"],
        AttachmentKind::Contact,
    ),
    (
        &["message/rfc822", "application/vnd.ms-outlook"],
        AttachmentKind::Email,
    ),
    (
        &[
            "application/pgp-keys",
            "application/pgp-signature",
            "application/pgp-encrypted",
            "application/pkcs7-signature",
            "application/x-pkcs7-signature",
            "application/pkcs7-mime",
            "application/pkcs8",
            "application/x-pem-file",
            "application/x-pem-key",
            "application/x-x509-ca-cert",
        ],
        AttachmentKind::Key,
    ),
    (
        &["text/csv", "text/tab-separated-values"],
        AttachmentKind::Spreadsheet,
    ),
    (
        &["application/rtf", "text/rtf", "application/epub+zip"],
        AttachmentKind::Document,
    ),
    (
        &[
            "application/json",
            "application/xml",
            "text/xml",
            "application/sql",
            "application/javascript",
            "text/javascript",
            "text/x-python",
            "text/x-rust",
            "text/x-shellscript",
            "text/css",
            "text/html",
        ],
        AttachmentKind::Code,
    ),
];

const KEYNOTE_MIMES: &[&str] = &[
    "application/vnd.apple.keynote",
    "application/x-iwork-keynote-sffkey",
];

/// `None` for types that say little, such as `application/octet-stream`.
fn kind_from_mime(mime: &str) -> Option<AttachmentKind> {
    use AttachmentKind::*;
    if let Some((_, kind)) = MIME_TABLE.iter().find(|(mimes, _)| mimes.contains(&mime)) {
        return Some(*kind);
    }
    let kind = match mime {
        _ if mime.starts_with("image/") => Image,
        _ if mime.starts_with("audio/") => Audio,
        _ if mime.starts_with("video/") => Video,
        _ if mime.contains("spreadsheet") || mime.contains("excel") => Spreadsheet,
        _ if mime.contains("presentation")
            || mime.contains("powerpoint")
            || KEYNOTE_MIMES.contains(&mime) =>
        {
            Presentation
        }
        _ if mime.contains("wordprocessing")
            || mime.contains("msword")
            || mime.contains("opendocument.text") =>
        {
            Document
        }
        _ if mime.contains("zip")
            || mime.contains("compressed")
            || mime.contains("x-tar")
            || mime.contains("x-7z")
            || mime.contains("x-rar") =>
        {
            Archive
        }
        _ if mime.starts_with("text/") => Text,
        _ => return None,
    };
    Some(kind)
}

const EXTENSION_TABLE: [(&[&str], AttachmentKind); 14] = [
    (&["pdf"], AttachmentKind::Pdf),
    (SPREADSHEET_EXTS, AttachmentKind::Spreadsheet),
    (PRESENTATION_EXTS, AttachmentKind::Presentation),
    (DOCUMENT_EXTS, AttachmentKind::Document),
    (IMAGE_EXTS, AttachmentKind::Image),
    (AUDIO_EXTS, AttachmentKind::Audio),
    (VIDEO_EXTS, AttachmentKind::Video),
    (ARCHIVE_EXTS, AttachmentKind::Archive),
    (CALENDAR_EXTS, AttachmentKind::Calendar),
    (CONTACT_EXTS, AttachmentKind::Contact),
    (EMAIL_EXTS, AttachmentKind::Email),
    (KEY_EXTS, AttachmentKind::Key),
    (CODE_EXTS, AttachmentKind::Code),
    (TEXT_EXTS, AttachmentKind::Text),
];

fn kind_from_extension(ext: &str) -> Option<AttachmentKind> {
    EXTENSION_TABLE
        .iter()
        .find(|(exts, _)| exts.contains(&ext))
        .map(|(_, kind)| *kind)
}

/// Short upper-case type label such as `PDF` or `DOCX`, shown beside the
/// size. `None` when the name has no short, plain extension.
pub fn attachment_type_badge(filename: &str) -> Option<String> {
    const MAX_BADGE_CHARS: usize = 5;
    extension_of(filename)
        .filter(|ext| {
            ext.len() <= MAX_BADGE_CHARS && ext.chars().all(|c| c.is_ascii_alphanumeric())
        })
        .map(|ext| ext.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_is_its_own_kind_not_a_word_document() {
        assert_eq!(
            attachment_kind("application/pdf", "a.pdf"),
            AttachmentKind::Pdf
        );
        assert_eq!(
            attachment_kind(
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                "a.docx"
            ),
            AttachmentKind::Document
        );
    }

    #[test]
    fn octet_stream_falls_back_to_the_extension() {
        let cases = [
            ("report.XLSX", AttachmentKind::Spreadsheet),
            ("deck.pptx", AttachmentKind::Presentation),
            ("contract.pdf", AttachmentKind::Pdf),
            ("backup.tar.gz", AttachmentKind::Archive),
            ("forwarded.eml", AttachmentKind::Email),
            ("signature.asc", AttachmentKind::Key),
            ("main.rs", AttachmentKind::Code),
        ];
        for (name, kind) in cases {
            assert_eq!(
                attachment_kind("application/octet-stream", name),
                kind,
                "{name}"
            );
        }
    }

    #[test]
    fn plain_text_mime_defers_to_the_extension() {
        assert_eq!(
            attachment_kind("text/plain", "data.csv"),
            AttachmentKind::Spreadsheet
        );
        assert_eq!(
            attachment_kind("text/plain", "notes.txt"),
            AttachmentKind::Text
        );
        assert_eq!(
            attachment_kind("text/plain", "README"),
            AttachmentKind::Text
        );
    }

    #[test]
    fn zip_mime_defers_to_a_known_container_extension() {
        assert_eq!(
            attachment_kind("application/zip", "report.xlsx"),
            AttachmentKind::Spreadsheet
        );
        assert_eq!(
            attachment_kind("application/x-zip-compressed", "letter.docx"),
            AttachmentKind::Document
        );
        assert_eq!(
            attachment_kind("application/zip", "bundle"),
            AttachmentKind::Archive
        );
    }

    #[test]
    fn archive_mime_keeps_its_kind_for_a_non_container_extension() {
        assert_eq!(
            attachment_kind("application/zip", "photo.png"),
            AttachmentKind::Archive
        );
        assert_eq!(
            attachment_kind("application/x-rar-compressed", "invoice.pdf"),
            AttachmentKind::Archive
        );
        assert_eq!(
            attachment_kind("application/gzip", "report.xlsx"),
            AttachmentKind::Archive
        );
    }

    #[test]
    fn mime_parameters_are_ignored() {
        let cases = [
            (
                "text/plain; charset=utf-8",
                "data.csv",
                AttachmentKind::Spreadsheet,
            ),
            (
                "text/calendar; method=REQUEST; charset=UTF-8",
                "invite.ics",
                AttachmentKind::Calendar,
            ),
            (
                "text/csv; charset=utf-8",
                "report.csv",
                AttachmentKind::Spreadsheet,
            ),
            (
                "text/vcard; charset=utf-8",
                "me.vcf",
                AttachmentKind::Contact,
            ),
            (
                "text/html; charset=utf-8",
                "page.html",
                AttachmentKind::Code,
            ),
            ("application/pdf; name=doc", "doc", AttachmentKind::Pdf),
        ];
        for (mime, name, kind) in cases {
            assert_eq!(attachment_kind(mime, name), kind, "{mime}");
        }
    }

    #[test]
    fn keynote_and_private_key_mime_types_are_recognised() {
        assert_eq!(
            attachment_kind("application/vnd.apple.keynote", "talk.key"),
            AttachmentKind::Presentation
        );
        assert_eq!(
            attachment_kind("application/x-iwork-keynote-sffkey", "talk.key"),
            AttachmentKind::Presentation
        );
        assert_eq!(
            attachment_kind("application/pkcs8", "server.key"),
            AttachmentKind::Key
        );
        assert_eq!(
            attachment_kind("application/x-pem-key", "server.key"),
            AttachmentKind::Key
        );
    }

    #[test]
    fn no_extension_is_listed_under_two_kinds() {
        let mut seen = std::collections::HashMap::new();
        for ext in EXTENSION_TABLE.iter().flat_map(|(exts, _)| exts.iter()) {
            assert!(seen.insert(*ext, ()).is_none(), "{ext} listed twice");
        }
    }

    #[test]
    fn mime_wins_over_a_misleading_extension() {
        assert_eq!(
            attachment_kind("image/jpeg", "scan.pdf"),
            AttachmentKind::Image
        );
    }

    #[test]
    fn mime_is_matched_case_and_space_insensitively() {
        assert_eq!(
            attachment_kind(" Video/MP4 ", "clip"),
            AttachmentKind::Video
        );
    }

    #[test]
    fn media_calendar_and_contact_types_are_recognised() {
        assert_eq!(
            attachment_kind("audio/mpeg", "song.mp3"),
            AttachmentKind::Audio
        );
        assert_eq!(
            attachment_kind("text/calendar", "invite.ics"),
            AttachmentKind::Calendar
        );
        assert_eq!(
            attachment_kind("text/vcard", "me.vcf"),
            AttachmentKind::Contact
        );
        assert_eq!(
            attachment_kind("application/zip", "files.zip"),
            AttachmentKind::Archive
        );
    }

    #[test]
    fn unknown_type_without_extension_is_generic() {
        assert_eq!(
            attachment_kind("application/octet-stream", "blob"),
            AttachmentKind::Generic
        );
        assert_eq!(attachment_kind("", ""), AttachmentKind::Generic);
    }

    #[test]
    fn badge_is_the_upper_case_extension() {
        assert_eq!(
            attachment_type_badge("Agreement - Carter.pdf").as_deref(),
            Some("PDF")
        );
        assert_eq!(attachment_type_badge("sheet.xlsx").as_deref(), Some("XLSX"));
    }

    #[test]
    fn badge_is_omitted_for_long_odd_or_missing_extensions() {
        assert_eq!(attachment_type_badge("README"), None);
        assert_eq!(attachment_type_badge("archive.verylongext"), None);
        assert_eq!(attachment_type_badge("weird.p-d"), None);
        assert_eq!(attachment_type_badge(".hidden"), None);
    }
}
