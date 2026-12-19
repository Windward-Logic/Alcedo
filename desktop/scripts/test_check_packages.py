"""Tests for check_packages.py. Run: python3 -I -m unittest discover -s scripts -p 'test_*.py'"""

import contextlib
import io
import json
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_packages as cp  # noqa: E402


def header(entries, signature=False):
    """Build an rpm header from {tag: (type, value)}; strings are lists for arrays."""
    store, index = b"", b""
    for tag, (kind, value) in sorted(entries.items()):
        if kind == 4:
            data, count = b"".join(struct.pack(">I", v) for v in value), len(value)
        elif kind == 6:
            data, count = value.encode() + b"\0", 1
        else:
            data, count = b"".join(v.encode() + b"\0" for v in value), len(value)
        index += struct.pack(">IIII", tag, kind, len(store), count)
        store += data
    out = b"\x8e\xad\xe8\x01\0\0\0\0" + struct.pack(">II", len(entries), len(store)) + index + store
    return out + (b"\0" * (-len(out) % 8) if signature else b"")


def rpm(main_entries):
    return b"\xed\xab\xee\xdb" + b"\0" * 92 + header({62: (4, [1])}, signature=True) + header(main_entries)


# The released version, from the app's own config: a bump needs no edit here.
TAURI_CONF = Path(__file__).resolve().parents[1] / "src-tauri" / "tauri.conf.json"
VERSION = json.loads(TAURI_CONF.read_text(encoding="utf-8"))["version"]

GOOD = {
    1000: (6, "alcedo-desktop"), 1001: (6, VERSION), 1002: (6, "1"), 1022: (6, "x86_64"),
    1049: (8, ["libgmp.so.10()(64bit)"]),
    1116: (4, [0, 1]), 1117: (8, ["alcedo-desktop", "alcedo.desktop"]),
    1118: (8, ["/usr/bin/", "/usr/share/applications/"]),
}


def public():
    return cp.load_profile(cp.DEFAULT_PROFILE)


class RpmReader(unittest.TestCase):
    def test_reads_names_and_full_paths(self):
        info = cp.read_rpm(rpm(GOOD))
        self.assertEqual(info.tags[1000], "alcedo-desktop")
        self.assertEqual(info.paths, ["/usr/bin/alcedo-desktop", "/usr/share/applications/alcedo.desktop"])
        self.assertEqual(cp.check_rpm_tags(info, public()), [])

    def test_rejects_every_truncation_without_crashing(self):
        data = rpm(GOOD)
        for cut in range(len(data) - 1):
            with self.assertRaises(cp.PackageError, msg=f"cut at {cut}"):
                cp.read_rpm(data[:cut])

    def test_rejects_an_offset_past_the_data(self):
        data = bytearray(rpm({1000: (6, "x")}))
        # The one index entry of the main header: set its offset far past the store.
        position = data.rindex(struct.pack(">IIII", 1000, 6, 0, 1))
        data[position + 8:position + 12] = struct.pack(">I", 0xFFFFFF00)
        with self.assertRaises(cp.PackageError):
            cp.read_rpm(bytes(data))

    def test_rejects_a_folder_index_past_the_folder_list(self):
        bad = {**GOOD, 1116: (4, [0, 7])}
        with self.assertRaises(cp.PackageError):
            cp.read_rpm(rpm(bad))

    def test_rejects_tags_of_the_wrong_type(self):
        for tag, wrong in ((1118, (4, [1, 2])), (1117, (4, [1, 2])), (1116, (8, ["a", "b"])),
                           (1049, (4, [1])), (1000, (4, [1])),
                           (1047, (4, [1])), (1054, (4, [1])), (1090, (4, [1])),
                           (1053, (8, ["a"])), (1112, (8, ["a"])), (1114, (8, ["a"]))):
            with self.subTest(tag=tag), self.assertRaises(cp.PackageError):
                cp.read_rpm(rpm({**GOOD, tag: wrong}))

    def test_a_bad_payload_is_a_package_error(self):
        main = {**GOOD, 1125: (6, "gzip")}
        with tempfile.TemporaryDirectory() as work:
            for payload in (b"", b"\x1f\x8b\x08\0not gzip", b"plain bytes"):
                package = Path(work) / "x.rpm"
                package.write_bytes(rpm(main) + payload)
                with self.subTest(payload=payload), self.assertRaises(cp.PackageError):
                    cp.open_rpm(package, Path(work) / f"out{len(payload)}", public())

    def test_flags_every_kind_of_scriptlet(self):
        scriptlets = {1065: (8, ["echo"]), 1079: (6, "echo"), 1151: (6, "echo"), 1152: (6, "echo"),
                      5066: (8, ["echo"]), 5076: (8, ["echo"]), 5103: (6, "echo"), 5104: (6, "echo")}
        for tag, value in scriptlets.items():
            with self.subTest(tag=tag):
                self.assertEqual(len(cp.check_rpm_tags(cp.read_rpm(rpm({**GOOD, tag: value})), public())), 1)

    def test_flags_a_scriptlet_and_a_wrong_name(self):
        bad = {**GOOD, 1000: (6, "alcedo"), 1024: (6, "echo hi")}
        problems = cp.check_rpm_tags(cp.read_rpm(rpm(bad)), public())
        self.assertEqual(len(problems), 2)


