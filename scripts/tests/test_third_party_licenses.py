"""Behaviour tests for scripts/third-party-licenses.py.

Usage: python3 -m unittest discover -s scripts/tests
"""

import importlib.util
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

SCRIPT = Path(__file__).resolve().parent.parent / "third-party-licenses.py"
SPEC = importlib.util.spec_from_file_location("third_party_licenses", SCRIPT)
tool = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(tool)


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return path


def crate(root, name, source, licence_text):
    folder = root / name
    write(folder / "LICENSE", licence_text)
    return {
        "id": name, "name": name, "version": "1.0.0", "source": source, "license": "MIT",
        "repository": None, "manifest_path": str(folder / "Cargo.toml"),
    }


def metadata(packages):
    """`app` depends on every other package in the list, normally."""
    normal = [{"kind": None}]
    deps = [{"pkg": p["id"], "dep_kinds": normal} for p in packages[1:]]
    nodes = [{"id": packages[0]["id"], "deps": deps}] + [
        {"id": p["id"], "deps": []} for p in packages[1:]
    ]
    return {
        "workspace_members": [packages[0]["id"]],
        "packages": packages,
        "resolve": {"nodes": nodes},
    }


class CargoEntriesTest(unittest.TestCase):
    def test_leaves_out_alcedos_own_path_crates_and_keeps_registry_crates(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            packages = [
                crate(root, "app", None, "app"),
                crate(root, "alcedo-core", None, "own"),
                crate(root, "serde", "registry+https://github.com/rust-lang/crates.io-index", "serde text"),
            ]
            entries = tool.cargo_entries(metadata(packages), "app")
        self.assertEqual([e["name"] for e in entries], ["serde"])

    def test_asks_cargo_for_every_target_and_for_no_network_only_when_told(self):
        done = subprocess.CompletedProcess([], 0, stdout="{}", stderr="")
        with mock.patch.object(tool.subprocess, "run", return_value=done) as run:
            tool.cargo_metadata("Cargo.toml", ["a-linux", "b-mac"], offline=True)
            tool.cargo_metadata("Cargo.toml", ["a-linux"], offline=False)
        online, offline = run.call_args_list[1].args[0], run.call_args_list[0].args[0]
        self.assertIn("--offline", offline)
        self.assertNotIn("--offline", online)
        targets = [offline[i + 1] for i, word in enumerate(offline) if word == "--filter-platform"]
        self.assertEqual(targets, ["a-linux", "b-mac"])
        self.assertIn("--locked", online)


class NpmEntriesTest(unittest.TestCase):
    def lock(self, root, packages):
        return write(root / "package-lock.json", json.dumps({"lockfileVersion": 3, "packages": packages}))

    def test_lists_normal_packages_with_their_licence_text_and_skips_dev_ones(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "node_modules/react/LICENSE", "react licence")
            write(root / "node_modules/react/package.json", json.dumps({"license": "MIT"}))
            lock = self.lock(root, {
                "": {"name": "app"},
                "node_modules/react": {"version": "19.0.0"},
                "node_modules/vitest": {"version": "3.0.0", "dev": True},
            })
            entries = tool.npm_entries(str(lock))
            text = tool.render(entries[0])
        self.assertEqual([e["name"] for e in entries], ["react"])
        self.assertIn("react 19.0.0 — MIT", text)
        self.assertIn("react licence", text)

    def test_stops_when_a_normal_package_is_not_installed(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = self.lock(Path(tmp), {"node_modules/react": {"version": "19.0.0"}})
            with self.assertRaises(SystemExit):
                tool.npm_entries(str(lock))


class ExtraEntriesTest(unittest.TestCase):
    def test_reads_the_licence_file_beside_the_list(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "licences/Apache-2.0.txt", "apache text")
            listing = write(root / "bundled.json", json.dumps([{
                "name": "plugin", "version": "0.0.2", "license": "Apache-2.0",
                "repository": "https://example.invalid/plugin", "license_file": "licences/Apache-2.0.txt",
            }]))
            text = tool.render(tool.extra_entries(str(listing))[0])
        self.assertIn("plugin 0.0.2 — Apache-2.0 — https://example.invalid/plugin", text)
        self.assertIn("apache text", text)

    def test_stops_when_the_licence_file_is_missing(self):
        with tempfile.TemporaryDirectory() as tmp:
            listing = write(Path(tmp) / "bundled.json", json.dumps([{
                "name": "p", "version": "1", "license_file": "nope.txt",
            }]))
            with self.assertRaises(SystemExit):
                tool.extra_entries(str(listing))


if __name__ == "__main__":
    unittest.main()
