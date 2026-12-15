use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};

use super::*;

const RED: Rgba<u8> = Rgba([220, 20, 20, 255]);
const BLUE: Rgba<u8> = Rgba([20, 20, 220, 255]);

fn png_of(picture: &RgbaImage) -> Vec<u8> {
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(picture.clone())
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    png
}

fn decoded(png: &[u8]) -> RgbaImage {
    image::load_from_memory_with_format(png, ImageFormat::Png)
        .unwrap()
        .into_rgba8()
}

/// A temp folder the test owns, with `bytes` in `name`.
fn file_with(bytes: &[u8], name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    (dir, path)
}

fn is_reddish(pixel: &Rgba<u8>) -> bool {
    pixel.0[0] > 150 && pixel.0[2] < 100 && pixel.0[3] == 255
}

fn is_bluish(pixel: &Rgba<u8>) -> bool {
    pixel.0[2] > 150 && pixel.0[0] < 100 && pixel.0[3] == 255
}

#[test]
fn a_picture_becomes_a_256_pixel_png_photo() {
    let picture = RgbaImage::from_pixel(640, 480, RED);
    let (_dir, path) = file_with(&png_of(&picture), "me.png");
    let photo = prepare(&path).expect("a photo");
    assert_eq!(alcedo_core::raster_image_mime(&photo), Some("image/png"));
    let photo = decoded(&photo);
    assert_eq!(photo.dimensions(), (256, 256));
    assert!(is_reddish(photo.get_pixel(128, 128)));
}

#[test]
fn the_middle_square_is_kept_and_the_sides_cut_off() {
    // Blue sides, red middle square, on a wide picture.
    let picture = RgbaImage::from_fn(
        300,
        100,
        |x, _| if (100..200).contains(&x) { RED } else { BLUE },
    );
    let photo = decoded(&crop(&png_of(&picture)).unwrap());
    for (x, y) in [(128, 10), (10, 128), (245, 128), (128, 245)] {
        assert!(
            is_reddish(photo.get_pixel(x, y)),
            "{x},{y}: {:?}",
            photo.get_pixel(x, y)
        );
    }
}

#[test]
fn the_corners_are_transparent_and_the_centre_is_not() {
    let photo = decoded(&crop(&png_of(&RgbaImage::from_pixel(50, 50, RED))).unwrap());
    for (x, y) in [(0, 0), (255, 0), (0, 255), (255, 255), (20, 20)] {
        assert_eq!(photo.get_pixel(x, y).0[3], 0, "{x},{y}");
    }
    assert_eq!(photo.get_pixel(128, 128).0[3], 255);
    assert_eq!(
        photo.get_pixel(128, 2).0[3],
        255,
        "the circle reaches the edge"
    );
}

#[test]
fn a_sideways_phone_photo_is_turned_upright() {
    // Stored 40 wide × 20 tall, red on the left; EXIF says "turn 90° right"
    // (orientation 6), so upright it is 20 × 40 with red on top.
    let stored = RgbImage::from_fn(40, 20, |x, _| {
        if x < 20 {
            Rgb([220, 20, 20])
        } else {
            Rgb([20, 20, 220])
        }
    });
    let mut jpeg = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, 95);
    encoder.set_exif_metadata(exif_orientation(6)).unwrap();
    encoder
        .write_image(stored.as_raw(), 40, 20, image::ExtendedColorType::Rgb8)
        .unwrap();

    let upright = decode_upright(&jpeg, ImageFormat::Jpeg).unwrap();
    assert_eq!((upright.width(), upright.height()), (20, 40));
    let upright = upright.into_rgba8();
    assert!(
        is_reddish(upright.get_pixel(10, 5)),
        "{:?}",
        upright.get_pixel(10, 5)
    );
    assert!(
        is_bluish(upright.get_pixel(10, 35)),
        "{:?}",
        upright.get_pixel(10, 35)
    );
}

/// A little-endian TIFF block with one entry: the orientation.
fn exif_orientation(value: u16) -> Vec<u8> {
    let mut exif = b"II*\0".to_vec();
    exif.extend_from_slice(&8u32.to_le_bytes());
    exif.extend_from_slice(&1u16.to_le_bytes());
    exif.extend_from_slice(&0x0112u16.to_le_bytes());
    exif.extend_from_slice(&3u16.to_le_bytes());
    exif.extend_from_slice(&1u32.to_le_bytes());
    exif.extend_from_slice(&value.to_le_bytes());
    exif.extend_from_slice(&[0, 0]);
    exif.extend_from_slice(&0u32.to_le_bytes());
    exif
}

#[test]
fn a_file_over_10_mb_is_refused_before_it_is_decoded() {
    let mut big = png_of(&RgbaImage::from_pixel(4, 4, RED));
    big.resize(usize::try_from(MAX_AVATAR_SOURCE_BYTES).unwrap() + 1, 0);
    let (_dir, path) = file_with(&big, "big.png");
    assert_eq!(prepare(&path), Err(AvatarRefusal::TooLarge));
}

#[test]
fn a_file_that_is_not_a_picture_is_refused_whatever_its_name() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>x()</script></svg>"#;
    let (_dir, path) = file_with(svg, "photo.png");
    assert_eq!(prepare(&path), Err(AvatarRefusal::Unreadable));
    let (_dir, path) = file_with(b"", "empty.png");
    assert_eq!(prepare(&path), Err(AvatarRefusal::Unreadable));
}

#[test]
fn a_picture_type_gnome_does_not_offer_is_refused() {
    let (_dir, path) = file_with(b"BM\0\0\0\0\0\0", "old.bmp");
    assert_eq!(prepare(&path), Err(AvatarRefusal::Unreadable));
}

#[test]
fn a_broken_picture_is_refused() {
    let mut png = png_of(&RgbaImage::from_pixel(8, 8, RED));
    png.truncate(40);
    assert_eq!(crop(&png), Err(AvatarRefusal::Unreadable));
}

#[test]
fn a_small_file_claiming_a_huge_picture_is_refused_before_decoding() {
    // A real PNG header that says 60 000 × 60 000.
    let mut png = png_of(&RgbaImage::from_pixel(1, 1, RED));
    png[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    png[20..24].copy_from_slice(&60_000u32.to_be_bytes());
    let started = std::time::Instant::now();
    assert_eq!(crop(&png), Err(AvatarRefusal::Unreadable));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn a_picture_wider_than_the_limit_is_refused_even_when_small_on_disk() {
    let wide = png_of(&RgbaImage::new(MAX_SIDE + 500, 1));
    assert!(wide.len() < 100_000, "it compresses to almost nothing");
    assert_eq!(crop(&wide), Err(AvatarRefusal::Unreadable));
    let at_limit = png_of(&RgbaImage::new(MAX_SIDE, 1));
    assert!(crop(&at_limit).is_ok(), "the limit itself is allowed");
}

#[test]
fn only_an_absolute_path_to_a_plain_file_is_read() {
    assert_eq!(prepare(Path::new("me.png")), Err(AvatarRefusal::Unreadable));
    assert_eq!(
        prepare(Path::new("/dev/zero")),
        Err(AvatarRefusal::Unreadable)
    );
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(prepare(dir.path()), Err(AvatarRefusal::Unreadable));
    assert_eq!(
        prepare(&dir.path().join("missing.png")),
        Err(AvatarRefusal::Unreadable)
    );
}
