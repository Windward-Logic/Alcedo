//! Finds, loads and validates the OpenPGP shared library, once per process.

use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use alcedo_pgp_api::wire::{
    ABI_VERSION, AbiVersionFn, BuildIdFn, CallFn, FfiBuffer, FreeFn, LIBRARY_PATH_ENV, LibraryOs,
    SYM_ABI_VERSION, SYM_BUILD_ID, SYM_CALL, SYM_FREE,
};
use libloading::Library;

/// The process-wide load result. Initialised once and never dropped (statics
/// are not destroyed), so a loaded library stays mapped until the process
/// exits.
static LOADED: OnceLock<Result<Loaded, String>> = OnceLock::new();

/// A loaded library and the four entry points copied out of it.
///
/// Copying the function pointers out of `libloading::Symbol` drops the borrow
/// that ties them to `Library`. That is sound here because `load` moves each
/// `Loaded` it builds straight into [`LOADED`], which never drops it, so
/// `_library` is never unloaded and the pointers stay valid for the life of
/// the process (moving a `Library` handle does not unload it). The fields are
/// private so no other code can build or drop one.
pub(crate) struct Loaded {
    _library: Library,
    path: PathBuf,
    abi_version_fn: AbiVersionFn,
    build_id_fn: BuildIdFn,
    call_fn: CallFn,
    free_fn: FreeFn,
}

/// The library, loading it on first use. The error is the reason it could not
/// be loaded; it is computed once and returned on every later call.
pub(crate) fn loaded() -> Result<&'static Loaded, &'static str> {
    LOADED
        .get_or_init(load_and_log)
        .as_ref()
        .map_err(String::as_str)
}

impl Loaded {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn abi_version(&self) -> u32 {
        // SAFETY: the pointer was resolved from `SYM_ABI_VERSION`, whose ABI
        // type is `AbiVersionFn`, and the library is never unloaded (see
        // `Loaded`).
        unsafe { (self.abi_version_fn)() }
    }

    pub(crate) fn build_id(&self) -> String {
        // SAFETY: as in `abi_version`, for `SYM_BUILD_ID` / `BuildIdFn`.
        let ptr = unsafe { (self.build_id_fn)() };
        if ptr.is_null() {
            return String::new();
        }
        // SAFETY: the ABI promises a non-null result is a static,
        // NUL-terminated string that is never freed.
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }

    /// Sends one request; the returned guard frees the reply buffer on drop.
    pub(crate) fn call(&self, request: &[u8]) -> (i32, LibraryBuffer) {
        let mut out = FfiBuffer::EMPTY;
        // SAFETY: the pointer was resolved from `SYM_CALL`, whose ABI type is
        // `CallFn`, and the library is never unloaded. `request` points to
        // `request.len()` live bytes for the whole call, and `out` is a valid,
        // writable `FfiBuffer`.
        let code = unsafe { (self.call_fn)(request.as_ptr(), request.len(), &mut out) };
        let buffer = LibraryBuffer {
            buffer: out,
            free_fn: self.free_fn,
        };
        (code, buffer)
    }
}

/// A reply buffer owned by the library. Dropping it hands the buffer back to
/// the library's free function, so it is released on every path, including
/// errors.
pub(crate) struct LibraryBuffer {
    buffer: FfiBuffer,
    free_fn: FreeFn,
}

impl LibraryBuffer {
    pub(crate) fn bytes(&self) -> &[u8] {
        if self.buffer.ptr.is_null() {
            return &[];
        }
        // SAFETY: a non-null buffer written by the library's call function
        // holds `len` initialised bytes until it is freed, which only happens
        // in `drop`, after every borrow of `self` has ended.
        unsafe { std::slice::from_raw_parts(self.buffer.ptr, self.buffer.len) }
    }
}

impl Drop for LibraryBuffer {
    fn drop(&mut self) {
        if self.buffer.ptr.is_null() {
            return;
        }
        let buffer = std::mem::replace(&mut self.buffer, FfiBuffer::EMPTY);
        // SAFETY: `free_fn` was resolved from `SYM_FREE` (ABI type `FreeFn`)
        // in a library that is never unloaded, and `buffer` is the unmodified
        // value its call function wrote, freed exactly once because `self`
        // now holds EMPTY.
        unsafe { (self.free_fn)(buffer) };
    }
}

fn load_and_log() -> Result<Loaded, String> {
    let result = load();
    match &result {
        Ok(loaded) => tracing::info!(
            path = %loaded.path.display(),
            abi = loaded.abi_version(),
            build_id = %loaded.build_id(),
            "loaded OpenPGP library"
        ),
        Err(reason) => tracing::warn!(%reason, "OpenPGP library unavailable"),
    }
    result
}

