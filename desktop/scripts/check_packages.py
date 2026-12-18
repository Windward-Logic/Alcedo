#!/usr/bin/env python3
"""Inspect the Linux packages `bundle-linux.sh` built. Nothing is installed or run.

Usage: check_packages.py [--profile FILE] [BUNDLE_DIR]

What one product's packages must hold is data: a profile (JSON; `Profile`
lists its keys). The default is `packaging/alcedo-desktop.profile.json`.

For the .deb, .rpm and AppImage under BUNDLE_DIR (default
src-tauri/target/release/bundle) it checks that:
  * every path is on the profile's allow-list and none is a file that the
    profile's `no_shared_paths_with` package owns (`dpkg -L`, when installed);
  * the package name, version and architecture are right, the Depends and the
    Conflicts, Replaces and Provides the profile asks for are there, and there
    are no maintainer scripts;
  * the bundled library, when the profile names one, is in the package;
  * the real and the hidden `.desktop` files are as expected and pass
    `desktop-file-validate`;
  * `check-release.sh --bundled` finds no test-only marker in the program.

How each package is read: .deb with `dpkg-deb`; .rpm with the header reader
below (every offset bounds-checked) and `cpio` for the payload; AppImage with
`unsquashfs -o <end of the ELF runtime>`, because `--appimage-extract` would
run the runtime. Extracted files go to a folder under BUNDLE_DIR's parent
(never /tmp) that is removed afterwards.
"""

import argparse
import gzip
import io
import json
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
DEFAULT_PROFILE = DESKTOP / "packaging" / "alcedo-desktop.profile.json"
# Folders whose whole content linuxdeploy gathers (libraries and what the
# GTK and WebKit plugins ship). They hold no Alcedo-owned name.
APPIMAGE_LIBRARY_ROOTS = ("/usr/lib/", "/usr/lib64/", "/usr/libexec/", "/usr/share/doc/", "/usr/share/glib-2.0/", "/apprun-hooks/")
# linuxdeploy's GTK plugin copies the build machine's whole GLib schema folder
# into the AppImage, so on a machine that has the profile's
# `no_shared_paths_with` package installed its schemas come along. They are
# inside the image and never installed, so they are not a collision.
APPIMAGE_SHARED_EXEMPT_ROOTS = ("/usr/share/glib-2.0/schemas/",)
# The languages every catalogue a profile names must cover.
LANGUAGES = ("de", "es", "fr", "it")
# rpm has no "Replaces"; "Obsoletes" does that job. Relation: (field label,
# names tag, flags tag).
RPM_RELATIONS = {
    "conflicts": ("Conflicts", 1054, 1053),
    "replaces": ("Obsoletes", 1090, 1114),
    "provides": ("Provides", 1047, 1112),
}
DEB_RELATIONS = {"conflicts": "Conflicts", "replaces": "Replaces", "provides": "Provides"}
# RPMSENSE_LESS | RPMSENSE_GREATER | RPMSENSE_EQUAL: the relation has a version limit.
RPM_VERSION_SENSE = 0x0E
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
RPM_STRING_LIST_TAGS = (1047, 1049, 1054, 1090, 1117, 1118)
RPM_INT_LIST_TAGS = (1053, 1112, 1114, 1116)


class PackageError(Exception):
    """A package is wrong, or a file we read is not what it claims to be."""


class ProfileError(Exception):
    """A profile file cannot be used."""


# --- profile -------------------------------------------------------------

@dataclass(frozen=True)
class Profile:
    """What one product's Linux packages must hold. Paths are as installed.

    A profile file has these keys (those with a default may be left out),
    except that `app_id` may be replaced by `tauri_config`: a tauri.conf.json,
    relative to the profile's own folder, whose `identifier` is the app id.
    `{app_id}` in any value stands for it.
    """
    name: str  # the package name
    version: str
    app_id: str
    binary: str  # the program
    deb_rpm_desktop_file: str  # what desktops show for the app
    deb_rpm_hidden_desktop_file: str  # the bundler's own entry, kept hidden
    appimage_desktop_file: str
    deb_rpm_paths: tuple  # allowed paths; `*` stands for one path segment
    deb_only_paths: tuple
    appimage_paths: tuple  # with the empty folders the bundler makes for icon sizes it has no icon for
    deb_depends: tuple  # each must be in the deb's Depends field
    rpm_requires: tuple  # each must be part of a name the rpm requires
    catalogues: tuple  # gettext domains the packages carry, in every language
    deb_rpm_library: str | None = None  # a library the package must carry
    appimage_library: str | None = None
    conflicts: tuple = ()  # package names, each without a version limit
    replaces: tuple = ()
    provides: tuple = ()
    no_shared_paths_with: str | None = None  # an installed package's name