class PathRules(unittest.TestCase):
    def setUp(self):
        self.allowed = cp.allowed_matcher(public().deb_rpm_paths)
        self.owner = public().no_shared_paths_with

    def test_a_path_outside_the_allow_list_is_reported(self):
        problems = cp.check_paths([("/usr/share/locale/de/LC_MESSAGES/alcedo.mo", False)], self.allowed, set(), self.owner)
        self.assertEqual(problems, ["/usr/share/locale/de/LC_MESSAGES/alcedo.mo: not on the allow-list"])

    def test_a_file_alcedo_pro_owns_is_reported(self):
        pro = {"/usr/share/applications/email.alcedo.Mail.desktop"}
        problems = cp.check_paths([("/usr/share/applications/email.alcedo.Mail.desktop", False)], self.allowed, pro, self.owner)
        self.assertEqual(problems, ["/usr/share/applications/email.alcedo.Mail.desktop: owned by alcedo-pro"])

    def test_listed_files_and_the_folders_leading_to_them_pass(self):
        entries = [
            ("/usr/lib/alcedo-desktop/locale/de/LC_MESSAGES/alcedo.mo", False),
            ("/usr/lib/alcedo-desktop/locale/de/LC_MESSAGES", True),
            ("/usr/bin/alcedo-desktop", False),
            ("/usr", True),
        ]
        self.assertEqual(cp.check_paths(entries, self.allowed, set(), self.owner), [])

    def test_a_sibling_name_or_deeper_path_is_not_allowed(self):
        entries = [("/usr/bin/alcedo", False), ("/usr/lib/alcedo-desktop/locale/de/x/alcedo.mo", False)]
        self.assertEqual(len(cp.check_paths(entries, self.allowed, set(), self.owner)), 2)


@unittest.skipUnless(shutil.which("dpkg-deb"), "needs dpkg-deb")
class DebReader(unittest.TestCase):
    def test_reads_a_deb_whose_path_has_a_space_and_a_dollar(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp) / "a b $HOME"
            tree = folder / "tree"
            (tree / "DEBIAN").mkdir(parents=True)
            (tree / "DEBIAN" / "control").write_text(
                f"Package: alcedo-desktop\nVersion: {VERSION}\nArchitecture: amd64\n"
                "Maintainer: test\nDescription: test\n"
            )
            (tree / "DEBIAN" / "postinst").write_text("#!/bin/sh\n")
            (tree / "DEBIAN" / "postinst").chmod(0o755)
            (tree / "usr" / "bin").mkdir(parents=True)
            (tree / "usr" / "bin" / "alcedo-desktop").write_text("x")
            deb = folder / "x.deb"
            subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(tree), str(deb)],
                           check=True, capture_output=True)
            (folder / "work").mkdir()
            opened = cp.open_deb(deb, folder / "work", public())
        self.assertIn(("/usr/bin/alcedo-desktop", False), opened.entries)
        self.assertTrue(any("postinst" in problem for problem in opened.problems), opened.problems)


class ElfEnd(unittest.TestCase):
    def test_reads_the_end_of_the_section_table_and_rejects_one_past_the_file(self):
        elf = bytearray(64)
        elf[:5] = b"\x7fELF\x02"
        elf[5] = 1
        struct.pack_into("<Q", elf, 40, 900)
        struct.pack_into("<HH", elf, 58, 64, 10)
        self.assertEqual(cp.elf_end(bytes(elf), 5000), 1540)
        with self.assertRaises(cp.PackageError):
            cp.elf_end(bytes(elf), 1000)


