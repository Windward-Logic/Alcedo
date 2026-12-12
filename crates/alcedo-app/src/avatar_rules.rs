//! An account chip's photo, as GNOME makes it (`alcedo-ui` `crop_avatar_image`):
//! a picture file of at most 10 MB, cut to the square in its middle, scaled
//! to 256 × 256 and cropped to a circle (the corners become transparent),
//! kept as PNG. This module holds the rule; decoding and encoding are the
//! front end's (GdkPixbuf in GNOME, the `image` crate on the desktop).

use alcedo_i18n::tr;

/// Largest picture file taken for a photo.
pub const MAX_AVATAR_SOURCE_BYTES: u64 = 10 * 1024 * 1024;

/// Width and height of the stored photo, in pixels.
pub const AVATAR_IMAGE_SIZE: u32 = 256;

/// The square cut out of a picture: its top-left corner and its side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SquareCrop {
    pub x: u32,
    pub y: u32,
    pub side: u32,
}

/// The largest square in the middle of a `width` × `height` picture; `None`
/// for a picture with no pixels.
pub fn centre_square(width: u32, height: u32) -> Option<SquareCrop> {
    if width == 0 || height == 0 {
        return None;
    }
    let side = width.min(height);
    Some(SquareCrop {
        x: (width - side) / 2,
        y: (height - side) / 2,
        side,
    })
}

/// Whether the pixel at `x`, `y` of a `width` × `height` picture lies outside
/// the circle the photo is cropped to, and so becomes transparent.
pub fn is_outside_circle(x: u32, y: u32, width: u32, height: u32) -> bool {
    let cx = (f64::from(width) - 1.0) / 2.0;
    let cy = (f64::from(height) - 1.0) / 2.0;
    let radius = f64::from(width.min(height)) / 2.0;
    let dx = f64::from(x) - cx;
    let dy = f64::from(y) - cy;
    dx * dx + dy * dy > radius * radius
}

/// Why a picture was not taken as a photo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvatarRefusal {
    /// Missing, not a plain file, not a picture, or not decodable.
    Unreadable,
    /// Over [`MAX_AVATAR_SOURCE_BYTES`].
    TooLarge,
    /// The picture could not be cut or scaled.
    CannotCrop,
    /// The photo could not be written as PNG.
    CannotSave,
}

impl AvatarRefusal {
    /// GNOME's words for it, in the user's language.
    pub fn text(self) -> String {
        match self {
            Self::Unreadable => tr!("Could not read image"),
            Self::TooLarge => tr!("Image is too large (max 10 MB)"),
            Self::CannotCrop => tr!("Could not crop image"),
            Self::CannotSave => tr!("Could not save image"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_keeps_the_square_in_its_middle() {
        assert_eq!(
            centre_square(300, 100),
            Some(SquareCrop {
                x: 100,
                y: 0,
                side: 100
            })
        );
    }

    #[test]
    fn a_tall_picture_keeps_the_square_in_its_middle() {
        assert_eq!(
            centre_square(80, 201),
            Some(SquareCrop {
                x: 0,
                y: 60,
                side: 80
            })
        );
    }

    #[test]
    fn a_square_picture_is_kept_whole() {
        assert_eq!(
            centre_square(256, 256),
            Some(SquareCrop {
                x: 0,
                y: 0,
                side: 256
            })
        );
    }

    #[test]
    fn a_picture_with_no_pixels_has_no_square() {
        assert_eq!(centre_square(0, 10), None);
        assert_eq!(centre_square(10, 0), None);
    }

    #[test]
    fn the_corners_go_and_the_middle_and_edges_stay() {
        let size = AVATAR_IMAGE_SIZE;
        for (x, y) in [(0, 0), (size - 1, 0), (0, size - 1), (size - 1, size - 1)] {
            assert!(is_outside_circle(x, y, size, size), "corner {x},{y}");
        }
        let middle = size / 2;
        for (x, y) in [
            (middle, middle),
            (0, middle),
            (middle, 0),
            (size - 1, middle),
        ] {
            assert!(!is_outside_circle(x, y, size, size), "inside {x},{y}");
        }
    }

    #[test]
    fn each_refusal_has_gnomes_words() {
        assert_eq!(AvatarRefusal::Unreadable.text(), "Could not read image");
        assert_eq!(
            AvatarRefusal::TooLarge.text(),
            "Image is too large (max 10 MB)"
        );
        assert_eq!(AvatarRefusal::CannotCrop.text(), "Could not crop image");
        assert_eq!(AvatarRefusal::CannotSave.text(), "Could not save image");
    }
}