def _is_text(value) -> bool:
    return isinstance(value, str) and value != ""


def _is_path(value) -> bool:
    return _is_text(value) and value.startswith("/") and value != "/"


def _is_package_name(value) -> bool:
    return _is_text(value) and re.fullmatch(r"[a-z0-9][a-z0-9+.-]+", value) is not None


def _list_of(is_item):
    return lambda value: isinstance(value, list) and all(map(is_item, value))


REQUIRED_KEYS = {
    "name": _is_package_name,
    "version": _is_text,
    "binary": _is_path,
    "deb_rpm_desktop_file": _is_path,
    "deb_rpm_hidden_desktop_file": _is_path,
    "appimage_desktop_file": _is_path,
    "deb_rpm_paths": _list_of(_is_path),
    "deb_only_paths": _list_of(_is_path),
    "appimage_paths": _list_of(_is_path),
    "deb_depends": _list_of(_is_text),
    "rpm_requires": _list_of(_is_text),
    "catalogues": _list_of(_is_text),
}
OPTIONAL_KEYS = {
    "app_id": _is_text,
    "tauri_config": _is_text,
    "deb_rpm_library": _is_path,
    "appimage_library": _is_path,
    "conflicts": _list_of(_is_package_name),
    "replaces": _list_of(_is_package_name),
    "provides": _list_of(_is_package_name),
    "no_shared_paths_with": _is_package_name,
}


def _read_json_object(path: Path) -> dict:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise ProfileError(f"{path} is not readable JSON ({error})") from error
    if not isinstance(value, dict):
        raise ProfileError(f"{path} does not hold a JSON object")
    return value


def _check_keys(data: dict) -> None:
    """Refuse what a typo would make: a check that is silently not run."""
    known = REQUIRED_KEYS | OPTIONAL_KEYS
    if unknown := sorted(data.keys() - known.keys()):
        raise ProfileError(f"unknown key: {', '.join(unknown)}")
    if missing := sorted(REQUIRED_KEYS.keys() - data.keys()):
        raise ProfileError(f"missing key: {', '.join(missing)}")
    for key, value in data.items():
        if not known[key](value):
            raise ProfileError(f"{key} has a wrong value: {value!r}")


def _app_id(data: dict, folder: Path) -> str:
    if ("app_id" in data) == ("tauri_config" in data):
        raise ProfileError("exactly one of app_id and tauri_config is needed")
    if "app_id" in data:
        return data["app_id"]
    identifier = _read_json_object(folder / data["tauri_config"]).get("identifier")
    if not _is_text(identifier):
        raise ProfileError(f"{data['tauri_config']} has no identifier")
    return identifier


def load_profile(path: Path) -> Profile:
    data = _read_json_object(path)
    _check_keys(data)
    app_id = _app_id(data, path.parent)

    def filled(value):
        if isinstance(value, list):
            return tuple(filled(item) for item in value)
        return value.replace("{app_id}", app_id)

    values = {key: filled(value) for key, value in data.items() if key not in ("app_id", "tauri_config")}
    return Profile(app_id=app_id, **values)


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


def check_paths(entries, is_allowed, shared_files, owner: str | None) -> list[str]:
    """`entries` are (absolute path, is_dir). Returns one message per bad path."""
    problems = []
    for path, is_dir in entries:
        if not is_dir and path in shared_files:
            problems.append(f"{path}: owned by {owner}")
        elif not is_allowed(path, is_dir):
            problems.append(f"{path}: not on the allow-list")
    return problems


def installed_files(package: str | None) -> set[str]:
    """Files the installed `package` owns; empty when it is not installed (CI)."""
    if package is None:
        return set()
    done = subprocess.run(["dpkg", "-L", package], capture_output=True, text=True, check=False)
    if done.returncode != 0:
        print(f"note: {package} is not installed here; its path collisions are not checked")
        return set()
    return {line for line in done.stdout.splitlines() if line and not Path(line).is_dir()}


