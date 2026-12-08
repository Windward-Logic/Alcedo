//! Square previews for image attachments on reader cards.
//!
//! Attachment bytes come from strangers. A preview is decoded only when the
//! file's header names a still PNG, JPEG, BMP or WebP image within a
//! file-size, pixel-count and side-length cap, so markup parsers never see
//! the bytes and decompression bombs are refused before any decoder runs.
//! The decoder is pinned to the sniffed format and runs on a worker thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use alcedo_core::byte_lru::{ByteLru, ByteWeight};
use alcedo_core::{RasterImageHeader, raster_image_header};
use alcedo_widgets::CidCache;
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::gdk_pixbuf::{self, InterpType, prelude::PixbufLoaderExt};
use relm4::gtk::glib;
use relm4::gtk::prelude::*;

/// Logical size of the card tile the preview fills.
pub(crate) const THUMBNAIL_EDGE: i32 = 32;
/// Decode at 2x so the preview stays sharp on HiDPI screens.
const DECODE_EDGE: i32 = THUMBNAIL_EDGE * 2;
const MAX_SOURCE_BYTES: usize = 32 * 1024 * 1024;
const MAX_SOURCE_PIXELS: u64 = 64_000_000;
/// Caps very thin images, which pass the pixel cap but still decode to a
/// wide frame before cropping.
const MAX_SOURCE_SIDE: u32 = 16_384;
/// About 250 previews at 64x64 RGBA.
const CACHE_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Square 8-bit RGB(A) pixels with tightly packed rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ThumbnailPixels {
    pub edge: i32,
    pub has_alpha: bool,
    pub rowstride: usize,
    pub data: Vec<u8>,
}

/// A decode result, failures included, so a broken image is not retried on
/// every redraw of the card row.
#[derive(Clone)]
struct CachedThumbnail(Option<ThumbnailPixels>);

impl ByteWeight for CachedThumbnail {
    fn byte_weight(&self) -> usize {
        const ENTRY_OVERHEAD: usize = 64;
        ENTRY_OVERHEAD + self.0.as_ref().map_or(0, |pixels| pixels.data.len())
    }
}

thread_local! {
    // GTK-thread only. Both maps are keyed by `thumbnail_key`, so bytes that
    // are replaced after a partial download get a fresh decode.
    static CACHE: RefCell<ByteLru<String, CachedThumbnail>> =
        RefCell::new(ByteLru::new(CACHE_MAX_BYTES));
    // Tiles waiting on a decode that is already running.
    static IN_FLIGHT: RefCell<HashMap<String, Vec<glib::WeakRef<gtk::Image>>>> =
        RefCell::new(HashMap::new());
}

fn thumbnail_key(sha256: &str, byte_len: usize) -> String {
    format!("{sha256}/{byte_len}")
}

/// Decode `bytes` into an `edge`-pixel square, centre-cropped. `None` for
/// anything that is not a decodable raster image within the limits.
pub(crate) fn decode_square_thumbnail(bytes: &[u8], edge: i32) -> Option<ThumbnailPixels> {
    decode_square_thumbnail_within(bytes, edge, MAX_SOURCE_PIXELS)
}

fn decode_square_thumbnail_within(
    bytes: &[u8],
    edge: i32,
    max_source_pixels: u64,
) -> Option<ThumbnailPixels> {
    if edge <= 0 {
        return None;
    }
    let header = previewable_header(bytes, max_source_pixels)?;
    let pixbuf = load_scaled(bytes, header.mime, edge, max_source_pixels)?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    centre_square(&pixbuf, edge)
}

/// The header of a file small enough, and an image small enough, to preview.
fn previewable_header(bytes: &[u8], max_source_pixels: u64) -> Option<RasterImageHeader> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let header = raster_image_header(bytes)?;
    let fits = header.width <= MAX_SOURCE_SIDE
        && header.height <= MAX_SOURCE_SIDE
        && u64::from(header.width) * u64::from(header.height) <= max_source_pixels;
    fits.then_some(header)
}

/// A loader for exactly `mime`, so content sniffing cannot hand the bytes to
/// another installed loader (SVG, WMF, …).
fn raster_loader(mime: &str) -> Option<gdk_pixbuf::PixbufLoader> {
    gdk_pixbuf::PixbufLoader::with_mime_type(mime).ok()
}

