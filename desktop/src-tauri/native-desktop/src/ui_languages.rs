//! The person's preferred display languages, most wanted first, as the
//! system lists them (`de-DE`, `fr-CA`): `alcedo_i18n::init_with_dir` picks
//! the first one Alcedo has a catalogue for. Linux has no such list here;
//! glibc reads the environment instead.
//!
//! The system calls are read from the Windows and Apple documentation and
//! the `windows-sys` and `objc2-foundation` sources, not run: this machine
//! only compiles them (`cargo check --target`). The list parser runs here.

/// More languages than anyone lists; the rest are never reached.
#[cfg(any(windows, target_os = "macos", test))]
const MAX_LANGUAGES: usize = 32;

/// `GetUserPreferredUILanguages` with `MUI_LANGUAGE_NAME`: asked once for
/// the size, then for the list, a NUL-separated UTF-16 list ending in an
/// empty string. Any failure gives an empty list, so the text stays English.
#[cfg(windows)]
pub fn preferred_ui_languages() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

    /// 32 tags of up to 85 UTF-16 units (`LOCALE_NAME_MAX_LENGTH`) each.
    const MAX_UNITS: u32 = 32 * 85;

    let mut count = 0u32;
    let mut units = 0u32;
    // SAFETY: a null buffer with a size of 0 asks only for the size; both
    // out-pointers are valid for the call.
    let sized = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut units,
        )
    };
    if sized == 0 || units == 0 || units > MAX_UNITS {
        return Vec::new();
    }
    let mut buffer = vec![0u16; units as usize];
    // SAFETY: `buffer` holds `units` UTF-16 units, as `units` tells the call;
    // it writes at most that many.
    let listed = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            buffer.as_mut_ptr(),
            &mut units,
        )
    };
    if listed == 0 {
        return Vec::new();
    }
    buffer.truncate(units as usize);
    split_multi_string(&buffer)
}

/// `NSLocale.preferredLanguages`: the languages in System Settings, in
/// order, as BCP 47 tags.
#[cfg(target_os = "macos")]
pub fn preferred_ui_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages()
        .to_vec()
        .iter()
        .take(MAX_LANGUAGES)
        .map(ToString::to_string)
        .collect()
}

/// The strings of a Windows multi-string (`a\0b\0\0`): up to the first
/// empty one or the end, at most [`MAX_LANGUAGES`]. One that is not valid
/// UTF-16 is skipped.
#[cfg(any(windows, test))]
fn split_multi_string(units: &[u16]) -> Vec<String> {
    units
        .split(|&unit| unit == 0)
        .take_while(|tag| !tag.is_empty())
        .take(MAX_LANGUAGES)
        .filter_map(|tag| String::from_utf16(tag).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn a_multi_string_splits_into_tags_up_to_the_empty_one() {
        let cases: &[(Vec<u16>, &[&str])] = &[
            (wide("de-DE\0en-US\0\0"), &["de-DE", "en-US"]),
            (wide("fr-FR\0\0ignored\0\0"), &["fr-FR"]),
            (wide("it-IT"), &["it-IT"]),
            (wide("\0\0"), &[]),
            (Vec::new(), &[]),
            (
                [wide("de\0"), vec![0xD800], wide("\0es\0\0")].concat(),
                &["de", "es"],
            ),
        ];
        for (units, expected) in cases {
            assert_eq!(split_multi_string(units), *expected, "{units:?}");
        }
    }

    #[test]
    fn a_multi_string_gives_at_most_the_cap() {
        let many = "de\0".repeat(MAX_LANGUAGES + 10) + "\0";
        assert_eq!(split_multi_string(&wide(&many)).len(), MAX_LANGUAGES);
    }
}