# --- package relations ---------------------------------------------------

def check_relations(profile: Profile, labels: dict, names: dict) -> list[str]:
    """`names[relation]` holds what the package names without a version limit."""
    return [
        f"{label} does not name {wanted!r} without a version"
        for relation, label in labels.items()
        for wanted in getattr(profile, relation)
        if wanted not in names[relation]
    ]


def check_deb_relations(fields: dict, profile: Profile) -> list[str]:
    # A version limit or an architecture stays part of the item, so such an item matches no name.
    names = {
        relation: {item.strip() for item in fields.get(key, "").split(",")}
        for relation, key in DEB_RELATIONS.items()
    }
    return check_relations(profile, {r: f"deb {key}" for r, key in DEB_RELATIONS.items()}, names)


def check_rpm_relations(tags: dict, profile: Profile) -> list[str]:
    names = {
        relation: {
            name
            for name, flags in zip(tags.get(name_tag) or [], tags.get(flags_tag) or [])
            if not flags & RPM_VERSION_SENSE
        }
        for relation, (_, name_tag, flags_tag) in RPM_RELATIONS.items()
    }
    return check_relations(profile, {r: f"rpm {entry[0]}" for r, entry in RPM_RELATIONS.items()}, names)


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


def check_rpm_tags(info: RpmInfo, profile: Profile) -> list[str]:
    problems = []
    expected = {1000: profile.name, 1001: profile.version, 1002: "1", 1022: "x86_64"}
    for tag, want in expected.items():
        if info.tags.get(tag) != want:
            problems.append(f"rpm tag {tag} is {info.tags.get(tag)!r}, expected {want!r}")
    for tag, label in SCRIPT_TAGS.items():
        if tag in info.tags:
            problems.append(f"rpm has a {label} script")
    requires = info.tags.get(1049) or []
    for needed in profile.rpm_requires:
        if not any(needed in name for name in requires):
            problems.append(f"rpm requires no {needed}")
    return problems + check_rpm_relations(info.tags, profile)


# --- extraction ----------------------------------------------------------