/// Decode with the short side shrunk to `edge` where the decoder supports it.
/// The size check here backs up the header check in case the two disagree.
fn load_scaled(
    bytes: &[u8],
    mime: &str,
    edge: i32,
    max_source_pixels: u64,
) -> Option<gdk_pixbuf::Pixbuf> {
    let loader = raster_loader(mime)?;
    let too_large = Rc::new(Cell::new(false));
    {
        let too_large = too_large.clone();
        loader.connect_size_prepared(move |loader, width, height| {
            let pixels = u64::try_from(i64::from(width) * i64::from(height)).unwrap_or(0);
            if width <= 0 || height <= 0 || pixels > max_source_pixels {
                too_large.set(true);
                loader.set_size(1, 1);
                return;
            }
            let short = width.min(height);
            if short > edge {
                let scale = f64::from(edge) / f64::from(short);
                let scaled = |side: i32| ((f64::from(side) * scale).round() as i32).max(edge);
                loader.set_size(scaled(width), scaled(height));
            }
        });
    }
    let written = loader.write(bytes);
    let closed = loader.close();
    if too_large.get() || written.is_err() || closed.is_err() {
        return None;
    }
    loader.pixbuf()
}

fn centre_square(pixbuf: &gdk_pixbuf::Pixbuf, edge: i32) -> Option<ThumbnailPixels> {
    let (width, height) = (pixbuf.width(), pixbuf.height());
    let short = width.min(height);
    if short <= 0 {
        return None;
    }
    let (x, y) = ((width - short) / 2, (height - short) / 2);
    if short == edge {
        return pack_square(pixbuf, x, y, edge);
    }
    let scaled =
        pixbuf
            .new_subpixbuf(x, y, short, short)
            .scale_simple(edge, edge, InterpType::Bilinear)?;
    pack_square(&scaled, 0, 0, edge)
}

/// Copy the `edge` square at (`x`, `y`) into rows with no padding. A
/// sub-pixbuf or its copy keeps the parent's wider rowstride.
fn pack_square(pixbuf: &gdk_pixbuf::Pixbuf, x: i32, y: i32, edge: i32) -> Option<ThumbnailPixels> {
    let has_alpha = pixbuf.has_alpha();
    let channels = if has_alpha { 4 } else { 3 };
    let is_rgb8 = pixbuf.colorspace() == gdk_pixbuf::Colorspace::Rgb
        && pixbuf.bits_per_sample() == 8
        && pixbuf.n_channels() == channels;
    if !is_rgb8 || x < 0 || y < 0 || x + edge > pixbuf.width() || y + edge > pixbuf.height() {
        return None;
    }
    let channels = usize::try_from(channels).ok()?;
    let (x, y, edge_px) = (
        usize::try_from(x).ok()?,
        usize::try_from(y).ok()?,
        usize::try_from(edge).ok()?,
    );
    let src_rowstride = usize::try_from(pixbuf.rowstride()).ok()?;
    let row_len = edge_px * channels;
    let src = pixbuf.read_pixel_bytes();
    let mut data = Vec::with_capacity(row_len * edge_px);
    for row in y..y + edge_px {
        let start = row * src_rowstride + x * channels;
        data.extend_from_slice(src.get(start..start + row_len)?);
    }
    Some(ThumbnailPixels {
        edge,
        has_alpha,
        rowstride: row_len,
        data,
    })
}

fn texture_from(pixels: &ThumbnailPixels) -> gdk::Texture {
    let format = if pixels.has_alpha {
        gdk::MemoryFormat::R8g8b8a8
    } else {
        gdk::MemoryFormat::R8g8b8
    };
    gdk::MemoryTexture::new(
        pixels.edge,
        pixels.edge,
        format,
        &glib::Bytes::from(&pixels.data),
        pixels.rowstride,
    )
    .upcast()
}

fn apply_thumbnail(tile: &gtk::Image, pixels: &ThumbnailPixels) {
    tile.set_paintable(Some(&texture_from(pixels)));
    tile.set_pixel_size(THUMBNAIL_EDGE);
    tile.set_overflow(gtk::Overflow::Hidden);
    tile.add_css_class("alcedo-attachment-tile-thumb");
}

/// What `show_thumbnail` should do for a tile, decided on the GTK thread.
enum Lookup {
    Done,
    Decode {
        key: String,
        bytes: Vec<u8>,
        mime: String,
    },
}

