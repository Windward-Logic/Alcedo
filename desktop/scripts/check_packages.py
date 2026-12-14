#!/usr/bin/env python3
"""Inspect the Linux packages `bundle-linux.sh` built. Nothing is installed or run.

For the .deb, .rpm and AppImage under BUNDLE_DIR (default
src-tauri/target/release/bundle) it checks that:
  * every path is on the allow-list (data below) and none is a file the
    owner's `alcedo-pro` package owns (`dpkg -L alcedo-pro`, when installed);
  * the package name, version and architecture are right and there are no
    maintainer scripts;
  * the real and the hidden `.desktop` files are as expected and pass
    `desktop-file-validate`;
  * `check-release.sh --bundled` finds no test-only marker in the program.

How each package is read: .deb with `dpkg-deb`; .rpm with the header reader
below (every offset bounds-checked) and `cpio` for the payload; AppImage with
`unsquashfs -o <end of the ELF runtime>`, because `--appimage-extract` would
run the runtime. Extracted files go to a folder under BUNDLE_DIR's parent
(never /tmp) that is removed afterwards.
"""

import gzip
import io
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import zlib
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath

DESKTOP = Path(__file__).resolve().parent.parent
NAME = "alcedo-desktop"
VERSION = "1.0.25"
APP_ID = "dev.alcedo.Desktop"
# `*` stands for one path segment.
DEB_RPM_ALLOWED = [
    "/usr/bin/alcedo-desktop",
    "/usr/share/applications/dev.alcedo.Desktop.desktop",
    "/usr/share/applications/alcedo-desktop.desktop",
    "/usr/share/icons/hicolor/256x256/apps/dev.alcedo.Desktop.png",
    "/usr/share/icons/hicolor/256x256/apps/alcedo-desktop.png",
    "/usr/share/icons/hicolor/scalable/apps/dev.alcedo.Desktop.svg",
    "/usr/lib/alcedo-desktop/locale/*/LC_MESSAGES/alcedo.mo",
    "/usr/lib/alcedo-desktop/THIRD-PARTY-LICENSES.txt",
    "/usr/lib/alcedo-desktop/gstreamer-1.0/libgsttauriasset.so",
]
DEB_ONLY_ALLOWED = ["/usr/share/doc/alcedo-desktop/copyright"]
# The AppImage's own files; the runtime libraries linuxdeploy gathers are
# allowed by APPIMAGE_LIBRARY_ROOTS below.
APPIMAGE_ALLOWED = [
    "/AppRun",
    "/AppRun.wrapped",
    "/dev.alcedo.Desktop.png",
    "/.DirIcon",
    "/alcedo-desktop.desktop",
    "/alcedo-desktop.png",
    "/usr/bin/alcedo-desktop",
    "/usr/share/applications/alcedo-desktop.desktop",
    "/usr/share/icons/hicolor/256x256/apps/dev.alcedo.Desktop.png",
    "/usr/share/icons/hicolor/256x256/apps/alcedo-desktop.png",
    "/usr/lib/alcedo-desktop/locale/*/LC_MESSAGES/alcedo.mo",
    "/usr/lib/alcedo-desktop/THIRD-PARTY-LICENSES.txt",
    # Empty folders the bundler makes for icon sizes it has no icon for.
    "/usr/share/icons/hicolor/*/apps",
    "/usr/share/pixmaps",
]
# Folders whose whole content linuxdeploy gathers (libraries and what the
# GTK and WebKit plugins ship). They hold no Alcedo-owned name.
APPIMAGE_LIBRARY_ROOTS = ["/usr/lib/", "/usr/lib64/", "/usr/libexec/", "/usr/share/doc/", "/usr/share/glib-2.0/", "/apprun-hooks/"]
# linuxdeploy's GTK plugin copies the build machine's whole GLib schema folder
# into the AppImage, so on a machine that has alcedo-pro installed its schemas
# come along. They are inside the image and never installed, so they are not a
# collision; they are listed in the report as a build-host leak.
PRO_EXEMPT_ROOTS = ("/usr/share/glib-2.0/schemas/",)
# Every scriptlet tag in rpm's include/rpm/rpmtag.h.
SCRIPT_TAGS = {
    1023: "PREIN", 1024: "POSTIN", 1025: "PREUN", 1026: "POSTUN", 1065: "TRIGGERSCRIPTS",
    1079: "VERIFYSCRIPT", 1151: "PRETRANS", 1152: "POSTTRANS", 5066: "FILETRIGGERSCRIPTS",
    5076: "TRANSFILETRIGGERSCRIPTS", 5103: "PREUNTRANS", 5104: "POSTUNTRANS",
}
MAINTAINER_SCRIPTS = {"preinst", "postinst", "prerm", "postrm", "config"}
MAX_RPM_HEADER = 16 * 1024 * 1024
# The unpacked rpm payload; ours is under 100 MB.
MAX_RPM_PAYLOAD = 1024 * 1024 * 1024
# Tags whose values the checks use, by the type each must have.
RPM_STRING_TAGS = (1000, 1001, 1002, 1022, 1125)
RPM_STRING_LIST_TAGS = (1049, 1117, 1118)
RPM_INT_LIST_TAGS = (1116,)


