//! The `alcedo-mail` scheme: serves prepared mail documents and their inline
//! images to the reader's sandboxed frame, and account chip photos to the
//! app's own page (`/avatar/<account>`, and `/avatar/<account>/pending` for
//! the one picked on an account page and not saved yet). A photo needs the
//! run's key (`k=`): a mail on the same origin can name the address, never
//! the key (review finding 6). The help page has a route of its own
//! ([`crate::help_page`]).
//!
//! `/raw/<id>?k=` is a message's source for the "Message Source" dialog: plain
//! text under a policy that allows nothing at all, so a source holding HTML
//! or script is only ever shown as text. It answers only while that dialog is
//! open, and only with the dialog's own key (decision 9).
//!
//! [`build_response`] is pure: it reads only the [`ResourceStore`] it is given
//! (never the file system), so every header is unit-tested. The headers are
//! the second wall around mail HTML, after the sanitiser: no `script-src`, so
//! no script runs even if one slips through, and no remote loads unless the
//! document was prepared with remote images allowed.

use alcedo_app::avatar_key::AvatarKey;
use alcedo_app::mail_document::{PREVIEW_PATH_PREFIX, PreparedDocument};
use alcedo_core::{AccountId, MessageId};
use tauri::http::{Response, StatusCode, header};

use crate::webview_policy::mail_origin;

/// Length of the document key `AppState` puts in `?k=` (a mail's or a
/// preview's).
const DOCUMENT_KEY_LEN: usize = 32;

/// Length of a hex SHA-256, the name of an inline image.
const SHA256_HEX_LEN: usize = 64;

/// What the protocol may serve.
pub trait ResourceStore {
    fn document(&self, message: MessageId, key: &str) -> Option<&PreparedDocument>;
    fn inline_image(&self, sha256: &str) -> Option<&[u8]>;
    /// A composer's Markdown preview, rendered by `AppState`.
    fn preview(&self, composer: u32, key: &str) -> Option<&PreparedDocument>;
    /// The chip photo of `account`, or (`pending`) the one on its open page.
    fn avatar(&self, account: AccountId, pending: bool) -> Option<&[u8]>;
    /// The run's key, which a photo's address must carry.
    fn avatar_key(&self) -> &AvatarKey;
    /// The sources an open "Message Source" dialog of `message` shows, each
    /// with its key. None once the dialog closed.
    fn raw_sources(&self, message: MessageId) -> Vec<(&str, &[u8])>;
}

/// Answer one request for `path_and_query` (for example `/msg/12?k=…`).
/// `frame_ancestors` is the list of origins allowed to embed the document.
pub fn build_response(
    path_and_query: &str,
    store: &impl ResourceStore,
    frame_ancestors: &str,
) -> Response<Vec<u8>> {
    let (path, query) = path_and_query
        .split_once('?')
        .unwrap_or((path_and_query, ""));
    if let Some(id) = path.strip_prefix("/msg/") {
        return message_response(id, query, store, frame_ancestors);
    }
    if let Some(sha) = path.strip_prefix("/cid/") {
        return inline_image_response(sha, store);
    }
    if let Some(id) = path.strip_prefix(PREVIEW_PATH_PREFIX) {
        return preview_response(id, query, store, frame_ancestors);
    }
    if let Some(rest) = path.strip_prefix("/avatar/") {
        return avatar_response(rest, query, store);
    }
    if let Some(id) = path.strip_prefix("/raw/") {
        return raw_source_response(id, query, store, frame_ancestors);
    }
    not_found()
}

