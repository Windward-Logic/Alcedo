//! The Linux back end: the system gettext in glibc, through hand-written FFI.
//! Other systems have no glibc, so they use `fallback` instead.

use std::ffi::{CStr, CString, c_char, c_int, c_ulong};
use std::path::Path;

use crate::mo::header_language;
use crate::{InitError, locale_dir};

/// glibc's value for `LC_ALL`.
const LC_ALL: c_int = 6;

unsafe extern "C" {
    // All of these live in glibc, so no extra library is linked.
    fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
    fn bindtextdomain(domain: *const c_char, dir: *const c_char) -> *mut c_char;
    fn bind_textdomain_codeset(domain: *const c_char, codeset: *const c_char) -> *mut c_char;
    fn dgettext(domain: *const c_char, msgid: *const c_char) -> *mut c_char;
    fn dngettext(
        domain: *const c_char,
        msgid: *const c_char,
        plural: *const c_char,
        n: c_ulong,
    ) -> *mut c_char;
}

/// Apply the user's locale and point gettext at `domain`'s catalogues.
///
/// Call at the very start of the program, before any thread is spawned:
/// `setlocale` is not thread-safe, and threads may format text before GTK
/// would set the locale itself. The language comes from `LANGUAGE`, `LC_ALL`,
/// `LC_MESSAGES` and `LANG`. Calling it again for another domain is fine.
/// Logging may not be set up yet, so the caller reports the error.
pub(crate) fn init(domain: &str) -> Result<(), InitError> {
    bind(domain, &locale_dir())
}

/// [`init`] with catalogues from `dir`, then the language glibc chose, read
/// from the header of the catalogue it loaded (`Language: de`); `None` when
/// it loaded none, so the text is English. glibc picks the language from the
/// environment, so `_preferred` is not used here.
pub(crate) fn init_with_dir(
    domain: &str,
    dir: &Path,
    _preferred: &[String],
) -> Result<Option<String>, InitError> {
    bind(domain, dir)?;
    // gettext answers the empty msgid with the loaded catalogue's header,
    // and with the empty msgid itself when there is no catalogue.
    Ok(header_language(&translate(domain, "")))
}

/// Apply the user's locale and bind `domain` to `dir`; see [`init`].
fn bind(domain: &str, dir: &Path) -> Result<(), InitError> {
    // SAFETY: the argument is a valid NUL-terminated string. setlocale is not
    // thread-safe; callers run this before other threads exist (see above).
    let locale_applied = unsafe { !setlocale(LC_ALL, c"".as_ptr()).is_null() };

    let dir_c = dir
        .to_str()
        .and_then(|text| CString::new(text).ok())
        .ok_or_else(|| InitError::LocaleDirNotText(dir.to_path_buf()))?;
    let domain_c = CString::new(domain).map_err(|_| InitError::BadDomain(domain.to_string()))?;
    // SAFETY: all pointers are valid NUL-terminated strings for the duration of
    // the calls, gettext copies what it keeps, and only the returned pointers'
    // nullness is read.
    let bound = unsafe {
        let dir_result = bindtextdomain(domain_c.as_ptr(), dir_c.as_ptr());
        let codeset_result = bind_textdomain_codeset(domain_c.as_ptr(), c"UTF-8".as_ptr());
        !dir_result.is_null() && !codeset_result.is_null()
    };
    if !bound {
        return Err(InitError::BindFailed(domain.to_string()));
    }
    if !locale_applied {
        return Err(InitError::LocaleUnavailable);
    }
    Ok(())
}

/// Translate `msgid` in `domain`; returns it unchanged when there is no
/// translation.
pub(crate) fn translate(domain: &str, msgid: &str) -> String {
    let (Ok(domain_c), Ok(msgid_c)) = (CString::new(domain), CString::new(msgid)) else {
        return msgid.to_string();
    };
    // SAFETY: both arguments are valid NUL-terminated strings. The result is
    // either `msgid_c` (alive here) or a string in the loaded catalogue, which
    // gettext keeps for the life of the process; it is copied at once.
    unsafe { owned(dgettext(domain_c.as_ptr(), msgid_c.as_ptr())) }
        .unwrap_or_else(|| msgid.to_string())
}

/// Pick the singular or plural form for `count` in the user's language.
pub(crate) fn translate_plural(domain: &str, singular: &str, plural: &str, count: u64) -> String {
    let english = if count == 1 { singular } else { plural };
    let (Ok(domain_c), Ok(singular_c), Ok(plural_c)) = (
        CString::new(domain),
        CString::new(singular),
        CString::new(plural),
    ) else {
        return english.to_string();
    };
    let n = c_ulong::try_from(count).unwrap_or(c_ulong::MAX);
    // SAFETY: as in `translate`; the result is one of the two arguments or a
    // catalogue string, copied at once.
    unsafe {
        owned(dngettext(
            domain_c.as_ptr(),
            singular_c.as_ptr(),
            plural_c.as_ptr(),
            n,
        ))
    }
    .unwrap_or_else(|| english.to_string())
}

/// Copy a string gettext returned.
///
/// # Safety
/// `ptr` must be null or point to a valid NUL-terminated string.
unsafe fn owned(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: non-null and NUL-terminated per this function's contract.
    let text = unsafe { CStr::from_ptr(ptr) };
    text.to_str().ok().map(str::to_string)
}