class DefaultProfile(unittest.TestCase):
    def test_the_default_profile_holds_what_the_script_held_before(self):
        app = "/usr/share/applications/"
        icons = "/usr/share/icons/hicolor/"
        data = "/usr/lib/alcedo-desktop/"
        self.assertEqual(public(), cp.Profile(
            name="alcedo-desktop",
            version=VERSION,
            app_id="email.alcedo.Desktop",
            binary="/usr/bin/alcedo-desktop",
            deb_rpm_desktop_file=app + "email.alcedo.Desktop.desktop",
            deb_rpm_hidden_desktop_file=app + "alcedo-desktop.desktop",
            appimage_desktop_file=app + "alcedo-desktop.desktop",
            deb_depends=("libnettle8t64 | libnettle8", "libgmp10", "libdbus-1-3"),
            rpm_requires=("libgmp",),
            catalogues=("alcedo",),
            deb_rpm_paths=(
                "/usr/bin/alcedo-desktop",
                app + "email.alcedo.Desktop.desktop",
                app + "alcedo-desktop.desktop",
                icons + "256x256/apps/email.alcedo.Desktop.png",
                icons + "256x256/apps/alcedo-desktop.png",
                icons + "scalable/apps/email.alcedo.Desktop.svg",
                data + "locale/*/LC_MESSAGES/alcedo.mo",
                data + "THIRD-PARTY-LICENSES.txt",
                data + "gstreamer-1.0/libgsttauriasset.so",
            ),
            deb_only_paths=("/usr/share/doc/alcedo-desktop/copyright",),
            appimage_paths=(
                "/AppRun",
                "/AppRun.wrapped",
                "/email.alcedo.Desktop.png",
                "/.DirIcon",
                "/alcedo-desktop.desktop",
                "/alcedo-desktop.png",
                "/usr/bin/alcedo-desktop",
                app + "alcedo-desktop.desktop",
                icons + "256x256/apps/email.alcedo.Desktop.png",
                icons + "256x256/apps/alcedo-desktop.png",
                data + "locale/*/LC_MESSAGES/alcedo.mo",
                data + "THIRD-PARTY-LICENSES.txt",
                icons + "*/apps",
                "/usr/share/pixmaps",
            ),
            no_shared_paths_with="alcedo-pro",
        ))


# A made-up product that replaces another one and sets every optional key.
EXAMPLE_LIBRARY = "/usr/lib/example-mail/libexample.so.1"
EXAMPLE_PROFILE = {
    "name": "example-mail",
    "version": "2.0.0",
    "tauri_config": "app.conf.json",
    "binary": "/usr/bin/example-mail",
    "deb_rpm_desktop_file": "/usr/share/applications/{app_id}.desktop",
    "deb_rpm_hidden_desktop_file": "/usr/share/applications/example-mail.desktop",
    "appimage_desktop_file": "/usr/share/applications/{app_id}.desktop",
    "deb_depends": ["libexample1"],
    "rpm_requires": ["libexample"],
    "catalogues": ["example"],
    "deb_rpm_paths": [
        "/usr/bin/example-mail",
        "/usr/share/applications/{app_id}.desktop",
        "/usr/share/applications/example-mail.desktop",
        "/usr/lib/example-mail/locale/*/LC_MESSAGES/example.mo",
    ],
    "deb_only_paths": [],
    "appimage_paths": [
        "/usr/bin/example-mail",
        "/usr/share/applications/{app_id}.desktop",
        "/usr/share/applications/example-mail.desktop",
        "/usr/lib/example-mail/locale/*/LC_MESSAGES/example.mo",
    ],
    "deb_rpm_library": EXAMPLE_LIBRARY,
    "appimage_library": EXAMPLE_LIBRARY,
    "conflicts": ["example-free"],
    "replaces": ["example-free"],
    "provides": ["example-free"],
    "no_shared_paths_with": "other-pkg",
}
EXAMPLE_CONTROL = {
    "Package": "example-mail", "Version": "2.0.0", "Architecture": "amd64", "Depends": "libexample1",
    "Conflicts": "example-free", "Replaces": "example-free", "Provides": "example-free",
    "Maintainer": "test", "Description": "test",
}
ENTRY = "[Desktop Entry]\nType=Application\nName=Example\nExec=example-mail %u\n"
EXAMPLE_FILES = {
    "/usr/bin/example-mail": "x",
    "/usr/share/applications/org.example.Mail.desktop":
        ENTRY + "Icon=org.example.Mail\nMimeType=x-scheme-handler/mailto;\n",
    "/usr/share/applications/example-mail.desktop": ENTRY + "NoDisplay=true\nHidden=true\n",
    EXAMPLE_LIBRARY: "library",
    **{f"/usr/lib/example-mail/locale/{language}/LC_MESSAGES/example.mo": "x"
       for language in ("de", "es", "fr", "it")},
}


