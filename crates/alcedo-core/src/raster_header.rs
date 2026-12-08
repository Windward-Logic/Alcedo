//! Pixel size of a raster image, read from its header without decoding.
//!
//! Attachment previews check the size here before any decoder allocates a
//! frame, so a tiny file that claims a huge image is refused up front. Only
//! formats whose header names the size the decoder allocates from are
//! accepted; animated formats are refused because their frame count is
//! unbounded. To support another format, add a reader to [`raster_image_header`].

/// The sniffed MIME type and pixel size of a still raster image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RasterImageHeader {
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Read the MIME type and size of a still PNG, JPEG, BMP or WebP image.
/// `None` for any other format, an animated WebP, a zero size, or a header
/// too short or malformed to read.
pub fn raster_image_header(bytes: &[u8]) -> Option<RasterImageHeader> {
    let (mime, (width, height)) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image/png", png_size(bytes)?)
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        ("image/jpeg", jpeg_size(bytes)?)
    } else if bytes.starts_with(b"BM") {
        ("image/bmp", bmp_size(bytes)?)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        ("image/webp", webp_size(bytes)?)
    } else {
        return None;
    };
    (width > 0 && height > 0).then_some(RasterImageHeader {
        mime,
        width,
        height,
    })
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 2)?;
    Some(u32::from(u16::from_be_bytes([b[0], b[1]])))
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 2)?;
    Some(u32::from(u16::from_le_bytes([b[0], b[1]])))
}

fn le_u24(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 3)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], 0]))
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// IHDR must be the first chunk.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some((be_u32(bytes, 16)?, be_u32(bytes, 20)?))
}

/// Walk the marker segments to the first start-of-frame. Only segments that
/// libjpeg also skips by their length are stepped over; any other marker
/// fails closed, since libjpeg rescans those byte by byte and could find a
/// different frame header than this walk. A height of zero (defined later by
/// a DNL marker) is refused by the caller's zero check.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut pos = 2;
    loop {
        if *bytes.get(pos)? != 0xFF {
            return None;
        }
        // Any number of 0xFF fill bytes may precede a marker.
        while *bytes.get(pos + 1)? == 0xFF {
            pos += 1;
        }
        let marker = *bytes.get(pos + 1)?;
        let length = usize::try_from(be_u16(bytes, pos + 2)?).ok()?;
        if length < 2 {
            return None;
        }
        if is_jpeg_start_of_frame(marker) {
            // Segment: marker(2) length(2) precision(1) height(2) width(2).
            return Some((be_u16(bytes, pos + 7)?, be_u16(bytes, pos + 5)?));
        }
        if !is_skippable_jpeg_segment(marker) {
            return None;
        }
        pos += 2 + length;
    }
}

/// SOF0–SOF15, minus DHT (C4), JPG (C8) and DAC (CC), which share the range.
fn is_jpeg_start_of_frame(marker: u8) -> bool {
    matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC)
}

/// APPn, COM, DQT, DHT, DAC and DRI: the segments allowed before a frame.
fn is_skippable_jpeg_segment(marker: u8) -> bool {
    matches!(marker, 0xE0..=0xEF | 0xFE | 0xDB | 0xC4 | 0xCC | 0xDD)
}

/// The DIB header follows the 14-byte file header. Its height is negative
/// for top-down bitmaps.
fn bmp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const CORE_HEADER_LEN: u32 = 12;
    let dib_len = le_u32(bytes, 14)?;
    if dib_len == CORE_HEADER_LEN {
        return Some((le_u16(bytes, 18)?, le_u16(bytes, 20)?));
    }
    if dib_len < 16 {
        return None;
    }
    let width = i32::try_from(le_u32(bytes, 18)?).ok()?;
    let height = le_u32(bytes, 22)? as i32;
    if width <= 0 || height == i32::MIN {
        return None;
    }
    Some((width.unsigned_abs(), height.unsigned_abs()))
}

