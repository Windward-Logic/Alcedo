//! Size-bounded caches of what the `alcedo-mail` protocol serves: prepared
//! mail documents and inline images. Owned by the bridge task only. Chip
//! photos are not cached here: [`Served`] reads them from the state.

use alcedo_app::avatar_key::AvatarKey;
use alcedo_app::mail_document::PreparedDocument;
use alcedo_app::state::AppState;
use alcedo_core::byte_lru::{ByteLru, ByteWeight};
use alcedo_core::{AccountId, CidInline, MessageId};

use crate::protocol::ResourceStore;

/// Prepared documents: a few dozen mails, often with large newsletter HTML.
const DOCUMENT_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

/// Inline images; the same budget as the GNOME reader's CID cache.
const INLINE_IMAGE_CACHE_MAX_BYTES: usize = 256 * 1024 * 1024;

/// `PreparedDocument` lives in `alcedo-app`, `ByteWeight` in `alcedo-core`;
/// this wrapper lets the cache weigh it.
struct CachedDocument(PreparedDocument);

impl ByteWeight for CachedDocument {
    fn byte_weight(&self) -> usize {
        self.0.html.len()
    }
}

pub struct ResourceCache {
    documents: ByteLru<(MessageId, String), CachedDocument>,
    inline_images: ByteLru<String, Vec<u8>>,
    /// The last Markdown preview only: one composer shows one at a time.
    preview: Option<(u32, String, PreparedDocument)>,
}

impl Default for ResourceCache {
    fn default() -> Self {
        Self::with_limits(DOCUMENT_CACHE_MAX_BYTES, INLINE_IMAGE_CACHE_MAX_BYTES)
    }
}

impl ResourceCache {
    pub fn with_limits(document_bytes: usize, image_bytes: usize) -> Self {
        Self {
            documents: ByteLru::new(document_bytes),
            inline_images: ByteLru::new(image_bytes),
            preview: None,
        }
    }

    pub fn store_document(&mut self, message: MessageId, key: String, document: PreparedDocument) {
        self.documents
            .insert((message, key), CachedDocument(document));
    }

    /// Keep `document` as the preview, in place of the one before.
    pub fn store_preview(&mut self, composer: u32, key: String, document: PreparedDocument) {
        self.preview = Some((composer, key, document));
    }

    /// Keep the images whose bytes are a raster image; drop the rest (their
    /// `cid:` references then show nothing, as in the GNOME reader). Returns
    /// how many were dropped.
    pub fn store_inline_images(&mut self, images: Vec<CidInline>) -> usize {
        let mut dropped = 0;
        for image in images {
            if alcedo_core::raster_image_mime(&image.bytes).is_some() {
                self.inline_images.insert(image.sha256, image.bytes);
            } else {
                dropped += 1;
            }
        }
        dropped
    }
}

/// What the protocol serves: the caches, and the accounts' photos as the
/// state holds them.
pub struct Served<'a> {
    pub cache: &'a ResourceCache,
    pub state: &'a AppState,
}

impl ResourceStore for Served<'_> {
    fn document(&self, message: MessageId, key: &str) -> Option<&PreparedDocument> {
        self.cache.document(message, key)
    }

    fn inline_image(&self, sha256: &str) -> Option<&[u8]> {
        self.cache.inline_image(sha256)
    }

    fn preview(&self, composer: u32, key: &str) -> Option<&PreparedDocument> {
        self.cache.preview(composer, key)
    }

    fn avatar(&self, account: AccountId, pending: bool) -> Option<&[u8]> {
        self.state.avatar_image(account, pending)
    }

    fn avatar_key(&self) -> &AvatarKey {
        self.state.avatar_key()
    }

    fn raw_sources(&self, message: MessageId) -> Vec<(&str, &[u8])> {
        self.state.raw_sources(message)
    }

    fn extension_document(&self, extension: &str, id: &str) -> Option<(&str, &str)> {
        self.state.extension_document(extension, id)
    }
}

impl ResourceCache {
    fn document(&self, message: MessageId, key: &str) -> Option<&PreparedDocument> {
        self.documents
            .get(&(message, key.to_string()))
            .map(|cached| &cached.0)
    }

    fn inline_image(&self, sha256: &str) -> Option<&[u8]> {
        self.inline_images.get(sha256).map(Vec::as_slice)
    }

    fn preview(&self, composer: u32, key: &str) -> Option<&PreparedDocument> {
        self.preview
            .as_ref()
            .filter(|(id, kept, _)| *id == composer && kept == key)
            .map(|(_, _, document)| document)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(sha: &str, bytes: &[u8]) -> CidInline {
        CidInline {
            sha256: sha.to_string(),
            mime: "image/png".to_string(),
            bytes: bytes.to_vec(),
            cid: None,
        }
    }

    #[test]
    fn non_raster_inline_images_are_not_kept() {
        let mut cache = ResourceCache::default();
        let dropped = cache.store_inline_images(vec![
            image("png", b"\x89PNG\r\n\x1a\nrest"),
            image("svg", b"<svg onload='x'/>"),
        ]);
        assert_eq!(dropped, 1);
        assert!(cache.inline_image("png").is_some());
        assert!(cache.inline_image("svg").is_none());
    }

    #[test]
    fn documents_over_budget_evict_the_oldest() {
        let mut cache = ResourceCache::with_limits(10, 10);
        let doc = |html: &str| PreparedDocument {
            html: html.to_string(),
            allows_remote_images: false,
        };
        cache.store_document(MessageId(1), "a".into(), doc("123456"));
        cache.store_document(MessageId(2), "b".into(), doc("123456"));
        assert!(cache.document(MessageId(1), "a").is_none());
        assert!(cache.document(MessageId(2), "b").is_some());
    }

    #[test]
    fn a_new_preview_takes_the_place_of_the_last() {
        let mut cache = ResourceCache::default();
        let document = |html: &str| PreparedDocument {
            html: html.into(),
            allows_remote_images: false,
        };
        cache.store_preview(1, "a".into(), document("<p>one</p>"));
        cache.store_preview(1, "b".into(), document("<p>two</p>"));
        assert!(cache.preview(1, "a").is_none());
        assert_eq!(cache.preview(1, "b").unwrap().html, "<p>two</p>");
        assert!(cache.preview(2, "b").is_none(), "another composer's key");
    }
}