/// Answer from the cache or join a running decode. The bytes are cloned only
/// when a new decode is needed and the header passes the limits.
fn lookup_or_join(tile: &gtk::Image, sha256: &str, cid_cache: &CidCache) -> Lookup {
    let cid_cache = cid_cache.borrow();
    let Some((bytes, mime)) = cid_cache.get(sha256) else {
        return Lookup::Done;
    };
    let key = thumbnail_key(sha256, bytes.len());
    if let Some(CachedThumbnail(result)) = CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        if let Some(pixels) = result {
            apply_thumbnail(tile, &pixels);
        }
        return Lookup::Done;
    }
    let joined = IN_FLIGHT.with(|in_flight| {
        in_flight
            .borrow_mut()
            .get_mut(&key)
            .map(|waiters| waiters.push(tile.downgrade()))
            .is_some()
    });
    if joined {
        return Lookup::Done;
    }
    if previewable_header(bytes, MAX_SOURCE_PIXELS).is_none() {
        CACHE.with(|cache| cache.borrow_mut().insert(key, CachedThumbnail(None)));
        return Lookup::Done;
    }
    Lookup::Decode {
        key,
        bytes: bytes.clone(),
        mime: mime.clone(),
    }
}

/// Replace `tile`'s file-type glyph with a preview of the attachment whose
/// bytes are in `cid_cache` under `sha256`. The glyph stays when the bytes
/// are missing or do not decode.
pub(crate) fn show_thumbnail(tile: &gtk::Image, sha256: &str, cid_cache: &CidCache) {
    let Lookup::Decode { key, bytes, mime } = lookup_or_join(tile, sha256, cid_cache) else {
        return;
    };
    IN_FLIGHT.with(|in_flight| {
        in_flight
            .borrow_mut()
            .insert(key.clone(), vec![tile.downgrade()])
    });
    let sha256 = sha256.to_string();
    glib::spawn_future_local(async move {
        let worker_sha256 = sha256.clone();
        let outcome = crate::blocking_io::run(move || {
            let result = decode_square_thumbnail(&bytes, DECODE_EDGE);
            // A failure only sticks when the bytes are the whole file.
            let failure_is_final = result.is_none()
                && crate::attachment_save::verify_attachment_bytes(&worker_sha256, &mime, &bytes)
                    .is_ok();
            (result, failure_is_final)
        })
        .await;
        finish_decode(key, &sha256, outcome);
    });
}