def write_profile(folder: Path, profile: dict) -> Path:
    (folder / "app.conf.json").write_text(json.dumps({"identifier": "org.example.Mail"}), encoding="utf-8")
    path = folder / "example.profile.json"
    path.write_text(json.dumps(profile), encoding="utf-8")
    return path


def example_profile(folder: Path):
    return cp.load_profile(write_profile(folder, EXAMPLE_PROFILE))


def plant_tree(tree: Path, files: dict) -> None:
    for name, content in files.items():
        if content is None:
            continue
        file = tree / name.lstrip("/")
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content, encoding="utf-8")


def problems_of(label: str, package: Path, work: Path, profile, shared_files=frozenset()):
    kind = next(k for k in cp.package_kinds(profile) if k.label == label)
    work.mkdir()
    return cp.check_package(kind, package, work, profile, shared_files)


LIBRARY_MISSING = f"the bundled library {EXAMPLE_LIBRARY} is missing or is not a regular file"


@unittest.skipUnless(shutil.which("dpkg-deb") and shutil.which("desktop-file-validate"),
                     "needs dpkg-deb and desktop-file-validate")
class PlantedDeb(unittest.TestCase):
    # (case, changed files, changed control fields, files the other package owns, problems)
    CASES = (
        ("a complete package", {}, {}, set(), []),
        ("a path outside the allow-list", {"/usr/bin/stray": "x"}, {}, set(),
         ["/usr/bin/stray: not on the allow-list"]),
        ("a missing library", {EXAMPLE_LIBRARY: None}, {}, set(), [LIBRARY_MISSING]),
        ("a missing Conflicts line", {}, {"Conflicts": None}, set(),
         ["deb Conflicts does not name 'example-free' without a version"]),
        ("a Replaces with a version limit", {}, {"Replaces": "example-free (<< 1.0)"}, set(),
         ["deb Replaces does not name 'example-free' without a version"]),
        ("a Provides of a longer name", {}, {"Provides": "example-free-extra"}, set(),
         ["deb Provides does not name 'example-free' without a version"]),
        ("a path the other package owns", {}, {}, {"/usr/bin/example-mail"},
         ["/usr/bin/example-mail: owned by other-pkg"]),
        ("a wrong version", {}, {"Version": "1.9.9"}, set(), ["deb Version is '1.9.9', expected '2.0.0'"]),
    )

    def test_each_planted_fault_is_the_one_problem_reported(self):
        for case, files, fields, shared, expected in self.CASES:
            with self.subTest(case), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                profile = example_profile(folder)
                tree = folder / "tree"
                plant_tree(tree, {**EXAMPLE_FILES, **files})
                control = {**EXAMPLE_CONTROL, **fields}
                (tree / "DEBIAN").mkdir()
                (tree / "DEBIAN" / "control").write_text(
                    "".join(f"{key}: {value}\n" for key, value in control.items() if value is not None),
                    encoding="utf-8",
                )
                deb = folder / "x.deb"
                subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(tree), str(deb)],
                               check=True, capture_output=True)
                self.assertEqual(problems_of("deb", deb, folder / "work", profile, shared), expected)


@unittest.skipUnless(all(map(shutil.which, ("mksquashfs", "unsquashfs", "desktop-file-validate"))),
                     "needs squashfs-tools and desktop-file-validate")
class PlantedAppImage(unittest.TestCase):
    def test_the_library_is_looked_for_inside_the_image(self):
        # A 64-byte ELF header whose empty section table ends the "runtime" at byte 64.
        runtime = bytearray(64)
        runtime[:6] = b"\x7fELF\x02\x01"
        struct.pack_into("<Q", runtime, 40, 64)
        for library, expected in (("library", []), (None, [LIBRARY_MISSING])):
            with self.subTest(library=library), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                profile = example_profile(folder)
                plant_tree(folder / "tree", {**EXAMPLE_FILES, EXAMPLE_LIBRARY: library})
                squashfs = folder / "x.squashfs"
                subprocess.run(["mksquashfs", str(folder / "tree"), str(squashfs), "-noappend"],
                               check=True, capture_output=True)
                image = folder / "x.AppImage"
                image.write_bytes(bytes(runtime) + squashfs.read_bytes())
                self.assertEqual(problems_of("AppImage", image, folder / "work", profile), expected)