/// A message's source as plain text, under the key of its open dialog. The
/// bytes are shown as they came, invalid UTF-8 replaced: the policy allows
/// nothing to load or run, and `nosniff` keeps the browser from reading the
/// text as anything else.
fn raw_source_response(
    id: &str,
    query: &str,
    store: &impl ResourceStore,
    frame_ancestors: &str,
) -> Response<Vec<u8>> {
    let Ok(id) = id.parse::<i64>() else {
        return not_found();
    };
    let Some(given) = query_value(query, "k").filter(|key| is_hex(key, DOCUMENT_KEY_LEN)) else {
        return not_found();
    };
    let sources = store.raw_sources(MessageId(id));
    let Some((_, bytes)) = sources.into_iter().find(|(key, _)| {
        aws_lc_rs::constant_time::verify_slices_are_equal(given.as_bytes(), key.as_bytes()).is_ok()
    }) else {
        tracing::debug!("message source asked for without an open dialog's key");
        return not_found();
    };
    with_common_headers(Response::builder())
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(
            header::CONTENT_SECURITY_POLICY,
            raw_source_csp(frame_ancestors),
        )
        .body(String::from_utf8_lossy(bytes).into_owned().into_bytes())
        .unwrap_or_else(|_| not_found())
}

/// The third-party licence notice as plain text under the same policy as a
/// message's source, or a 404 when the app has none (a development run).
pub fn third_party_response(text: Option<&[u8]>, frame_ancestors: &str) -> Response<Vec<u8>> {
    let Some(text) = text else {
        return not_found();
    };
    with_common_headers(Response::builder())
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(
            header::CONTENT_SECURITY_POLICY,
            raw_source_csp(frame_ancestors),
        )
        .body(String::from_utf8_lossy(text).into_owned().into_bytes())
        .unwrap_or_else(|_| not_found())
}

/// Nothing may load or run in a message's source; only the app may frame it.
pub fn raw_source_csp(frame_ancestors: &str) -> String {
    format!("default-src 'none'; frame-ancestors {frame_ancestors}")
}

/// `<account>` or `<account>/pending`, the account id in its one written
/// form (lower case, with hyphens), with the run's key in `k=`. The `?v=`
/// that names the photo's bytes is only for the webview's cache and is not
/// read.
fn avatar_response(rest: &str, query: &str, store: &impl ResourceStore) -> Response<Vec<u8>> {
    if !carries_key(query, store.avatar_key()) {
        tracing::debug!("photo asked for without the run's key");
        return not_found();
    }
    let (id, pending) = match rest.strip_suffix("/pending") {
        Some(id) => (id, true),
        None => (rest, false),
    };
    let Some(account) = parse_account_id(id) else {
        return not_found();
    };
    let Some(bytes) = store.avatar(account, pending) else {
        return not_found();
    };
    raster_response(bytes)
}

/// `k=` is the run's key. Compared in constant time, so the time an answer
/// takes says nothing about how much of a guess was right.
fn carries_key(query: &str, key: &AvatarKey) -> bool {
    query_value(query, "k").is_some_and(|given| {
        aws_lc_rs::constant_time::verify_slices_are_equal(given.as_bytes(), key.as_str().as_bytes())
            .is_ok()
    })
}

fn parse_account_id(text: &str) -> Option<AccountId> {
    let id = uuid::Uuid::try_parse(text).ok()?;
    let canonical = id.hyphenated().to_string();
    (canonical == text).then_some(AccountId(id))
}

fn message_response(
    id: &str,
    query: &str,
    store: &impl ResourceStore,
    frame_ancestors: &str,
) -> Response<Vec<u8>> {
    let Ok(id) = id.parse::<i64>() else {
        return not_found();
    };
    let Some(key) = query_value(query, "k").filter(|key| is_hex(key, DOCUMENT_KEY_LEN)) else {
        return not_found();
    };
    let Some(document) = store.document(MessageId(id), key) else {
        return not_found();
    };
    document_response(document, frame_ancestors)
}