class PackageError(Exception):
    """A package is wrong, or a file we read is not what it claims to be."""


# --- paths ---------------------------------------------------------------

def _pattern_regex(pattern: str) -> re.Pattern:
    parts = ["[^/]+" if part == "*" else re.escape(part) for part in pattern.split("/")]
    return re.compile("/".join(parts))


def allowed_matcher(patterns: list[str], library_roots: list[str] = ()):
    """Return `is_allowed(path)`. A folder is allowed when it leads to an allowed path."""
    files = [_pattern_regex(p) for p in patterns]
    folders = []
    for pattern in patterns:
        parts = pattern.split("/")
        folders += [_pattern_regex("/".join(parts[:n])) for n in range(1, len(parts))]

    def is_allowed(path: str, is_dir: bool = False) -> bool:
        if any(path.startswith(root) for root in library_roots):
            return True
        if any(path.rstrip("/") == root.rstrip("/") for root in library_roots):
            return True
        regexes = folders if is_dir else files
        if is_dir and any(r.fullmatch(path) for r in files):
            return True
        return any(r.fullmatch(path) for r in regexes) or path in ("", "/")

    return is_allowed


def check_paths(entries, is_allowed, pro_files) -> list[str]:
    """`entries` are (absolute path, is_dir). Returns one message per bad path."""
    problems = []
    for path, is_dir in entries:
        if not is_dir and path in pro_files:
            problems.append(f"{path}: owned by alcedo-pro")
        elif not is_allowed(path, is_dir):
            problems.append(f"{path}: not on the allow-list")
    return problems


def alcedo_pro_files() -> set[str]:
    """Files the installed `alcedo-pro` package owns; empty when it is not installed (CI)."""
    done = subprocess.run(["dpkg", "-L", "alcedo-pro"], capture_output=True, text=True, check=False)
    if done.returncode != 0:
        print("note: alcedo-pro is not installed here; its path collisions are not checked")
        return set()
    return {line for line in done.stdout.splitlines() if line and not Path(line).is_dir()}


# --- rpm header reader ---------------------------------------------------

@dataclass
class RpmInfo:
    tags: dict = field(default_factory=dict)  # tag number -> int | str | list
    payload_offset: int = 0
    paths: list = field(default_factory=list)


def _take(data: bytes, start: int, length: int, what: str) -> bytes:
    if start < 0 or length < 0 or start + length > len(data):
        raise PackageError(f"rpm: {what} is outside the file")
    return data[start:start + length]


def _read_header(data: bytes, start: int, signature: bool):
    """Parse one header structure at `start`; return (tags, end offset)."""
    fixed = _take(data, start, 16, "header")
    if fixed[:3] != b"\x8e\xad\xe8":
        raise PackageError("rpm: bad header magic")
    count, store_size = struct.unpack(">II", fixed[8:16])
    if count > 65536 or store_size > MAX_RPM_HEADER:
        raise PackageError("rpm: header is too big")
    index = _take(data, start + 16, count * 16, "header index")
    store = _take(data, start + 16 + count * 16, store_size, "header data")
    tags = {}
    for n in range(count):
        tag, kind, offset, items = struct.unpack(">IIII", index[n * 16:n * 16 + 16])
        tags[tag] = _read_value(store, kind, offset, items, tag)
    end = start + 16 + count * 16 + store_size
    if signature:
        end += -end % 8
    return tags, end