/// The first chunk after `WEBP` is the lossy, lossless or extended header.
fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const ANIMATION_FLAG: u8 = 0x02;
    const VP8X_DATA_LEN: usize = 10;
    match bytes.get(12..16)? {
        b"VP8 " => vp8_size(bytes, 20),
        b"VP8L" => vp8l_size(bytes, 20),
        b"VP8X" => {
            if bytes.get(20)? & ANIMATION_FLAG != 0 {
                return None;
            }
            let canvas = (le_u24(bytes, 24)? + 1, le_u24(bytes, 27)? + 1);
            // The decoder allocates from the frame, so it must match the canvas.
            let frame = webp_frame_size(bytes, 20 + VP8X_DATA_LEN)?;
            (frame == canvas).then_some(canvas)
        }
        _ => None,
    }
}

/// Step over chunks such as ICCP and ALPH to the image bitstream.
fn webp_frame_size(bytes: &[u8], mut pos: usize) -> Option<(u32, u32)> {
    loop {
        let fourcc = bytes.get(pos..pos + 4)?;
        let data_at = pos + 8;
        match fourcc {
            b"VP8 " => return vp8_size(bytes, data_at),
            b"VP8L" => return vp8l_size(bytes, data_at),
            _ => {
                let size = usize::try_from(le_u32(bytes, pos + 4)?).ok()?;
                // Chunks are padded to an even length.
                pos = data_at.checked_add(size)?.checked_add(size & 1)?;
            }
        }
    }
}

/// Frame tag (3 bytes), then the start code 9D 01 2A, then 14-bit sizes.
fn vp8_size(bytes: &[u8], data_at: usize) -> Option<(u32, u32)> {
    if bytes.get(data_at + 3..data_at + 6)? != [0x9D, 0x01, 0x2A] {
        return None;
    }
    Some((
        le_u16(bytes, data_at + 6)? & 0x3FFF,
        le_u16(bytes, data_at + 8)? & 0x3FFF,
    ))
}