class RpmAgainstAProfile(unittest.TestCase):
    MAIN = {
        1000: (6, "example-mail"), 1001: (6, "2.0.0"), 1002: (6, "1"), 1022: (6, "x86_64"),
        1049: (8, ["libexample.so.1()(64bit)"]),
        1047: (8, ["example-mail", "example-free"]), 1112: (4, [8, 0]),
        1054: (8, ["example-free"]), 1053: (4, [0]),
        1090: (8, ["example-free"]), 1114: (4, [0]),
    }

    def test_each_missing_requirement_or_relation_is_reported(self):
        cases = (
            ("complete", {}, []),
            ("no Requires", {1049: None}, ["rpm requires no libexample"]),
            ("no Obsoletes", {1090: None, 1114: None},
             ["rpm Obsoletes does not name 'example-free' without a version"]),
            ("a versioned Conflicts", {1053: (4, [2])},
             ["rpm Conflicts does not name 'example-free' without a version"]),
            ("only its own Provides", {1047: (8, ["example-mail"]), 1112: (4, [8])},
             ["rpm Provides does not name 'example-free' without a version"]),
        )
        with tempfile.TemporaryDirectory() as temp:
            profile = example_profile(Path(temp))
        for case, changes, expected in cases:
            tags = {tag: value for tag, value in {**self.MAIN, **changes}.items() if value is not None}
            with self.subTest(case):
                self.assertEqual(cp.check_rpm_tags(cp.read_rpm(rpm(tags)), profile), expected)


class ProfileFile(unittest.TestCase):
    def test_a_profile_that_would_drop_a_check_is_refused(self):
        without = {key: value for key, value in EXAMPLE_PROFILE.items() if key != "version"}
        cases = (
            ("a misspelt key", {**EXAMPLE_PROFILE, "conflict": ["x"]}, "unknown key: conflict"),
            ("a missing key", without, "missing key: version"),
            ("text for a list", {**EXAMPLE_PROFILE, "conflicts": "example-free"}, "conflicts has a wrong value"),
            ("a relative path", {**EXAMPLE_PROFILE, "deb_rpm_paths": ["usr/bin/x"]},
             "deb_rpm_paths has a wrong value"),
            ("an option as package", {**EXAMPLE_PROFILE, "no_shared_paths_with": "--all"},
             "no_shared_paths_with has a wrong value"),
            ("two app ids", {**EXAMPLE_PROFILE, "app_id": "org.example.Other"}, "exactly one of"),
            ("no config file", {**EXAMPLE_PROFILE, "tauri_config": "none.json"}, "not readable JSON"),
            ("a list, not an object", [], "does not hold a JSON object"),
        )
        for case, profile, message in cases:
            with self.subTest(case), tempfile.TemporaryDirectory() as temp:
                with self.assertRaisesRegex(cp.ProfileError, message):
                    cp.load_profile(write_profile(Path(temp), profile))

    def test_a_refused_profile_ends_the_run_with_exit_2(self):
        errors = io.StringIO()
        with tempfile.TemporaryDirectory() as temp, contextlib.redirect_stderr(errors):
            profile = write_profile(Path(temp), {})
            # Never opened: the profile is refused first. Not under /tmp, which is refused too.
            bundle = str(Path(__file__).resolve().parent / "no-bundle")
            code = cp.main(["check_packages.py", "--profile", str(profile), bundle])
        self.assertEqual(code, 2)
        self.assertIn("missing key", errors.getvalue())

    def test_the_files_of_the_named_package_are_the_shared_ones(self):
        listing = subprocess.CompletedProcess([], 0, "/usr/bin/thing\n")
        with mock.patch.object(cp.subprocess, "run", return_value=listing) as run:
            self.assertEqual(cp.installed_files("other-pkg"), {"/usr/bin/thing"})
        self.assertEqual(run.call_args.args[0], ["dpkg", "-L", "other-pkg"])


if __name__ == "__main__":
    unittest.main()