def _read_value(store: bytes, kind: int, offset: int, items: int, tag: int):
    if offset > len(store) or items > len(store):
        raise PackageError(f"rpm: tag {tag} points outside the header data")
    if kind == 4:  # INT32
        raw = _take(store, offset, items * 4, f"tag {tag}")
        return list(struct.unpack(f">{items}I", raw))
    if kind in (6, 8, 9):  # STRING, STRING_ARRAY, I18NSTRING
        strings, position = [], offset
        for _ in range(1 if kind == 6 else items):
            stop = store.find(b"\0", position)
            if stop < 0:
                raise PackageError(f"rpm: tag {tag} has an unterminated string")
            strings.append(store[position:stop].decode("utf-8", "replace"))
            position = stop + 1
        return strings[0] if kind == 6 else strings
    return None  # a type we do not read (binary, int16...) is still counted as present


def _check_tag_types(tags: dict) -> None:
    """Each tag the checks read has the type they expect, or is absent."""
    def is_list_of(value, kind):
        return isinstance(value, list) and all(isinstance(item, kind) for item in value)

    for tag in RPM_STRING_TAGS:
        if tags.get(tag) is not None and not isinstance(tags[tag], str):
            raise PackageError(f"rpm: tag {tag} is not a string")
    for tag in RPM_STRING_LIST_TAGS:
        if tags.get(tag) is not None and not is_list_of(tags[tag], str):
            raise PackageError(f"rpm: tag {tag} is not a list of strings")
    for tag in RPM_INT_LIST_TAGS:
        if tags.get(tag) is not None and not is_list_of(tags[tag], int):
            raise PackageError(f"rpm: tag {tag} is not a list of numbers")


def read_rpm(data: bytes) -> RpmInfo:
    """Read the lead, the two headers and the file list. Raises `PackageError`, never crashes."""
    lead = _take(data, 0, 96, "lead")
    if lead[:4] != b"\xed\xab\xee\xdb":
        raise PackageError("rpm: bad lead magic")
    _, position = _read_header(data, 96, signature=True)
    tags, payload = _read_header(data, position, signature=False)
    _check_tag_types(tags)
    info = RpmInfo(tags=tags, payload_offset=payload)
    dirs, bases, indexes = tags.get(1118) or [], tags.get(1117) or [], tags.get(1116) or []
    if len(bases) != len(indexes):
        raise PackageError("rpm: file name and folder index counts differ")
    for base, folder in zip(bases, indexes):
        if folder >= len(dirs):
            raise PackageError("rpm: a folder index is past the folder list")
        info.paths.append(dirs[folder] + base)
    return info


def check_rpm_tags(info: RpmInfo) -> list[str]:
    problems = []
    expected = {1000: NAME, 1001: VERSION, 1002: "1", 1022: "x86_64"}
    for tag, want in expected.items():
        if info.tags.get(tag) != want:
            problems.append(f"rpm tag {tag} is {info.tags.get(tag)!r}, expected {want!r}")
    for tag, label in SCRIPT_TAGS.items():
        if tag in info.tags:
            problems.append(f"rpm has a {label} script")
    return problems


# --- extraction ----------------------------------------------------------

