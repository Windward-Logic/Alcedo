#!/usr/bin/env python3
"""Make the files the Linux packages carry beside the program.

Writes `src-tauri/target/bundle-input/locale/<lang>/LC_MESSAGES/alcedo.mo`,
the engine's catalogues, from `po/`, and `THIRD-PARTY-LICENSES.txt`, the
licence texts of what this OS's package carries. `tauri.bundle.conf.json`
lists both as resources, so the packages put them at `<resource dir>/locale/`
(see startup/text.rs) and `<resource dir>/THIRD-PARTY-LICENSES.txt`
(About shows the second). Plain Python so every CI system can run it.

Usage: bundle_inputs.py [OUT_DIR]   (default src-tauri/target/bundle-input)
"""

import shutil
import subprocess
import sys
from pathlib import Path

DESKTOP = Path(__file__).resolve().parent.parent
REPO = DESKTOP.parent
DEFAULT_OUT = DESKTOP / "src-tauri" / "target" / "bundle-input"
LICENCE_NOTICE = "THIRD-PARTY-LICENSES.txt"

# The notice covers the crates built for the OS the package is for: this
# machine's own target, except that a Mac build holds both its chips.
MAC_TARGETS = ["aarch64-apple-darwin", "x86_64-apple-darwin"]


def build_locale(out_dir: Path) -> Path:
    """Compile the GNOME catalogues into `out_dir/locale`; return that folder."""
    locale = out_dir / "locale"
    shutil.rmtree(locale, ignore_errors=True)
    subprocess.run(
        [sys.executable, str(REPO / "scripts" / "i18n.py"), "compile", str(locale)],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    if not any(locale.glob("*/LC_MESSAGES/alcedo.mo")):
        raise SystemExit(f"bundle_inputs: no catalogue was written to {locale}")
    return locale


def licence_command(platform: str) -> list[str]:
    """The `third-party-licenses.py` call for the package of `platform`
    (`sys.platform`). Only the Linux deb and rpm carry the GStreamer plugin
    the bundler downloads, so only they list it."""
    command = [
        sys.executable, "-I", str(REPO / "scripts" / "third-party-licenses.py"),
        "--manifest-path", str(DESKTOP / "src-tauri" / "Cargo.toml"),
        "--package", "alcedo-desktop",
        "--offline",
        "--npm-lock", str(DESKTOP / "package-lock.json"),
    ]
    if platform == "darwin":
        for target in MAC_TARGETS:
            command += ["--target", target]
    if platform.startswith("linux"):
        command += ["--extra", str(DESKTOP / "scripts" / "bundled-binaries.json")]
    return command


def build_licences(out_dir: Path) -> Path:
    """Write the licence notice into `out_dir`; return the file."""
    notice = out_dir / LICENCE_NOTICE
    out_dir.mkdir(parents=True, exist_ok=True)
    subprocess.run([*licence_command(sys.platform), "--output", str(notice)], check=True)
    if notice.stat().st_size == 0:
        raise SystemExit(f"bundle_inputs: {notice} is empty")
    return notice


def main(argv: list[str]) -> int:
    out_dir = Path(argv[1]) if len(argv) > 1 else DEFAULT_OUT
    print(f"bundle_inputs: wrote {build_locale(out_dir)}")
    print(f"bundle_inputs: wrote {build_licences(out_dir)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