/// A Markdown preview is served like a mail: the same policy, so no script
/// runs in it and nothing loads from the network.
fn preview_response(
    id: &str,
    query: &str,
    store: &impl ResourceStore,
    frame_ancestors: &str,
) -> Response<Vec<u8>> {
    let Ok(id) = id.parse::<u32>() else {
        return not_found();
    };
    let Some(key) = query_value(query, "k").filter(|key| is_hex(key, DOCUMENT_KEY_LEN)) else {
        return not_found();
    };
    let Some(document) = store.preview(id, key) else {
        return not_found();
    };
    document_response(document, frame_ancestors)
}

fn document_response(document: &PreparedDocument, frame_ancestors: &str) -> Response<Vec<u8>> {
    with_common_headers(Response::builder())
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(
            header::CONTENT_SECURITY_POLICY,
            mail_csp(document.allows_remote_images, frame_ancestors),
        )
        .body(document.html.clone().into_bytes())
        .unwrap_or_else(|_| not_found())
}

/// Bytes go out only when their content is a raster image, whatever was
/// stored: a sender can label an SVG (which can carry script) as a PNG.
fn inline_image_response(sha: &str, store: &impl ResourceStore) -> Response<Vec<u8>> {
    if !is_hex(sha, SHA256_HEX_LEN) {
        return not_found();
    }
    let Some(bytes) = store.inline_image(sha) else {
        return not_found();
    };
    raster_response(bytes)
}

/// A picture, only if its first bytes say it is one (never HTML or SVG).
fn raster_response(bytes: &[u8]) -> Response<Vec<u8>> {
    let Some(mime) = alcedo_core::raster_image_mime(bytes) else {
        return not_found();
    };
    with_common_headers(Response::builder())
        .header(header::CONTENT_TYPE, mime)
        .body(bytes.to_vec())
        .unwrap_or_else(|_| not_found())
}

/// The policy of one mail document. `https:` images only when the document
/// was prepared with remote images allowed; never scripts, forms or frames.
/// The sandboxed frame has an opaque origin, so `'self'` would match nothing
/// (spike finding): the mail origin is named, in this platform's form only.
/// The other form would be a real web address here (`http://…localhost` on
/// Linux is the loopback web server, not this scheme).
pub fn mail_csp(allows_remote_images: bool, frame_ancestors: &str) -> String {
    let remote = if allows_remote_images { " https:" } else { "" };
    let mail = mail_origin();
    format!(
        "default-src 'none'; img-src {mail} data:{remote}; style-src 'unsafe-inline'; \
         font-src {mail} data:; base-uri 'none'; form-action 'none'; \
         frame-ancestors {frame_ancestors}"
    )
}

pub(crate) fn with_common_headers(
    builder: tauri::http::response::Builder,
) -> tauri::http::response::Builder {
    builder
        .header(header::REFERRER_POLICY, "no-referrer")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
}

pub(crate) fn not_found() -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = StatusCode::NOT_FOUND;
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    response
}

fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";
    const ANCESTORS: &str = "tauri://localhost http://tauri.localhost";
    /// The run's avatar key in these tests.
    const RUN_KEY: &str = "fedcba9876543210fedcba9876543210";
    static AVATAR_KEY: std::sync::LazyLock<AvatarKey> =
        std::sync::LazyLock::new(|| AvatarKey::from_hex(RUN_KEY).unwrap());

    #[derive(Default)]
    struct Store {
        documents: HashMap<(MessageId, String), PreparedDocument>,
        images: HashMap<String, Vec<u8>>,
        previews: HashMap<(u32, String), PreparedDocument>,
        avatars: HashMap<(AccountId, bool), Vec<u8>>,
        raw: HashMap<MessageId, Vec<(String, Vec<u8>)>>,
    }

    impl ResourceStore for Store {
        fn document(&self, message: MessageId, key: &str) -> Option<&PreparedDocument> {
            self.documents.get(&(message, key.to_string()))
        }
        fn inline_image(&self, sha256: &str) -> Option<&[u8]> {
            self.images.get(sha256).map(Vec::as_slice)
        }
        fn preview(&self, composer: u32, key: &str) -> Option<&PreparedDocument> {
            self.previews.get(&(composer, key.to_string()))
        }
        fn avatar(&self, account: AccountId, pending: bool) -> Option<&[u8]> {
            self.avatars.get(&(account, pending)).map(Vec::as_slice)
        }
        fn avatar_key(&self) -> &AvatarKey {
            &AVATAR_KEY
        }
        fn raw_sources(&self, message: MessageId) -> Vec<(&str, &[u8])> {
            self.raw
                .get(&message)
                .into_iter()
                .flatten()
                .map(|(key, bytes)| (key.as_str(), bytes.as_slice()))
                .collect()
        }
    }

    /// Message 7's source, open under [`KEY`].
    fn store_with_source(bytes: &[u8]) -> Store {
        let mut store = Store::default();
        store
            .raw
            .insert(MessageId(7), vec![(KEY.to_string(), bytes.to_vec())]);
        store
    }

    #[test]
    fn a_source_is_plain_text_under_a_policy_that_allows_nothing() {
        let source = b"Subject: hi\r\n\r\n<script>alert(1)</script><img src=https://x/>";
        let response = build_response(
            &format!("/raw/7?k={KEY}"),
            &store_with_source(source),
            ANCESTORS,
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            header_of(&response, header::CONTENT_SECURITY_POLICY),
            "default-src 'none'; frame-ancestors tauri://localhost http://tauri.localhost"
        );
        assert_eq!(
            header_of(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        assert_eq!(header_of(&response, header::CACHE_CONTROL), "no-store");
        assert_eq!(header_of(&response, header::REFERRER_POLICY), "no-referrer");
        assert_eq!(response.body(), source, "the bytes as they came");
    }

    #[test]
    fn the_licence_notice_is_plain_text_under_a_policy_that_allows_nothing() {
        let response = third_party_response(Some(b"<script>x</script> MIT"), ANCESTORS);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            header_of(&response, header::CONTENT_SECURITY_POLICY),
            "default-src 'none'; frame-ancestors tauri://localhost http://tauri.localhost"
        );
        assert_eq!(
            header_of(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        assert_eq!(header_of(&response, header::CACHE_CONTROL), "no-store");
        assert_eq!(response.body(), b"<script>x</script> MIT");
    }

    #[test]
    fn without_a_notice_the_route_is_a_404() {
        let response = third_party_response(None, ANCESTORS);
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(response.body().is_empty());
    }

    #[test]
    fn a_source_that_is_not_utf8_is_shown_with_replacements() {
        let response = build_response(
            &format!("/raw/7?k={KEY}"),
            &store_with_source(b"Subject: caf\xe9\r\n"),
            ANCESTORS,
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            String::from_utf8(response.body().clone()).unwrap(),
            "Subject: caf\u{FFFD}\r\n"
        );
    }

    #[test]
    fn a_source_needs_its_dialogs_key_and_message() {
        let store = store_with_source(b"Subject: hi");
        let upper = KEY.to_uppercase();
        for path in [
            "/raw/7".to_string(),
            "/raw/7?k=".to_string(),
            "/raw/7?k=wrong".to_string(),
            "/raw/7?k=fedcba9876543210fedcba9876543210".to_string(),
            format!("/raw/7?k={upper}"),
            format!("/raw/7?k={}", &KEY[..31]),
            format!("/raw/7?k={KEY}0"),
            format!("/raw/8?k={KEY}"),
            format!("/raw/x?k={KEY}"),
            format!("/raw/-7?k={KEY}"),
            format!("/raw/7/?k={KEY}"),
            format!("/raw/?k={KEY}"),
            format!("/raw/7/../../msg/7?k={KEY}"),
        ] {
            let response = build_response(&path, &store, ANCESTORS);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
            assert!(response.body().is_empty(), "{path}");
            assert_eq!(
                header_of(&response, header::X_CONTENT_TYPE_OPTIONS),
                "nosniff"
            );
        }
    }

    #[test]
    fn a_closed_dialogs_source_is_not_served() {
        let response = build_response(&format!("/raw/7?k={KEY}"), &Store::default(), ANCESTORS);
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn each_open_dialog_is_served_under_its_own_key_only() {
        const OTHER: &str = "abcdefabcdefabcdefabcdefabcdef12";
        let mut store = Store::default();
        store.raw.insert(
            MessageId(7),
            vec![
                (KEY.to_string(), b"main".to_vec()),
                (OTHER.to_string(), b"window".to_vec()),
            ],
        );
        for (key, body) in [(KEY, b"main".as_slice()), (OTHER, b"window")] {
            let response = build_response(&format!("/raw/7?k={key}"), &store, ANCESTORS);
            assert_eq!(response.body(), body);
        }
    }

    #[test]
    fn a_preview_is_served_under_its_key_with_the_mail_policy() {
        let mut store = Store::default();
        store.previews.insert(
            (3, KEY.to_string()),
            PreparedDocument {
                html: "<p><strong>hi</strong></p>".into(),
                allows_remote_images: false,
            },
        );
        let response = build_response(&format!("/preview/3?k={KEY}"), &store, ANCESTORS);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CONTENT_SECURITY_POLICY),
            mail_csp(false, ANCESTORS)
        );
        for path in [
            "/preview/3".to_string(),
            "/preview/4?k=0123456789abcdef0123456789abcdef".to_string(),
            "/preview/3?k=wrong".to_string(),
            format!("/preview/x?k={KEY}"),
            format!("/preview/-3?k={KEY}"),
        ] {
            let response = build_response(&path, &store, ANCESTORS);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }

    fn store_with_document(allows_remote_images: bool) -> Store {
        let mut store = Store::default();
        store.documents.insert(
            (MessageId(7), KEY.to_string()),
            PreparedDocument {
                html: "<p>hi</p>".into(),
                allows_remote_images,
            },
        );
        store
    }

    fn header_of(response: &Response<Vec<u8>>, name: header::HeaderName) -> &str {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    fn sha(fill: char) -> String {
        std::iter::repeat_n(fill, SHA256_HEX_LEN).collect()
    }

    #[test]
    fn msg_response_has_strict_csp() {
        let response = build_response(
            &format!("/msg/7?k={KEY}"),
            &store_with_document(false),
            ANCESTORS,
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body(), b"<p>hi</p>");
        let csp = header_of(&response, header::CONTENT_SECURITY_POLICY);
        assert!(csp.starts_with("default-src 'none';"), "{csp}");
        assert!(!csp.contains("script-src"), "{csp}");
        assert!(!csp.contains("https:"), "{csp}");
        assert!(
            !csp.contains("'self'"),
            "the sandboxed frame has no self: {csp}"
        );
        assert!(csp.contains("form-action 'none'"), "{csp}");
        assert!(csp.contains("base-uri 'none'"), "{csp}");
        assert!(
            csp.contains(&format!("frame-ancestors {ANCESTORS}")),
            "{csp}"
        );
        assert_eq!(
            header_of(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
    }

    #[test]
    fn csp_names_only_this_platforms_mail_origin() {
        let csp = mail_csp(false, ANCESTORS);
        let other = if cfg!(windows) {
            "alcedo-mail://localhost"
        } else {
            "http://alcedo-mail.localhost"
        };
        assert!(
            csp.contains(&format!("img-src {} data:", mail_origin())),
            "{csp}"
        );
        assert!(!csp.contains(other), "{csp}");
    }

    #[test]
    fn csp_allows_https_images_only_when_allowed() {
        let allowed = build_response(
            &format!("/msg/7?k={KEY}"),
            &store_with_document(true),
            ANCESTORS,
        );
        let csp = header_of(&allowed, header::CONTENT_SECURITY_POLICY);
        let img_src = csp
            .split(';')
            .find(|part| part.trim().starts_with("img-src"))
            .unwrap();
        assert!(img_src.contains(" https:"), "{csp}");
        assert!(!csp.contains("script-src"), "{csp}");
        let default_src = csp.split(';').next().unwrap();
        assert_eq!(default_src, "default-src 'none'");
    }

    #[test]
    fn referrer_policy_is_no_referrer() {
        let response = build_response(
            &format!("/msg/7?k={KEY}"),
            &store_with_document(false),
            ANCESTORS,
        );
        assert_eq!(header_of(&response, header::REFERRER_POLICY), "no-referrer");
        let mut store = Store::default();
        store.images.insert(sha('a'), PNG.to_vec());
        let image = build_response(&format!("/cid/{}", sha('a')), &store, ANCESTORS);
        assert_eq!(header_of(&image, header::REFERRER_POLICY), "no-referrer");
    }

    #[test]
    fn cid_serves_raster_image_with_sniffed_type() {
        let mut store = Store::default();
        store.images.insert(sha('a'), PNG.to_vec());
        let response = build_response(&format!("/cid/{}", sha('a')), &store, ANCESTORS);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header_of(&response, header::CONTENT_TYPE), "image/png");
        assert_eq!(response.body(), PNG);
    }

    #[test]
    fn cid_rejects_non_image_mime() {
        let mut store = Store::default();
        store
            .images
            .insert(sha('b'), b"<svg onload=\"alert(1)\"></svg>".to_vec());
        store
            .images
            .insert(sha('c'), b"<html><script>1</script>".to_vec());
        for name in [sha('b'), sha('c')] {
            let response = build_response(&format!("/cid/{name}"), &store, ANCESTORS);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{name}");
            assert!(response.body().is_empty());
        }
    }

    #[test]
    fn unknown_path_is_404() {
        let store = store_with_document(false);
        for path in [
            "/",
            "/index.html",
            "/msg/7",
            "/msg/7?k=wrong",
            "/msg/8?k=0123456789abcdef0123456789abcdef",
            "/msg/x?k=0123456789abcdef0123456789abcdef",
            "/msg/7/../../etc/passwd",
            "/cid/../../etc/passwd",
            "/cid/ABC",
            "/etc/passwd",
        ] {
            let response = build_response(path, &store, ANCESTORS);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }

    const ACCOUNT: &str = "33333333-3333-3333-3333-333333333333";

    fn with_photo(pending: bool, bytes: &[u8]) -> Store {
        let mut store = Store::default();
        let account = AccountId(uuid::Uuid::parse_str(ACCOUNT).unwrap());
        store.avatars.insert((account, pending), bytes.to_vec());
        store
    }

    #[test]
    fn an_accounts_photo_is_served_as_a_picture() {
        let store = with_photo(false, PNG);
        let response = build_response(
            &format!("/avatar/{ACCOUNT}?v=0123&k={RUN_KEY}"),
            &store,
            ANCESTORS,
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(response.body(), PNG);
        let pending = build_response(
            &format!("/avatar/{ACCOUNT}/pending?k={RUN_KEY}"),
            &store,
            ANCESTORS,
        );
        assert_eq!(
            pending.status(),
            StatusCode::NOT_FOUND,
            "the saved one is not the pending one"
        );
    }

    #[test]
    fn the_photo_picked_on_a_page_is_served_under_pending() {
        let store = with_photo(true, PNG);
        let response = build_response(
            &format!("/avatar/{ACCOUNT}/pending?v=1&k={RUN_KEY}"),
            &store,
            ANCESTORS,
        );
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[test]
    fn a_photo_is_found_only_by_the_account_ids_written_form() {
        let store = with_photo(false, PNG);
        for path in [
            "/avatar/33333333333333333333333333333333",
            "/avatar/{33333333-3333-3333-3333-333333333333}",
            "/avatar/urn:uuid:33333333-3333-3333-3333-333333333333",
            "/avatar/33333333-3333-3333-3333-333333333333/",
            "/avatar/33333333-3333-3333-3333-333333333333/other",
            "/avatar/../msg/1",
            "/avatar/",
        ] {
            let response = build_response(&format!("{path}?k={RUN_KEY}"), &store, ANCESTORS);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }

    /// Review finding 6: a mail can name `/avatar/<id>`, so the address
    /// alone must serve nothing; only the run's key opens it.
    #[test]
    fn an_avatar_without_the_run_key_is_not_served() {
        for pending in [false, true] {
            let store = with_photo(pending, PNG);
            let which = if pending { "/pending" } else { "" };
            for query in [
                "",
                "?v=0123",
                "?k=",
                "?k=0123456789abcdef0123456789abcdef",
                "?v=0123&k=0123456789abcdef0123456789abcdef",
                // Near misses of the run's key: one character off, cut
                // short, grown, in capitals.
                "?k=fedcba9876543210fedcba9876543211",
                "?k=fedcba9876543210fedcba987654321",
                "?k=fedcba9876543210fedcba98765432100",
                "?k=FEDCBA9876543210FEDCBA9876543210",
            ] {
                let path = format!("/avatar/{ACCOUNT}{which}{query}");
                let response = build_response(&path, &store, ANCESTORS);
                assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
                assert!(response.body().is_empty(), "{path}");
            }
        }
    }

    /// A hostile mail names the account's photo in every form it can; the
    /// sanitiser keeps some of them. Each address it keeps, resolved as the
    /// mail frame resolves it, is served nothing; the same path with the
    /// run's key is (so the paths are real ones).
    #[test]
    fn a_hostile_mail_naming_the_photo_loads_nothing() {
        use alcedo_app::list_density::ListDensity;
        use alcedo_app::mail_document::{DocumentLook, MailBody, prepare_mail_document};
        use alcedo_app::mock_rich::account_photo_probe_mail;
        use alcedo_app::reader_body::CanvasPaint;

        let account = AccountId(uuid::Uuid::parse_str(ACCOUNT).unwrap());
        let mail = account_photo_probe_mail(account);
        let look = DocumentLook {
            paint: CanvasPaint {
                scheme: "light",
                canvas: "#ffffff".into(),
                text: "#1e1e1e".into(),
                link: "#1c71d8".into(),
            },
            density: ListDensity::Comfortable,
            font_px: 14,
        };
        let body = MailBody::new(mail.body.html.clone(), mail.body.text.clone(), &[]);
        let document = prepare_mail_document(&body, false, &look).html;
        let frame = tauri::Url::parse(&format!("{}/msg/1?k={KEY}", mail_origin())).unwrap();
        let kept: Vec<tauri::Url> = document
            .split("src=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .filter(|src| src.contains("avatar"))
            .filter_map(|src| frame.join(&src.replace("&amp;", "&")).ok())
            .filter(|url| url.as_str().starts_with(mail_origin()))
            .collect();
        assert!(
            !kept.is_empty(),
            "the sanitiser keeps a photo address: {document}"
        );

        let mut store = with_photo(false, PNG);
        store.avatars.insert((account, true), PNG.to_vec());
        for url in kept {
            let path = match url.query() {
                Some(query) => format!("{}?{query}", url.path()),
                None => url.path().to_string(),
            };
            let response = build_response(&path, &store, ANCESTORS);
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
            let keyed = format!("{}?k={RUN_KEY}", url.path());
            let response = build_response(&keyed, &store, ANCESTORS);
            assert_eq!(response.status(), StatusCode::OK, "{keyed}");
        }
    }

    #[test]
    fn a_photo_that_is_not_a_picture_is_never_served() {
        let store = with_photo(false, b"<svg onload=alert(1)>");
        let response = build_response(&format!("/avatar/{ACCOUNT}?k={RUN_KEY}"), &store, ANCESTORS);
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