def run(command: list[str], **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(command, capture_output=True, text=True, check=True, **kwargs)


@dataclass
class Opened:
    """What one package holds, with the files the checks need extracted."""
    entries: list          # (absolute path, is_dir)
    root: Path             # extracted files live under here, by absolute path
    problems: list


def open_deb(deb: Path, work: Path, pro_files) -> Opened:
    problems = []
    fields = dict(
        line.split(": ", 1) for line in run(["dpkg-deb", "-f", str(deb)]).stdout.splitlines() if ": " in line
    )
    for key, want in (("Package", NAME), ("Version", VERSION), ("Architecture", "amd64")):
        if fields.get(key) != want:
            problems.append(f"deb {key} is {fields.get(key)!r}, expected {want!r}")
    for needed in ("libnettle8t64 | libnettle8", "libgmp10", "libdbus-1-3"):
        if needed not in fields.get("Depends", ""):
            problems.append(f"deb Depends lacks {needed!r}")
    control_tar = subprocess.run(["dpkg-deb", "--ctrl-tarfile", str(deb)], capture_output=True, check=True).stdout
    try:
        with tarfile.open(fileobj=io.BytesIO(control_tar)) as archive:
            control = archive.getnames()
    except tarfile.TarError as error:
        raise PackageError(f"deb: the control archive is not readable ({error})") from error
    for name in control:
        if Path(name).name in MAINTAINER_SCRIPTS:
            problems.append(f"deb has a maintainer script: {name}")
    entries = []
    for line in run(["dpkg-deb", "-c", str(deb)]).stdout.splitlines():
        columns = line.split(None, 5)
        if len(columns) < 6:
            raise PackageError(f"deb: cannot read listing line {line!r}")
        name = "/" + columns[5].split(" -> ")[0].removeprefix("./").strip("/")
        entries.append((name, columns[0].startswith("d")))
    root = work / "deb"
    run(["dpkg-deb", "-x", str(deb), str(root)])
    return Opened(entries, root, problems)


def open_rpm(rpm: Path, work: Path, pro_files) -> Opened:
    data = rpm.read_bytes()
    info = read_rpm(data)
    problems = check_rpm_tags(info)
    if info.tags.get(1049) is None or not any("libgmp" in r for r in info.tags[1049]):
        problems.append("rpm requires no libgmp")
    compressor = info.tags.get(1125)
    if compressor != "gzip":
        raise PackageError(f"rpm: payload compression {compressor!r} is not read here")
    root = work / "rpm"
    root.mkdir(parents=True)
    payload = unpack_payload(data[info.payload_offset:])
    subprocess.run(
        ["cpio", "-idm", "--no-absolute-filenames", "--quiet"], input=payload, cwd=root, check=True
    )
    # The header lists folders too; a path that leads to another entry is one.
    parents = {str(parent) for path in info.paths for parent in PurePosixPath(path).parents}
    return Opened([(path, path in parents) for path in info.paths], root, problems)


def unpack_payload(compressed: bytes) -> bytes:
    """The gzip payload, unpacked; at most `MAX_RPM_PAYLOAD` bytes."""
    try:
        with gzip.GzipFile(fileobj=io.BytesIO(compressed)) as stream:
            payload = stream.read(MAX_RPM_PAYLOAD + 1)
    except (OSError, EOFError, zlib.error) as error:
        raise PackageError(f"rpm: the payload is not readable gzip ({error})") from error
    if not payload:
        raise PackageError("rpm: the payload is empty")
    if len(payload) > MAX_RPM_PAYLOAD:
        raise PackageError("rpm: the payload is too large")
    return payload


def elf_end(image: bytes, file_size: int) -> int:
    """Where the ELF runtime at the front of an AppImage ends (the squashfs starts)."""
    if image[:4] != b"\x7fELF" or len(image) < 64 or image[4] != 2:
        raise PackageError("AppImage: not a 64-bit ELF file")
    order = "<" if image[5] == 1 else ">"
    shoff, = struct.unpack(order + "Q", image[40:48])
    shentsize, shnum = struct.unpack(order + "HH", image[58:62])
    end = shoff + shentsize * shnum
    if not 0 < end < file_size:
        raise PackageError("AppImage: ELF section table is outside the file")
    return end


def open_appimage(image_path: Path, work: Path, pro_files) -> Opened:
    with image_path.open("rb") as image:
        offset = elf_end(image.read(64), image_path.stat().st_size)
    listing = run(["unsquashfs", "-o", str(offset), "-ll", str(image_path)]).stdout.splitlines()
    entries = []
    for line in listing:
        columns = line.split(None, 5)
        if len(columns) == 6 and columns[0][0] in "d-l" and columns[5].startswith("squashfs-root"):
            path = columns[5].split(" -> ")[0][len("squashfs-root"):] or "/"
            entries.append((path, columns[0][0] == "d"))
    root = work / "appimage"
    wanted = ["usr/bin/alcedo-desktop", "usr/share/applications/alcedo-desktop.desktop"]
    run(["unsquashfs", "-o", str(offset), "-no-progress", "-d", str(root), str(image_path), *wanted])
    return Opened(entries, root, [])


# --- content checks ------------------------------------------------------

def check_desktop_files(root: Path, real: str | None, stub: str | None) -> list[str]:
    problems = []
    for relative, kind in ((real, "real"), (stub, "stub")):
        if relative is None:
            continue
        file = root / relative.lstrip("/")
        if not file.is_file():
            problems.append(f"{relative} is missing")
            continue
        done = subprocess.run(["desktop-file-validate", str(file)], capture_output=True, text=True, check=False)
        if done.returncode != 0:
            problems.append(f"{relative}: {done.stdout.strip() or done.stderr.strip()}")
        text = file.read_text()
        if kind == "real":
            for line in ("MimeType=x-scheme-handler/mailto;", "Exec=alcedo-desktop %u", f"Icon={APP_ID}"):
                if line not in text.splitlines():
                    problems.append(f"{relative} lacks {line!r}")
        else:
            for line in ("NoDisplay=true", "Hidden=true"):
                if line not in text.splitlines():
                    problems.append(f"{relative} lacks {line!r}")
    return problems


def check_markers(binary: Path) -> list[str]:
    if not binary.is_file():
        return [f"{binary}: the program is missing"]
    done = subprocess.run(
        ["bash", str(DESKTOP / "e2e" / "check-release.sh"), "--bundled", str(binary)],
        capture_output=True, text=True, check=False,
    )
    return [] if done.returncode == 0 else [done.stdout.strip() + done.stderr.strip()]


def check_locales(entries) -> list[str]:
    have = {PurePosixPath(p).parts[-3] for p, _ in entries if p.endswith("/LC_MESSAGES/alcedo.mo")}
    missing = {"de", "es", "fr", "it"} - have
    return [f"no engine catalogue for {', '.join(sorted(missing))}"] if missing else []


@dataclass
class Kind:
    label: str
    pattern: str
    opener: object
    allowed: list
    library_roots: list
    desktop_files: tuple  # (real, stub) paths below the extracted root
    binary: str
    pro_exempt_roots: tuple = ()  # see PRO_EXEMPT_ROOTS


KINDS = [
    Kind("deb", "deb/*.deb", open_deb, DEB_RPM_ALLOWED + DEB_ONLY_ALLOWED, [],
         ("/usr/share/applications/dev.alcedo.Desktop.desktop", "/usr/share/applications/alcedo-desktop.desktop"),
         "/usr/bin/alcedo-desktop"),
    Kind("rpm", "rpm/*.rpm", open_rpm, DEB_RPM_ALLOWED, [],
         ("/usr/share/applications/dev.alcedo.Desktop.desktop", "/usr/share/applications/alcedo-desktop.desktop"),
         "/usr/bin/alcedo-desktop"),
    Kind("AppImage", "appimage/*.AppImage", open_appimage, APPIMAGE_ALLOWED, APPIMAGE_LIBRARY_ROOTS,
         ("/usr/share/applications/alcedo-desktop.desktop", None), "/usr/bin/alcedo-desktop",
         PRO_EXEMPT_ROOTS),
]


def check_package(kind: Kind, package: Path, work: Path, pro_files) -> list[str]:
    opened = kind.opener(package, work, pro_files)
    pro_files = {f for f in pro_files if not f.startswith(kind.pro_exempt_roots)}
    allowed = allowed_matcher(kind.allowed, kind.library_roots)
    problems = opened.problems + check_paths(opened.entries, allowed, pro_files)
    problems += check_locales(opened.entries)
    problems += check_desktop_files(opened.root, *kind.desktop_files)
    problems += check_markers(opened.root / kind.binary.lstrip("/"))
    return problems


def main(argv: list[str]) -> int:
    bundle = Path(argv[1] if len(argv) > 1 else DESKTOP / "src-tauri/target/release/bundle").resolve()
    if str(bundle).startswith("/tmp/"):
        print("check_packages: BUNDLE_DIR must not be under /tmp", file=sys.stderr)
        return 2
    work = Path(tempfile.mkdtemp(prefix="check-packages-", dir=bundle.parent))
    pro_files = alcedo_pro_files()
    failed = False
    try:
        for kind in KINDS:
            found = sorted(bundle.glob(kind.pattern))
            if len(found) != 1:
                print(f"FAILED {kind.label}: expected one package at {bundle / kind.pattern}, found {len(found)}")
                failed = True
                continue
            try:
                problems = check_package(kind, found[0], work, pro_files)
            except (PackageError, subprocess.CalledProcessError, OSError) as error:
                problems = [f"could not be read: {error}"]
            print(f"{'FAILED' if problems else 'ok'} {kind.label}: {found[0].name}")
            for problem in problems:
                print(f"  {problem}")
            failed |= bool(problems)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