/// Signature 0x2F, then 14-bit width-1 and height-1.
fn vp8l_size(bytes: &[u8], data_at: usize) -> Option<(u32, u32)> {
    if *bytes.get(data_at)? != 0x2F {
        return None;
    }
    let bits = le_u32(bytes, data_at + 1)?;
    Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(mime: &'static str, width: u32, height: u32) -> Option<RasterImageHeader> {
        Some(RasterImageHeader {
            mime,
            width,
            height,
        })
    }

    fn png_with_size(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes
    }

    #[test]
    fn reads_the_png_size_from_ihdr() {
        assert_eq!(
            raster_image_header(&png_with_size(16_000, 9_000)),
            header("image/png", 16_000, 9_000)
        );
    }

    #[test]
    fn refuses_a_png_whose_first_chunk_is_not_ihdr() {
        let mut bytes = png_with_size(10, 10);
        bytes[12..16].copy_from_slice(b"tEXt");
        assert_eq!(raster_image_header(&bytes), None);
    }

    #[test]
    fn refuses_a_zero_size() {
        assert_eq!(raster_image_header(&png_with_size(0, 10)), None);
    }

    #[test]
    fn reads_the_jpeg_size_past_app_segments_and_fill_bytes() {
        let mut bytes = vec![0xFF, 0xD8];
        // APP1 with an embedded SOF-looking marker that must be skipped.
        bytes.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x08, 0xFF, 0xC0, 0x00, 0x01, 0x00, 0x01]);
        bytes.extend_from_slice(&[0xFF, 0xFF, 0xC2, 0x00, 0x11, 0x08, 0x02, 0x58, 0x03, 0x20]);
        assert_eq!(raster_image_header(&bytes), header("image/jpeg", 800, 600));
    }

    #[test]
    fn refuses_a_jpeg_that_scans_before_its_frame_header() {
        let bytes = [0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02];
        assert_eq!(raster_image_header(&bytes), None);
    }

    #[test]
    fn refuses_a_jpeg_that_defers_its_height() {
        let bytes = [
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x00, 0x03, 0x20,
        ];
        assert_eq!(raster_image_header(&bytes), None);
    }

    #[test]
    fn refuses_a_jpeg_frame_hidden_behind_a_non_segment_marker() {
        // libjpeg discards FF 00 and rescans byte by byte, so it would find the
        // 16000x16000 frame header that a length-skipping walker steps over.
        let bytes = [
            0xFF, 0xD8, 0xFF, 0x00, 0x00, 0x0B, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x3E, 0x80, 0x3E,
            0x80, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10,
        ];
        assert_eq!(raster_image_header(&bytes), None);
    }

    #[test]
    fn refuses_a_webp_whose_frame_size_differs_from_its_canvas() {
        let mut bytes = webp(b"VP8X", &[0, 0, 0, 0, 0x0F, 0x00, 0x00, 0x0F, 0x00, 0x00]);
        bytes.extend_from_slice(b"VP8 \x0a\x00\x00\x00");
        bytes.extend_from_slice(&[0, 0, 0, 0x9D, 0x01, 0x2A, 0x80, 0x3E, 0x80, 0x3E]);
        assert_eq!(raster_image_header(&bytes), None);
    }

    fn bmp_with_info_header(width: i32, height: i32) -> Vec<u8> {
        let mut bytes = b"BM".to_vec();
        bytes.extend_from_slice(&[0; 12]);
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes
    }

    #[test]
    fn reads_a_top_down_bmp_size() {
        assert_eq!(
            raster_image_header(&bmp_with_info_header(640, -480)),
            header("image/bmp", 640, 480)
        );
    }

    #[test]
    fn refuses_a_bmp_with_a_negative_width() {
        assert_eq!(raster_image_header(&bmp_with_info_header(-640, 480)), None);
    }

    #[test]
    fn refuses_markup_behind_a_two_byte_bmp_prefix() {
        assert_eq!(raster_image_header(b"BM<svg width='8'/>"), None);
    }

    fn webp(chunk: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
        bytes.extend_from_slice(chunk);
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(payload);
        bytes
    }

    #[test]
    fn reads_lossy_lossless_and_extended_webp_sizes() {
        let lossy = webp(
            b"VP8 ",
            &[0, 0, 0, 0x9D, 0x01, 0x2A, 0x20, 0x03, 0x58, 0x02],
        );
        assert_eq!(raster_image_header(&lossy), header("image/webp", 800, 600));

        // 14-bit width-1 = 799, height-1 = 599.
        let bits: u32 = 799 | (599 << 14);
        let mut lossless = vec![0x2F];
        lossless.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(
            raster_image_header(&webp(b"VP8L", &lossless)),
            header("image/webp", 800, 600)
        );

        let mut extended = webp(b"VP8X", &[0, 0, 0, 0, 0x1F, 0x03, 0x00, 0x57, 0x02, 0x00]);
        // An ALPH chunk (odd length, so padded) before the matching VP8 frame.
        extended.extend_from_slice(b"ALPH\x03\x00\x00\x00\x00\x00\x00\x00");
        extended.extend_from_slice(b"VP8 \x0a\x00\x00\x00");
        extended.extend_from_slice(&[0, 0, 0, 0x9D, 0x01, 0x2A, 0x20, 0x03, 0x58, 0x02]);
        assert_eq!(
            raster_image_header(&extended),
            header("image/webp", 800, 600)
        );
    }

    #[test]
    fn refuses_an_animated_webp() {
        let animated = webp(
            b"VP8X",
            &[0x02, 0, 0, 0, 0x1F, 0x03, 0x00, 0x57, 0x02, 0x00],
        );
        assert_eq!(raster_image_header(&animated), None);
    }

    #[test]
    fn refuses_formats_without_a_trusted_size() {
        for bytes in [
            &b"GIF89a\x10\x00\x10\x00"[..],
            &[0x00, 0x00, 0x01, 0x00, 0x01, 0x00][..],
            &[0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00][..],
            &b"%PDF-1.7"[..],
        ] {
            assert_eq!(raster_image_header(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn refuses_truncated_headers() {
        let png = png_with_size(10, 10);
        assert_eq!(raster_image_header(&png[..20]), None);
        assert_eq!(raster_image_header(&[0xFF, 0xD8, 0xFF]), None);
    }
}