/// Cache the result and paint every tile still waiting. `outcome` is `None`
/// when the worker panicked: nothing is cached, so the next redraw retries.
fn finish_decode(key: String, sha256: &str, outcome: Option<(Option<ThumbnailPixels>, bool)>) {
    let waiters = IN_FLIGHT
        .with(|in_flight| in_flight.borrow_mut().remove(&key))
        .unwrap_or_default();
    let Some((result, failure_is_final)) = outcome else {
        return;
    };
    if result.is_none() {
        tracing::debug!(sha256 = %sha256, failure_is_final, "attachment thumbnail not decodable");
    }
    if result.is_some() || failure_is_final {
        CACHE.with(|cache| {
            cache
                .borrow_mut()
                .insert(key, CachedThumbnail(result.clone()))
        });
    }
    let Some(pixels) = result else {
        return;
    };
    for tile in waiters.iter().filter_map(glib::WeakRef::upgrade) {
        apply_thumbnail(&tile, &pixels);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(width: i32, height: i32, colour: u32) -> gdk_pixbuf::Pixbuf {
        let pixbuf =
            gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, width, height).unwrap();
        pixbuf.fill(colour);
        pixbuf
    }

    fn png(width: i32, height: i32) -> Vec<u8> {
        rgba(width, height, 0x3366_99ff)
            .save_to_bufferv("png", &[])
            .unwrap()
    }

    fn pixel(thumb: &ThumbnailPixels, row: usize, col: usize) -> &[u8] {
        let channels = if thumb.has_alpha { 4 } else { 3 };
        let start = row * thumb.rowstride + col * channels;
        &thumb.data[start..start + channels]
    }

    #[test]
    fn landscape_image_becomes_a_tightly_packed_square() {
        for (width, height) in [(192, 64), (300, 100)] {
            let thumb = decode_square_thumbnail(&png(width, height), 64).expect("thumbnail");
            assert_eq!(thumb.edge, 64);
            assert_eq!(thumb.rowstride, 64 * 4, "{width}x{height}");
            assert_eq!(thumb.data.len(), 64 * 64 * 4, "{width}x{height}");
        }
    }

    #[test]
    fn tiny_image_is_scaled_up_to_fill_the_tile() {
        let thumb = decode_square_thumbnail(&png(10, 10), 64).expect("thumbnail");
        assert_eq!(thumb.edge, 64);
        assert_eq!(thumb.data.len(), 64 * 64 * 4);
    }

    #[test]
    fn pixels_keep_the_source_colour() {
        let thumb = decode_square_thumbnail(&png(80, 120), 64).expect("thumbnail");
        assert!(thumb.has_alpha);
        assert_eq!(pixel(&thumb, 0, 0), &[0x33, 0x66, 0x99, 0xff]);
    }

    #[test]
    fn keeps_the_centre_of_a_wide_image() {
        // Red | green | blue bands: only the green middle band survives the crop.
        let pixbuf = rgba(192, 64, 0xff00_00ff);
        pixbuf.new_subpixbuf(64, 0, 64, 64).fill(0x00ff_00ff);
        pixbuf.new_subpixbuf(128, 0, 64, 64).fill(0x0000_ffff);
        let bytes = pixbuf.save_to_bufferv("png", &[]).unwrap();
        let thumb = decode_square_thumbnail(&bytes, 64).expect("thumbnail");
        for (row, col) in [(0, 0), (0, 63), (63, 0), (63, 63), (32, 32)] {
            assert_eq!(
                pixel(&thumb, row, col),
                &[0, 0xff, 0, 0xff],
                "({row}, {col})"
            );
        }
    }

    #[test]
    fn rgb_image_packs_three_bytes_per_pixel_and_makes_a_texture() {
        let pixbuf =
            gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, 90, 30).unwrap();
        pixbuf.fill(0x3366_99ff);
        let bytes = pixbuf.save_to_bufferv("png", &[]).unwrap();
        // 30 * 3 = 90 bytes a row: not a multiple of 4, so no padding may sneak in.
        let thumb = decode_square_thumbnail(&bytes, 30).expect("thumbnail");
        assert!(!thumb.has_alpha);
        assert_eq!(thumb.rowstride, 90);
        assert_eq!(thumb.data.len(), 90 * 30);
        assert_eq!(pixel(&thumb, 29, 29), &[0x33, 0x66, 0x99]);
        let texture = texture_from(&thumb);
        assert_eq!((texture.width(), texture.height()), (30, 30));
    }

    /// A JPEG of a red left half and a blue right half, tagged EXIF
    /// orientation 6 (display rotated 90 degrees clockwise).
    fn jpeg_rotated_clockwise() -> Vec<u8> {
        let pixbuf =
            gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, 128, 64).unwrap();
        pixbuf.fill(0xff00_00ff);
        pixbuf.new_subpixbuf(64, 0, 64, 64).fill(0x0000_ffff);
        let jpeg = pixbuf
            .save_to_bufferv("jpeg", &[("quality", "95")])
            .unwrap();
        let mut exif = b"Exif\0\0MM\x00\x2A\x00\x00\x00\x08\x00\x01".to_vec();
        exif.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
        let len = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
        [&jpeg[..2], &[0xFF, 0xE1, len[0], len[1]], &exif, &jpeg[2..]].concat()
    }

    #[test]
    fn follows_the_exif_orientation() {
        let thumb = decode_square_thumbnail(&jpeg_rotated_clockwise(), 64).expect("thumbnail");
        // Rotated, the red half is on top and the blue half below.
        let (top, bottom) = (pixel(&thumb, 5, 5), pixel(&thumb, 58, 5));
        assert!(top[0] > 200 && top[2] < 60, "top {top:?}");
        assert!(bottom[2] > 200 && bottom[0] < 60, "bottom {bottom:?}");
    }

    #[test]
    fn rejects_bytes_that_are_not_a_previewable_image() {
        assert_eq!(decode_square_thumbnail(b"%PDF-1.7 ...", 64), None);
        assert_eq!(
            decode_square_thumbnail(b"<svg xmlns='http://www.w3.org/2000/svg'/>", 64),
            None
        );
        // ICO directory sizes do not bound an embedded PNG, so ICO keeps the glyph.
        let ico = rgba(8, 8, 0xff00_00ff).save_to_bufferv("ico", &[]).unwrap();
        assert_eq!(decode_square_thumbnail(&ico, 64), None);
    }

    #[test]
    fn rejects_a_truncated_image() {
        let mut bytes = png(40, 40);
        bytes.truncate(24);
        assert_eq!(decode_square_thumbnail(&bytes, 64), None);
    }

    #[test]
    fn rejects_svg_hidden_behind_a_raster_prefix() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/></svg>"#;
        for prefix in [&b"BM"[..], &b"\x00\x00\x01\x00"[..], &b"\xFF\x0A"[..]] {
            let bytes = [prefix, &svg[..]].concat();
            assert_eq!(decode_square_thumbnail(&bytes, 64), None, "{prefix:?}");
        }
    }

    #[test]
    fn loader_stays_on_the_sniffed_format_whatever_the_bytes_say() {
        let loader = raster_loader("image/bmp").expect("bmp loader");
        let _ = loader.write(br#"BM<svg xmlns="http://www.w3.org/2000/svg"/>"#);
        let _ = loader.close();
        let format = loader.format().and_then(|format| format.name());
        assert_eq!(format.as_deref(), Some("bmp"));
    }

    #[test]
    fn rejects_images_over_the_pixel_limit() {
        assert_eq!(decode_square_thumbnail_within(&png(20, 20), 64, 100), None);
        assert!(decode_square_thumbnail_within(&png(20, 20), 64, 400).is_some());
    }

    #[test]
    fn rejects_images_over_the_side_limit() {
        let side = i32::try_from(MAX_SOURCE_SIDE).unwrap();
        assert_eq!(decode_square_thumbnail(&png(side + 1, 1), 64), None);
        assert!(decode_square_thumbnail(&png(side, 1), 64).is_some());
    }

    #[test]
    fn header_size_matches_what_the_decoder_produces() {
        let pixbuf =
            gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, 37, 21).unwrap();
        pixbuf.fill(0x3366_99ff);
        for format in ["png", "jpeg", "bmp"] {
            let bytes = pixbuf.save_to_bufferv(format, &[]).unwrap();
            let header = raster_image_header(&bytes).expect(format);
            let decoded = raster_loader(header.mime)
                .and_then(|loader| {
                    loader.write(&bytes).ok()?;
                    loader.close().ok()?;
                    loader.pixbuf()
                })
                .expect(format);
            assert_eq!(
                (header.width, header.height),
                (decoded.width() as u32, decoded.height() as u32),
                "{format}"
            );
        }
    }

    fn finish_with(outcome: Option<(Option<ThumbnailPixels>, bool)>) -> Option<CachedThumbnail> {
        let key = thumbnail_key("abc", 10);
        IN_FLIGHT.with(|in_flight| in_flight.borrow_mut().insert(key.clone(), Vec::new()));
        finish_decode(key.clone(), "abc", outcome);
        assert!(
            IN_FLIGHT.with(|in_flight| !in_flight.borrow().contains_key(&key)),
            "in-flight entry left behind"
        );
        CACHE.with(|cache| cache.borrow_mut().remove(&key))
    }

    #[test]
    fn a_worker_panic_is_not_cached() {
        assert!(finish_with(None).is_none());
    }

    #[test]
    fn a_failure_on_incomplete_bytes_is_not_cached() {
        assert!(finish_with(Some((None, false))).is_none());
    }

    #[test]
    fn a_failure_on_the_whole_file_is_cached() {
        let cached = finish_with(Some((None, true))).expect("cached");
        assert!(cached.0.is_none());
    }

    #[test]
    fn a_decoded_preview_is_cached() {
        let pixels = decode_square_thumbnail(&png(8, 8), 8).expect("thumbnail");
        let cached = finish_with(Some((Some(pixels.clone()), false))).expect("cached");
        assert_eq!(cached.0, Some(pixels));
    }

    #[test]
    fn replaced_bytes_get_a_fresh_cache_key() {
        assert_ne!(thumbnail_key("abc", 10), thumbnail_key("abc", 11));
    }

    #[test]
    fn rejects_files_over_the_byte_limit() {
        let mut bytes = png(8, 8);
        assert!(previewable_header(&bytes, MAX_SOURCE_PIXELS).is_some());
        bytes.resize(MAX_SOURCE_BYTES + 1, 0);
        assert_eq!(previewable_header(&bytes, MAX_SOURCE_PIXELS), None);
    }
}
