"""Tests for check_packages.py. Run: python3 -I -m unittest discover -s scripts -p 'test_*.py'"""

import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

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


GOOD = {
    1000: (6, "alcedo-desktop"), 1001: (6, "1.0.25"), 1002: (6, "1"), 1022: (6, "x86_64"),
    1049: (8, ["libgmp.so.10()(64bit)"]),
    1116: (4, [0, 1]), 1117: (8, ["alcedo-desktop", "alcedo.desktop"]),
    1118: (8, ["/usr/bin/", "/usr/share/applications/"]),
}


class RpmReader(unittest.TestCase):
    def test_reads_names_and_full_paths(self):
        info = cp.read_rpm(rpm(GOOD))
        self.assertEqual(info.tags[1000], "alcedo-desktop")
        self.assertEqual(info.paths, ["/usr/bin/alcedo-desktop", "/usr/share/applications/alcedo.desktop"])
        self.assertEqual(cp.check_rpm_tags(info), [])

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
                           (1049, (4, [1])), (1000, (4, [1]))):
            with self.subTest(tag=tag), self.assertRaises(cp.PackageError):
                cp.read_rpm(rpm({**GOOD, tag: wrong}))

    def test_a_bad_payload_is_a_package_error(self):
        main = {**GOOD, 1125: (6, "gzip")}
        with tempfile.TemporaryDirectory() as work:
            for payload in (b"", b"\x1f\x8b\x08\0not gzip", b"plain bytes"):
                package = Path(work) / "x.rpm"
                package.write_bytes(rpm(main) + payload)
                with self.subTest(payload=payload), self.assertRaises(cp.PackageError):
                    cp.open_rpm(package, Path(work) / f"out{len(payload)}", set())

    def test_flags_every_kind_of_scriptlet(self):
        scriptlets = {1065: (8, ["echo"]), 1079: (6, "echo"), 1151: (6, "echo"), 1152: (6, "echo"),
                      5066: (8, ["echo"]), 5076: (8, ["echo"]), 5103: (6, "echo"), 5104: (6, "echo")}
        for tag, value in scriptlets.items():
            with self.subTest(tag=tag):
                self.assertEqual(len(cp.check_rpm_tags(cp.read_rpm(rpm({**GOOD, tag: value})))), 1)

    def test_flags_a_scriptlet_and_a_wrong_name(self):
        bad = {**GOOD, 1000: (6, "alcedo"), 1024: (6, "echo hi")}
        problems = cp.check_rpm_tags(cp.read_rpm(rpm(bad)))
        self.assertEqual(len(problems), 2)


class PathRules(unittest.TestCase):
    def setUp(self):
        self.allowed = cp.allowed_matcher(cp.DEB_RPM_ALLOWED)

    def test_a_path_outside_the_allow_list_is_reported(self):
        problems = cp.check_paths([("/usr/share/locale/de/LC_MESSAGES/alcedo.mo", False)], self.allowed, set())
        self.assertEqual(problems, ["/usr/share/locale/de/LC_MESSAGES/alcedo.mo: not on the allow-list"])

    def test_a_file_alcedo_pro_owns_is_reported(self):
        pro = {"/usr/share/applications/dev.alcedo.Mail.desktop"}
        problems = cp.check_paths([("/usr/share/applications/dev.alcedo.Mail.desktop", False)], self.allowed, pro)
        self.assertEqual(problems, ["/usr/share/applications/dev.alcedo.Mail.desktop: owned by alcedo-pro"])

    def test_listed_files_and_the_folders_leading_to_them_pass(self):
        entries = [
            ("/usr/lib/alcedo-desktop/locale/de/LC_MESSAGES/alcedo.mo", False),
            ("/usr/lib/alcedo-desktop/locale/de/LC_MESSAGES", True),
            ("/usr/bin/alcedo-desktop", False),
            ("/usr", True),
        ]
        self.assertEqual(cp.check_paths(entries, self.allowed, set()), [])

    def test_a_sibling_name_or_deeper_path_is_not_allowed(self):
        entries = [("/usr/bin/alcedo", False), ("/usr/lib/alcedo-desktop/locale/de/x/alcedo.mo", False)]
        self.assertEqual(len(cp.check_paths(entries, self.allowed, set())), 2)


@unittest.skipUnless(shutil.which("dpkg-deb"), "needs dpkg-deb")
class DebReader(unittest.TestCase):
    def test_reads_a_deb_whose_path_has_a_space_and_a_dollar(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp) / "a b $HOME"
            tree = folder / "tree"
            (tree / "DEBIAN").mkdir(parents=True)
            (tree / "DEBIAN" / "control").write_text(
                "Package: alcedo-desktop\nVersion: 1.0.25\nArchitecture: amd64\n"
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
            opened = cp.open_deb(deb, folder / "work", set())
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


if __name__ == "__main__":
    unittest.main()
