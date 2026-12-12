//! Account chip appearance (initials, background color, cropped photo).

use alcedo_i18n::trs;
use std::f64::consts::TAU;
use std::io::Cursor;

use alcedo_core::{Account, DEFAULT_ACCENT_COLOR, avatar_chip_words, sanitize_accent_color};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk::cairo;
use relm4::gtk::gdk;
use relm4::gtk::gdk_pixbuf;
use relm4::gtk::glib;

use alcedo_app::avatar_rules::{
    AVATAR_IMAGE_SIZE, MAX_AVATAR_SOURCE_BYTES, centre_square, is_outside_circle,
};

const COLOR_TEXTURE_SIZE: i32 = 128;

/// Apply initials, background color, and optional photo to an account chip.
pub fn apply_account_chip(chip: &adw::Avatar, account: &Account) {
    apply_account_chip_appearance(
        chip,
        &account.avatar_chip(),
        &account.accent_color,
        &account.avatar_image,
    );
}

pub fn apply_account_chip_appearance(
    chip: &adw::Avatar,
    initials: &str,
    accent: &str,
    image: &[u8],
) {
    let words = avatar_chip_words(initials);
    chip.set_text(Some(&words));
    chip.set_show_initials(true);
    if let Some(texture) = texture_from_png(image) {
        chip.set_custom_image(Some(&texture));
        return;
    }
    if let Some(texture) = color_chip_texture(accent, initials) {
        chip.set_custom_image(Some(&texture));
    } else {
        chip.set_custom_image(None::<&gdk::Paintable>);
    }
}

pub fn rgba_from_hex(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(sanitize_accent_color(hex))
        .unwrap_or_else(|_| gdk::RGBA::parse(DEFAULT_ACCENT_COLOR).unwrap_or(gdk::RGBA::BLUE))
}

pub fn hex_from_rgba(rgba: &gdk::RGBA) -> String {
    sanitize_accent_color(&format!(
        "#{:02x}{:02x}{:02x}",
        (rgba.red().clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.green().clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.blue().clamp(0.0, 1.0) * 255.0).round() as u8,
    ))
}

/// Center-crop to a square, scale, and clip to a circle for `AdwAvatar`.
pub fn crop_avatar_image(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    if bytes.is_empty() {
        return Err(trs!("Could not read image"));
    }
    if bytes.len() as u64 > MAX_AVATAR_SOURCE_BYTES {
        return Err(trs!("Image is too large (max 10 MB)"));
    }
    let pixbuf = gdk_pixbuf::Pixbuf::from_read(Cursor::new(bytes.to_vec()))
        .map_err(|_| "Could not read image")?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let (Ok(width), Ok(height)) = (
        u32::try_from(pixbuf.width()),
        u32::try_from(pixbuf.height()),
    ) else {
        return Err(trs!("Could not read image"));
    };
    let Some(crop) = centre_square(width, height) else {
        return Err(trs!("Could not read image"));
    };
    // Every value here is at most the picture's own i32 size.
    let (x, y, side) = (crop.x as i32, crop.y as i32, crop.side as i32);
    let square = pixbuf.new_subpixbuf(x, y, side, side);
    let size = AVATAR_IMAGE_SIZE as i32;
    let sized = if side == size {
        square.copy().ok_or_else(|| trs!("Could not crop image"))?
    } else {
        square
            .scale_simple(size, size, gdk_pixbuf::InterpType::Bilinear)
            .ok_or_else(|| trs!("Could not crop image"))?
    };
    let sized = if sized.has_alpha() {
        sized
    } else {
        sized
            .add_alpha(false, 0, 0, 0)
            .map_err(|_| "Could not crop image")?
    };
    apply_circle_alpha(&sized);
    sized
        .save_to_bufferv("png", &[])
        .map_err(|_| "Could not save image")
}

fn apply_circle_alpha(pixbuf: &gdk_pixbuf::Pixbuf) {
    let width = pixbuf.width().max(0) as u32;
    let height = pixbuf.height().max(0) as u32;
    for y in 0..height {
        for x in 0..width {
            if is_outside_circle(x, y, width, height) {
                pixbuf.put_pixel(x, y, 0, 0, 0, 0);
            }
        }
    }
}

fn texture_from_png(bytes: &[u8]) -> Option<gdk::Texture> {
    if bytes.is_empty() {
        return None;
    }
    gdk::Texture::from_bytes(&glib::Bytes::from(bytes)).ok()
}

fn color_chip_texture(accent: &str, initials: &str) -> Option<gdk::Texture> {
    let hex = sanitize_accent_color(accent);
    let (red, green, blue) = hex_rgb(&hex)?;
    let size = COLOR_TEXTURE_SIZE;
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        let radius = f64::from(size) / 2.0;
        cr.arc(radius, radius, radius, 0.0, TAU);
        cr.set_source_rgb(red, green, blue);
        cr.fill().ok()?;

        let label = initials.trim();
        if !label.is_empty() {
            let (fr, fg, fb) = contrast_fg(red, green, blue);
            cr.set_source_rgb(fr, fg, fb);
            cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
            let font_size = if label.chars().count() > 1 {
                f64::from(size) * 0.36
            } else {
                f64::from(size) * 0.46
            };
            cr.set_font_size(font_size);
            let extents = cr.text_extents(label).ok()?;
            let x = (f64::from(size) - extents.width()) / 2.0 - extents.x_bearing();
            let y = (f64::from(size) - extents.height()) / 2.0 - extents.y_bearing();
            cr.move_to(x, y);
            cr.show_text(label).ok()?;
        }
    }
    surface.flush();
    let stride = surface.stride() as usize;
    let width = surface.width();
    let height = surface.height();
    let data = surface.data().ok()?;
    let bytes = glib::Bytes::from(&data[..]);
    drop(data);
    Some(
        gdk::MemoryTexture::new(
            width,
            height,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &bytes,
            stride,
        )
        .upcast(),
    )
}

fn hex_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some((
        f64::from((value >> 16) & 0xff) / 255.0,
        f64::from((value >> 8) & 0xff) / 255.0,
        f64::from(value & 0xff) / 255.0,
    ))
}

fn contrast_fg(red: f64, green: f64, blue: f64) -> (f64, f64, f64) {
    let luminance = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    if luminance > 0.55 {
        (0.12, 0.12, 0.14)
    } else {
        (1.0, 1.0, 1.0)
    }
}