fn load() -> Result<Loaded, String> {
    load_from(require_full_path(find_library()?)?)
}

/// A name without a folder would make the system search its own list of
/// places (on Windows `PATH` and the working folder), so a planted file of
/// that name could be loaded. Only a full path is ever loaded.
fn require_full_path(path: PathBuf) -> Result<PathBuf, String> {
    if path.is_absolute() {
        return Ok(path);
    }
    Err(format!(
        "refusing to load {}: not a full path",
        path.display()
    ))
}

fn load_from(path: PathBuf) -> Result<Loaded, String> {
    // SAFETY: loading runs the library's initialisers. The file is the one the
    // user named in `ALCEDO_PGP_LIB` or one installed next to the app; running
    // its code is the point of a replaceable library, and no Rust invariant
    // depends on what the initialisers do.
    let library = unsafe { Library::new(&path) }
        .map_err(|err| format!("cannot load {}: {err}", path.display()))?;

    // Check the ABI before resolving anything else: a library built for
    // another ABI may name or type its other symbols differently.
    // SAFETY: `SYM_ABI_VERSION` has type `AbiVersionFn` in every ABI version.
    let abi_version_fn: AbiVersionFn = unsafe { resolve(&library, SYM_ABI_VERSION) }?;
    // SAFETY: as above; the library is still loaded.
    let found = unsafe { abi_version_fn() };
    check_abi(found)?;

    // SAFETY: the library reports `ABI_VERSION`, whose symbol types are the
    // ones named here.
    let build_id_fn: BuildIdFn = unsafe { resolve(&library, SYM_BUILD_ID) }?;
    // SAFETY: as above.
    let call_fn: CallFn = unsafe { resolve(&library, SYM_CALL) }?;
    // SAFETY: as above.
    let free_fn: FreeFn = unsafe { resolve(&library, SYM_FREE) }?;

    Ok(Loaded {
        _library: library,
        path,
        abi_version_fn,
        build_id_fn,
        call_fn,
        free_fn,
    })
}

fn check_abi(found: u32) -> Result<(), String> {
    if found == ABI_VERSION {
        return Ok(());
    }
    Err(format!(
        "OpenPGP library ABI {found}, expected {ABI_VERSION}"
    ))
}

/// Copies a function pointer out of `library`.
///
/// # Safety
///
/// `T` must be the exact function pointer type of the symbol `name`, and the
/// pointer must not be called after `library` is unloaded.
unsafe fn resolve<T: Copy>(library: &Library, name: &[u8]) -> Result<T, String> {
    // SAFETY: the caller guarantees `T` matches the symbol's type.
    let symbol = unsafe { library.get::<T>(name) }.map_err(|err| {
        let printable = String::from_utf8_lossy(name.strip_suffix(b"\0").unwrap_or(name));
        format!("OpenPGP library lacks symbol {printable}: {err}")
    })?;
    Ok(*symbol)
}

/// The library path: `ALCEDO_PGP_LIB` alone if set, otherwise the first file
/// that exists among the locations a package or `cargo` puts it.
fn find_library() -> Result<PathBuf, String> {
    if let Some(explicit) = std::env::var_os(LIBRARY_PATH_ENV) {
        return explicit_library(PathBuf::from(explicit));
    }
    let exe = std::env::current_exe()
        .map_err(|err| format!("cannot locate the running executable: {err}"))?;
    first_existing(&exe, LibraryOs::CURRENT, |path| path.is_file())
}

/// The first of [`library_candidates`] for `exe` on `os` that `exists`
/// accepts, or an error naming every place searched. `exe` must be a full
/// path, so every candidate is one too.
fn first_existing(
    exe: &Path,
    os: LibraryOs,
    exists: impl Fn(&Path) -> bool,
) -> Result<PathBuf, String> {
    if !exe.is_absolute() {
        return Err(format!(
            "executable path {} is not a full path",
            exe.display()
        ));
    }
    let candidates = library_candidates(exe, os);
    if let Some(found) = candidates.iter().find(|path| exists(path)) {
        return Ok(found.clone());
    }
    let searched: Vec<String> = candidates
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    Err(format!(
        "{} not found (searched {})",
        os.library_file_name(),
        searched.join(", ")
    ))
}

/// Resolves `ALCEDO_PGP_LIB` to an absolute path. `dlopen` searches the system
/// library path for a name without a slash, so a relative value would load a
/// different file from the one checked here.
fn explicit_library(path: PathBuf) -> Result<PathBuf, String> {
    match std::fs::canonicalize(&path) {
        Ok(resolved) if resolved.is_file() => Ok(resolved),
        _ => Err(format!(
            "{LIBRARY_PATH_ENV} is set to {}, which is not an existing file",
            path.display()
        )),
    }
}