def run(command: list[str], **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(command, capture_output=True, text=True, check=True, **kwargs)


@dataclass
class Opened:
    """What one package holds, with the files the checks need extracted."""
    entries: list          # (absolute path, is_dir)
    root: Path             # extracted files live under here, by absolute path
    problems: list


def open_deb(deb: Path, work: Path, profile: Profile) -> Opened:
    problems = []
    fields = dict(
        line.split(": ", 1) for line in run(["dpkg-deb", "-f", str(deb)]).stdout.splitlines() if ": " in line
    )
    for key, want in (("Package", profile.name), ("Version", profile.version), ("Architecture", "amd64")):
        if fields.get(key) != want:
            problems.append(f"deb {key} is {fields.get(key)!r}, expected {want!r}")
    for needed in profile.deb_depends:
        if needed not in fields.get("Depends", ""):
            problems.append(f"deb Depends lacks {needed!r}")
    problems += check_deb_relations(fields, profile)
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


def open_rpm(rpm: Path, work: Path, profile: Profile) -> Opened:
    data = rpm.read_bytes()
    info = read_rpm(data)
    problems = check_rpm_tags(info, profile)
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


def open_appimage(image_path: Path, work: Path, profile: Profile) -> Opened:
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
    read = (profile.binary, profile.appimage_desktop_file, profile.appimage_library)
    wanted = [path.lstrip("/") for path in read if path]
    run(["unsquashfs", "-o", str(offset), "-no-progress", "-d", str(root), str(image_path), *wanted])
    return Opened(entries, root, [])


# --- content checks ------------------------------------------------------

def check_library(root: Path, library: str | None) -> list[str]:
    if library is None:
        return []
    file = root / library.lstrip("/")
    # A link would be followed on this machine, not in the installed package.
    if file.is_symlink() or not file.is_file():
        return [f"the bundled library {library} is missing or is not a regular file"]
    return []


def check_desktop_files(root: Path, real: str, hidden: str | None, profile: Profile) -> list[str]:
    problems = []
    for relative, kind in ((real, "real"), (hidden, "hidden")):
        if relative is None:
            continue
        file = root / relative.lstrip("/")
        if not file.is_file():
            problems.append(f"{relative} is missing")
            continue
        done = subprocess.run(["desktop-file-validate", str(file)], capture_output=True, text=True, check=False)
        if done.returncode != 0:
            problems.append(f"{relative}: {done.stdout.strip() or done.stderr.strip()}")
        text = file.read_text(encoding="utf-8")
        if kind == "real":
            program = PurePosixPath(profile.binary).name
            for line in ("MimeType=x-scheme-handler/mailto;", f"Exec={program} %u", f"Icon={profile.app_id}"):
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


def check_locales(entries, catalogues) -> list[str]:
    problems = []
    for domain in catalogues:
        suffix = f"/LC_MESSAGES/{domain}.mo"
        have = {PurePosixPath(p).parts[-3] for p, _ in entries if p.endswith(suffix)}
        if missing := sorted(set(LANGUAGES) - have):
            problems.append(f"no {domain}.mo catalogue for {', '.join(missing)}")
    return problems


@dataclass
class Kind:
    label: str
    pattern: str
    opener: object
    allowed: tuple
    desktop_files: tuple  # (real, hidden or None) paths below the extracted root
    library: str | None
    library_roots: tuple = ()
    shared_exempt_roots: tuple = ()


def package_kinds(profile: Profile) -> list[Kind]:
    deb_rpm_desktop_files = (profile.deb_rpm_desktop_file, profile.deb_rpm_hidden_desktop_file)
    return [
        Kind("deb", "deb/*.deb", open_deb, profile.deb_rpm_paths + profile.deb_only_paths,
             deb_rpm_desktop_files, profile.deb_rpm_library),
        Kind("rpm", "rpm/*.rpm", open_rpm, profile.deb_rpm_paths,
             deb_rpm_desktop_files, profile.deb_rpm_library),
        Kind("AppImage", "appimage/*.AppImage", open_appimage, profile.appimage_paths,
             (profile.appimage_desktop_file, None), profile.appimage_library,
             APPIMAGE_LIBRARY_ROOTS, APPIMAGE_SHARED_EXEMPT_ROOTS),
    ]


def check_package(kind: Kind, package: Path, work: Path, profile: Profile, shared_files) -> list[str]:
    opened = kind.opener(package, work, profile)
    shared_files = {f for f in shared_files if not f.startswith(kind.shared_exempt_roots)}
    library = (kind.library,) if kind.library else ()
    allowed = allowed_matcher(kind.allowed + library, kind.library_roots)
    problems = list(opened.problems)
    problems += check_paths(opened.entries, allowed, shared_files, profile.no_shared_paths_with)
    problems += check_library(opened.root, kind.library)
    problems += check_locales(opened.entries, profile.catalogues)
    problems += check_desktop_files(opened.root, *kind.desktop_files, profile)
    problems += check_markers(opened.root / profile.binary.lstrip("/"))
    return problems


def parse_arguments(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="check_packages.py", description="Inspect built Linux packages.")
    parser.add_argument("--profile", type=Path, default=DEFAULT_PROFILE, help="what the packages must hold")
    parser.add_argument("bundle_dir", nargs="?", type=Path, default=DESKTOP / "src-tauri/target/release/bundle")
    return parser.parse_args(argv[1:])


def main(argv: list[str]) -> int:
    arguments = parse_arguments(argv)
    bundle = arguments.bundle_dir.resolve()
    if str(bundle).startswith("/tmp/"):
        print("check_packages: BUNDLE_DIR must not be under /tmp", file=sys.stderr)
        return 2
    try:
        profile = load_profile(arguments.profile)
    except ProfileError as error:
        print(f"check_packages: {arguments.profile}: {error}", file=sys.stderr)
        return 2
    print(f"profile: {arguments.profile.name} ({profile.name} {profile.version}, {profile.app_id})")
    work = Path(tempfile.mkdtemp(prefix="check-packages-", dir=bundle.parent))
    shared_files = installed_files(profile.no_shared_paths_with)
    failed = False
    try:
        for kind in package_kinds(profile):
            found = sorted(bundle.glob(kind.pattern))
            if len(found) != 1:
                print(f"FAILED {kind.label}: expected one package at {bundle / kind.pattern}, found {len(found)}")
                failed = True
                continue
            try:
                problems = check_package(kind, found[0], work, profile, shared_files)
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
