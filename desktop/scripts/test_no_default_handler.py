"""Alcedo Desktop's packages declare mailto and never make themselves the default.

The rule (Phase 8 plan, decisions 3 and 17): the Linux `.desktop` file lists
`x-scheme-handler/mailto` and the Windows installer registers Capabilities and
RegisteredApplications under HKCU; the person picks the default themselves. So
nothing under `desktop/src-tauri/{windows,linux}` may write Windows' per-user
choice key, write a key under the shared `Classes\\mailto`, or call `xdg-mime` or
`xdg-settings`. No Tauri config may use the deep-link plugin either: its NSIS
code writes and on uninstall deletes the shared mailto class.

The Windows installer's settings the hooks rely on are pinned here too.

Standard library only; part of check_packages.py's suite. Run, from desktop/:
    python3 -I -m unittest discover -s scripts -p 'test_*.py'
"""

import json
import re
import unittest
from pathlib import Path

SRC_TAURI = Path(__file__).resolve().parents[1] / "src-tauri"
SCANNED_FOLDERS = ("windows", "linux")
HOOKS = SRC_TAURI / "windows" / "hooks.nsh"
WINDOWS_CONFIG = SRC_TAURI / "tauri.windows.conf.json"

FORBIDDEN = {
    "the per-user default choice (UserChoice)": re.compile(r"userchoice", re.IGNORECASE),
    "a key under the shared mailto class": re.compile(r"classes[\\/]+mailto\b", re.IGNORECASE),
    "xdg-mime": re.compile(r"xdg-mime", re.IGNORECASE),
    "xdg-settings": re.compile(r"xdg-settings", re.IGNORECASE),
}

# The hook macros installer.nsi inserts (tauri-cli v2.13.0, `!ifmacrodef`): a
# misspelt name is skipped without a word.
TAURI_HOOKS = {
    "NSIS_HOOK_PREINSTALL",
    "NSIS_HOOK_POSTINSTALL",
    "NSIS_HOOK_PREUNINSTALL",
    "NSIS_HOOK_POSTUNINSTALL",
}

REGISTRY_INSTRUCTION = re.compile(r"^\s*(WriteReg\w+|DeleteReg\w+)\s+(\S+)", re.MULTILINE)
MACRO_DEFINITION = re.compile(r"^\s*!macro\s+(NSIS_HOOK_\w+)", re.MULTILINE)


def default_handler_findings(name, text):
    """One line per forbidden form found in `text`: `<name>:<line>: <what>`."""
    return [
        f"{name}:{number}: {what}"
        for number, line in enumerate(text.splitlines(), start=1)
        for what, pattern in FORBIDDEN.items()
        if pattern.search(line)
    ]


def shipped_files():
    """Every file under the scanned folders that exist."""
    for folder in SCANNED_FOLDERS:
        root = SRC_TAURI / folder
        if root.is_dir():
            yield from sorted(path for path in root.rglob("*") if path.is_file())


def windows_config():
    return json.loads(WINDOWS_CONFIG.read_text(encoding="utf-8"))


def windows_product_name():
    """The product name a Windows build uses: the overlay's, else the base config's."""
    base = json.loads((SRC_TAURI / "tauri.conf.json").read_text(encoding="utf-8"))
    return windows_config().get("productName", base["productName"])


class NoDefaultHandler(unittest.TestCase):
    def test_shipped_files_never_take_the_default(self):
        self.assertTrue(HOOKS.is_file(), f"{HOOKS} is missing")
        findings = []
        for path in shipped_files():
            text = path.read_text(encoding="utf-8", errors="replace")
            findings += default_handler_findings(path.relative_to(SRC_TAURI), text)
        self.assertEqual(findings, [])

    def test_each_forbidden_form_is_caught_and_declaring_is_not(self):
        caught = [
            r'WriteRegStr HKCU "Software\Microsoft\Windows\Shell\Associations\UrlAssociations\mailto\UserChoice" "ProgId" "x"',
            r'WriteRegStr HKCU "Software\Classes\mailto\shell\open\command" "" "x"',
            r'DeleteRegKey SHCTX "Software\Classes\\mailto"',
            "Exec 'xdg-mime default email.alcedo.Desktop.desktop x-scheme-handler/mailto'",
            "xdg-settings set default-url-scheme-handler mailto email.alcedo.Desktop.desktop",
        ]
        for line in caught:
            with self.subTest(line=line):
                self.assertEqual(len(default_handler_findings("planted", line)), 1)

        allowed = [
            r'WriteRegStr HKCU "Software\Classes\AlcedoDesktop.Url.mailto" "URL Protocol" ""',
            r'WriteRegStr HKCU "Software\Clients\Mail\Alcedo Desktop\Capabilities\URLAssociations" "mailto" "x"',
            "MimeType=x-scheme-handler/mailto;",
        ]
        for line in allowed:
            with self.subTest(line=line):
                self.assertEqual(default_handler_findings("declared", line), [])

    def test_no_tauri_config_uses_the_deep_link_plugin(self):
        for path in sorted(SRC_TAURI.glob("tauri*.conf.json")):
            with self.subTest(config=path.name):
                config = json.loads(path.read_text(encoding="utf-8"))
                self.assertNotIn("deep-link", config.get("plugins", {}))


class WindowsInstaller(unittest.TestCase):
    def test_installs_per_user_with_the_hooks_and_nsis_only(self):
        bundle = windows_config()["bundle"]
        nsis = bundle["windows"]["nsis"]
        self.assertEqual(nsis["installMode"], "currentUser")
        self.assertEqual(nsis["installerHooks"], "windows/hooks.nsh")
        self.assertTrue((SRC_TAURI / nsis["installerHooks"]).is_file())
        self.assertEqual(bundle["targets"], ["nsis"])

    def test_install_folder_is_none_of_the_app_data_folders(self):
        # Per-user $INSTDIR is %LOCALAPPDATA%\<productName> (installer.nsi:351),
        # and Windows ignores case: "alcedo" is the mail store, and the
        # identifier names a folder Tauri's "Delete app data" removes.
        name = windows_product_name().casefold()
        self.assertNotIn(name, {"alcedo", "email.alcedo.desktop"})

    def test_hooks_use_only_tauris_macro_names(self):
        defined = set(MACRO_DEFINITION.findall(HOOKS.read_text(encoding="utf-8")))
        self.assertLessEqual(defined, TAURI_HOOKS)
        self.assertLessEqual({"NSIS_HOOK_POSTINSTALL", "NSIS_HOOK_POSTUNINSTALL"}, defined)

    def test_hooks_touch_the_registry_only_under_hkcu(self):
        roots = {
            root
            for _, root in REGISTRY_INSTRUCTION.findall(HOOKS.read_text(encoding="utf-8"))
        }
        self.assertEqual(roots, {"HKCU"})


if __name__ == "__main__":
    unittest.main()
