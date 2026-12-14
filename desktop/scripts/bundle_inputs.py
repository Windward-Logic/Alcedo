#!/usr/bin/env python3
"""Make the files the Linux packages carry beside the program.

Writes `src-tauri/target/bundle-input/locale/<lang>/LC_MESSAGES/alcedo.mo`,
the engine's catalogues, from `po/`. `tauri.bundle.conf.json` lists the
folder as a resource, so the packages put it at
`<resource dir>/locale/` (see startup/text.rs). Plain Python so every CI
system can run it.

Usage: bundle_inputs.py [OUT_DIR]   (default src-tauri/target/bundle-input)
"""

import shutil
import subprocess
import sys
from pathlib import Path

DESKTOP = Path(__file__).resolve().parent.parent
REPO = DESKTOP.parent
DEFAULT_OUT = DESKTOP / "src-tauri" / "target" / "bundle-input"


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


def main(argv: list[str]) -> int:
    out_dir = Path(argv[1]) if len(argv) > 1 else DEFAULT_OUT
    print(f"bundle_inputs: wrote {build_locale(out_dir)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