/// Search order after `ALCEDO_PGP_LIB`, for the executable at `exe` on `os`.
///
/// On Linux, the package layouts first, each with the installed name:
/// `<exe dir>/../lib/<exe file stem>/` (the app's own folder, such as
/// `/usr/lib/alcedo-desktop/`), then `<exe dir>/../lib/alcedo/` (the GNOME
/// app's `/usr/lib/alcedo/`), left out when it is the same folder. The own
/// folder comes first so that an app installed beside the GNOME app loads its
/// own copy, not one that changes with the other package. Then, on every
/// system, cargo's name next to the executable (the Windows install folder, a
/// cargo target folder), and, only for cargo test binaries, one folder up.
/// Windows and macOS have no `../lib` layout: it would point outside the
/// install folder.
fn library_candidates(exe: &Path, os: LibraryOs) -> Vec<PathBuf> {
    let Some(exe_dir) = exe.parent() else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    if os == LibraryOs::Linux {
        let installed = os.installed_library_file_name();
        if let Some(stem) = exe.file_stem().filter(|stem| !stem.is_empty()) {
            candidates.push(exe_dir.join("../lib").join(stem).join(installed));
        }
        let gnome = exe_dir.join("../lib/alcedo").join(installed);
        if !candidates.contains(&gnome) {
            candidates.push(gnome);
        }
    }
    let built = os.library_file_name();
    candidates.push(exe_dir.join(built));
    // cargo test binaries live in target/<profile>/deps/.
    if exe_dir.file_name() == Some(std::ffi::OsStr::new("deps")) {
        candidates.push(exe_dir.join("..").join(built));
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table of the README's search order: (executable, system, places in order).
    /// Paths are written with `/`: on Linux, `Path` reads `\` as part of a
    /// name, so a Windows row uses a Windows-like folder with `/`.
    #[test]
    fn bundled_candidates_follow_the_documented_order() {
        let table: [(&str, LibraryOs, &[&str]); 7] = [
            // The GNOME app: /usr/bin/alcedo, its stem gives the same folder once.
            (
                "/usr/bin/alcedo",
                LibraryOs::Linux,
                &[
                    "/usr/bin/../lib/alcedo/libalcedo_pgp_ffi.so.1",
                    "/usr/bin/libalcedo_pgp_ffi.so",
                ],
            ),
            // An app's own folder in its deb or rpm, /usr/lib/<its name>/, before the
            // GNOME app's: with both installed, each loads its own library.
            (
                "/usr/bin/alcedo-desktop",
                LibraryOs::Linux,
                &[
                    "/usr/bin/../lib/alcedo-desktop/libalcedo_pgp_ffi.so.1",
                    "/usr/bin/../lib/alcedo/libalcedo_pgp_ffi.so.1",
                    "/usr/bin/libalcedo_pgp_ffi.so",
                ],
            ),
            // The same inside an AppImage's AppDir.
            (
                "/tmp/.mount_x/usr/bin/alcedo-desktop",
                LibraryOs::Linux,
                &[
                    "/tmp/.mount_x/usr/bin/../lib/alcedo-desktop/libalcedo_pgp_ffi.so.1",
                    "/tmp/.mount_x/usr/bin/../lib/alcedo/libalcedo_pgp_ffi.so.1",
                    "/tmp/.mount_x/usr/bin/libalcedo_pgp_ffi.so",
                ],
            ),
            // A cargo target folder: next to the app.
            (
                "/x/target/debug/alcedo-desktop",
                LibraryOs::Linux,
                &[
                    "/x/target/debug/../lib/alcedo-desktop/libalcedo_pgp_ffi.so.1",
                    "/x/target/debug/../lib/alcedo/libalcedo_pgp_ffi.so.1",
                    "/x/target/debug/libalcedo_pgp_ffi.so",
                ],
            ),
            // A cargo test binary: also one folder up.
            (
                "/x/target/debug/deps/alcedo_pgp_shared-0a1b",
                LibraryOs::Linux,
                &[
                    "/x/target/debug/deps/../lib/alcedo_pgp_shared-0a1b/libalcedo_pgp_ffi.so.1",
                    "/x/target/debug/deps/../lib/alcedo/libalcedo_pgp_ffi.so.1",
                    "/x/target/debug/deps/libalcedo_pgp_ffi.so",
                    "/x/target/debug/deps/../libalcedo_pgp_ffi.so",
                ],
            ),
            // Windows: the install folder only (never ..\lib); the test case is below.
            (
                "/C/Users/pat/AppData/Local/Alcedo/alcedo-desktop.exe",
                LibraryOs::Windows,
                &["/C/Users/pat/AppData/Local/Alcedo/alcedo_pgp_ffi.dll"],
            ),
            // macOS: next to the executable inside the app bundle.
            (
                "/Applications/Alcedo.app/Contents/MacOS/alcedo-desktop",
                LibraryOs::MacOs,
                &["/Applications/Alcedo.app/Contents/MacOS/libalcedo_pgp_ffi.dylib"],
            ),
        ];
        for (exe, os, expected) in table {
            let expected: Vec<PathBuf> = expected.iter().map(PathBuf::from).collect();
            assert_eq!(
                library_candidates(Path::new(exe), os),
                expected,
                "{exe} on {os:?}"
            );
        }
        assert_eq!(
            library_candidates(
                Path::new("/x/target/debug/deps/t-1.exe"),
                LibraryOs::Windows
            ),
            [
                PathBuf::from("/x/target/debug/deps/alcedo_pgp_ffi.dll"),
                PathBuf::from("/x/target/debug/deps/../alcedo_pgp_ffi.dll"),
            ]
        );
    }

    /// A folder made of plain names under the system's temporary folder, so
    /// the path is a full one on every system.
    fn full_path(parts: &[&str]) -> PathBuf {
        parts
            .iter()
            .fold(std::env::temp_dir(), |path, part| path.join(part))
    }

    #[test]
    fn the_first_place_that_has_the_file_wins() {
        let exe = full_path(&["opt", "bin", "alcedo-desktop"]);
        let places = library_candidates(&exe, LibraryOs::Linux);
        for (index, place) in places.iter().enumerate() {
            let has = |path: &Path| places[index..].iter().any(|later| later == path);
            assert_eq!(
                first_existing(&exe, LibraryOs::Linux, has).as_ref(),
                Ok(place)
            );
        }
    }

    #[test]
    fn a_missing_library_names_every_place_searched() {
        let exe = full_path(&["opt", "bin", "alcedo-desktop"]);
        let err = first_existing(&exe, LibraryOs::Linux, |_| false).expect_err("none exists");
        assert!(
            err.starts_with("libalcedo_pgp_ffi.so not found (searched "),
            "{err}"
        );
        for place in library_candidates(&exe, LibraryOs::Linux) {
            assert!(err.contains(&place.display().to_string()), "{err}");
        }
    }

    #[test]
    fn only_full_paths_are_searched_or_loaded() {
        let err = first_existing(Path::new("bin/alcedo"), LibraryOs::Linux, |_| true)
            .expect_err("a relative executable path");
        assert!(err.contains("not a full path"), "{err}");
        for bare in ["libalcedo_pgp_ffi.so", "alcedo_pgp_ffi.dll", "lib/x.so"] {
            let err = require_full_path(PathBuf::from(bare)).expect_err(bare);
            assert_eq!(err, format!("refusing to load {bare}: not a full path"));
        }
        let full = full_path(&["x", "libalcedo_pgp_ffi.so"]);
        assert_eq!(require_full_path(full.clone()), Ok(full));
    }

    #[test]
    fn installed_name_carries_the_abi_version() {
        assert_eq!(
            LibraryOs::Linux.installed_library_file_name(),
            format!("{}.{ABI_VERSION}", LibraryOs::Linux.library_file_name())
        );
    }

    #[test]
    fn explicit_relative_path_resolves_to_an_absolute_file() {
        let resolved = explicit_library(PathBuf::from("Cargo.toml")).expect("exists");
        assert!(resolved.is_absolute(), "{}", resolved.display());
        assert!(resolved.ends_with("alcedo-pgp-shared/Cargo.toml"));
    }

    #[test]
    fn explicit_path_that_is_missing_or_a_directory_is_an_error() {
        for bad in ["does-not-exist.so", "src"] {
            let err = explicit_library(PathBuf::from(bad)).expect_err(bad);
            assert!(err.contains(bad), "{err}");
        }
    }

    #[test]
    fn abi_mismatch_is_rejected() {
        assert_eq!(check_abi(ABI_VERSION), Ok(()));
        assert_eq!(
            check_abi(ABI_VERSION + 1),
            Err(format!(
                "OpenPGP library ABI {}, expected {ABI_VERSION}",
                ABI_VERSION + 1
            ))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rejects_a_library_without_the_abi_symbol() {
        // Rust's std already loads libgcc_s; it exports no alcedo symbols.
        // (`load_from` itself takes the name; `load` would refuse it.)
        let err = load_from(PathBuf::from("libgcc_s.so.1"))
            .err()
            .expect("rejected");
        assert!(
            err.contains("lacks symbol alcedo_pgp_ffi_abi_version"),
            "{err}"
        );
    }

    #[test]
    fn rejects_a_file_that_is_not_a_library() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let err = load_from(path).err().expect("rejected");
        assert!(err.starts_with("cannot load "), "{err}");
    }
}
