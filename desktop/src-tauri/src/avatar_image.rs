//! A picked picture made into an account chip's photo, as GNOME's
//! `crop_avatar_image` does with GdkPixbuf: read under the attachments' path
//! rules (at most 10 MB), kept only if its first bytes say it is a picture,
//! decoded with size limits, turned upright by its EXIF orientation, cut to
//! the square in its middle, scaled to 256 × 256, cropped to a circle and
//! written as PNG. The rule's numbers live in `alcedo_app::avatar_rules`.
//!
//! Blocks: the bridge runs it on a blocking thread.

use std::io::Cursor;
use std::path::Path;

use alcedo_app::attachment_reader::{ReadFailure, read_picked_file};
use alcedo_app::avatar_rules::{
    AVATAR_IMAGE_SIZE, AvatarRefusal, MAX_AVATAR_SOURCE_BYTES, centre_square, is_outside_circle,
};
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

/// Largest width or height decoded. A small file can claim a huge picture;
/// this stops the decoder before it asks for the memory.
const MAX_SIDE: u32 = 12_000;
/// Most memory one decode may take (a 12 000 × 12 000 picture is 576 MB as
/// RGBA, so the side alone is not enough).
const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;

/// The photo made from the picture at `path`, as PNG bytes.
pub fn prepare(path: &Path) -> Result<Vec<u8>, AvatarRefusal> {
    let bytes =
        read_picked_file(path, MAX_AVATAR_SOURCE_BYTES).map_err(|failure| match failure {
            ReadFailure::TooLarge => AvatarRefusal::TooLarge,
            ReadFailure::Unreadable => AvatarRefusal::Unreadable,
        })?;
    crop(&bytes)
}

/// The photo made from a picture's bytes.
fn crop(bytes: &[u8]) -> Result<Vec<u8>, AvatarRefusal> {
    let format = picture_format(bytes).ok_or(AvatarRefusal::Unreadable)?;
    let picture = decode_upright(bytes, format)?;
    let square =
        centre_square(picture.width(), picture.height()).ok_or(AvatarRefusal::CannotCrop)?;
    let cut = picture.crop_imm(square.x, square.y, square.side, square.side);
    let mut photo = cut
        .resize_exact(AVATAR_IMAGE_SIZE, AVATAR_IMAGE_SIZE, FilterType::Triangle)
        .into_rgba8();
    let (width, height) = photo.dimensions();
    for (x, y, pixel) in photo.enumerate_pixels_mut() {
        if is_outside_circle(x, y, width, height) {
            pixel.0[3] = 0;
        }
    }
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(photo)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|_| AvatarRefusal::CannotSave)?;
    Ok(png)
}

/// The four picture types GNOME's photo dialog offers, told by the first
/// bytes (core's sniff), never by the file's name.
fn picture_format(bytes: &[u8]) -> Option<ImageFormat> {
    match alcedo_core::raster_image_mime(bytes)? {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" => Some(ImageFormat::Jpeg),
        "image/gif" => Some(ImageFormat::Gif),
        "image/webp" => Some(ImageFormat::WebP),
        _ => None,
    }
}

fn decode_upright(bytes: &[u8], format: ImageFormat) -> Result<DynamicImage, AvatarRefusal> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| AvatarRefusal::Unreadable)?;
    // GNOME's `apply_embedded_orientation`: a phone's sideways JPEG upright.
    let orientation = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| AvatarRefusal::Unreadable)?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    Ok(picture)
}

#[cfg(test)]
mod tests;
