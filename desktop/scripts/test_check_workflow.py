"""Tests for check_workflow.py: each rule is pinned by a planted change to a
known-good workflow, and the real workflow must pass."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_workflow as cw  # noqa: E402

REAL = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "desktop-release.yml"

GOOD = """\
name: x
on:
  workflow_dispatch:
  push:
    tags:
      - "desktop-v*"
permissions:
  contents: read
jobs:
  bundle:
    runs-on: ubuntu-latest
    env:
      ALCEDO_MICROSOFT_CLIENT_ID: ${{ vars.ALCEDO_MICROSOFT_CLIENT_ID }}
    steps:
      - uses: actions/checkout@v4
      - run: echo hi
"""


def planted(old: str, new: str) -> str:
    assert old in GOOD, old
    return GOOD.replace(old, new)


class CheckWorkflowTests(unittest.TestCase):
    def test_real_workflow_passes(self):
        self.assertEqual(cw.check(REAL.read_text(encoding="utf-8")), [])

    def test_good_sample_passes(self):
        self.assertEqual(cw.check(GOOD), [])

    def test_rejects_planted_rules(self):
        cases = {
            "push_branches": (planted("    tags:\n      - \"desktop-v*\"", "    branches: [main]"), "push"),
            "push_with_branches_too": (planted("      - \"desktop-v*\"", "      - \"desktop-v*\"\n    branches: [main]"), "branches"),
            "pull_request": (planted("  workflow_dispatch:\n", "  workflow_dispatch:\n  pull_request:\n"), "pull_request"),
            "schedule": (planted("  workflow_dispatch:\n", "  workflow_dispatch:\n  schedule:\n    - cron: '0 3 * * *'\n"), "schedule"),
            "missing_permissions": (planted("permissions:\n  contents: read\n", ""), "permissions"),
            "write_permission": (planted("contents: read", "contents: write"), "more than read"),
            "literal_client_id": (planted("${{ vars.ALCEDO_MICROSOFT_CLIENT_ID }}", "0a1b2c3d-1111-2222-3333-444455556666"), "literal"),
            "client_id_in_run": (planted("echo hi", "ALCEDO_MICROSOFT_CLIENT_ID=abc cargo build"), "literal value"),
            "token_shape": (planted("echo hi", "echo ghp_abcdefghijklmnopqrstuvwxyz0123456789"), "GitHub token"),
            "unpinned_action": (planted("checkout@v4", "checkout@main"), "pinned"),
            "release_step": (planted("echo hi", "gh release create v1"), "publishes"),
            "push_with_no_value": (planted("  push:\n    tags:\n      - \"desktop-v*\"\n", "  push:\n"), "push"),
            "gnome_tags": (planted("\"desktop-v*\"", "\"v*\""), "desktop-v"),
            "every_tag": (planted("\"desktop-v*\"", "\"**\""), "desktop-v"),
            "tags_as_one_string": (planted("    tags:\n      - \"desktop-v*\"", "    tags: \"*\""), "desktop-v"),
        }
        for name, (text, expect) in cases.items():
            with self.subTest(name):
                problems = cw.check(text)
                self.assertTrue(problems, name)
                self.assertTrue(any(expect in p for p in problems), problems)

    def test_windows_run_steps_must_use_bash(self):
        # pwsh only fails a step on its last command's exit code.
        windows = planted("runs-on: ubuntu-latest", "runs-on: windows-latest")
        problems = cw.check(windows)
        self.assertTrue(any("bash" in p for p in problems), problems)
        for fixed in (
            windows.replace("permissions:", "defaults:\n  run:\n    shell: bash\npermissions:"),
            windows.replace("      - run: echo hi", "      - run: echo hi\n        shell: bash"),
        ):
            self.assertEqual(cw.check(fixed), [])

    def test_the_licence_notice_needs_the_crates_fetched_first(self):
        # bundle_inputs.py runs `cargo metadata --offline`, which fails on a cold cache.
        cold = planted("      - run: echo hi", "      - run: python3 scripts/bundle_inputs.py")
        problems = cw.check(cold)
        self.assertTrue(any("cargo fetch" in p for p in problems), problems)
        fetched = planted("      - run: echo hi", "      - run: cargo fetch --locked\n      - run: bash scripts/bundle-linux.sh")
        self.assertEqual(cw.check(fetched), [])

    def test_pip_needs_a_python_from_setup_python(self):
        # The runners' own Python may refuse pip installs (PEP 668).
        bare = planted("      - run: echo hi", "      - run: python3 -m pip install PyYAML==6.0.3")
        problems = cw.check(bare)
        self.assertTrue(any("setup-python" in p for p in problems), problems)
        set_up = planted("      - run: echo hi", "      - uses: actions/setup-python@v5\n      - run: python3 -m pip install PyYAML==6.0.3")
        self.assertEqual(cw.check(set_up), [])

    def test_bundle_env_may_come_from_secrets(self):
        text = planted("vars.ALCEDO", "secrets.ALCEDO")
        self.assertEqual(cw.check(text), [])


if __name__ == "__main__":
    unittest.main()
