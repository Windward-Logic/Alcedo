"""scripts/third-party-licenses.py reads `cargo metadata` as UTF-8, whatever the
system's encoding is (cp1252 on Windows). Kept beside the desktop script tests,
which CI runs on every system."""

import importlib.util
import json
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "third-party-licenses.py"
SPEC = importlib.util.spec_from_file_location("third_party_licenses", SCRIPT)
tool = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(tool)


class CargoMetadataEncoding(unittest.TestCase):
    def test_reads_an_author_name_that_the_system_encoding_cannot(self):
        # U+00C1 is the bytes C3 81 in UTF-8, and cp1252 has no character 0x81.
        author = "\u00c1ngel"
        output = json.dumps({"authors": [author]}, ensure_ascii=False).encode("utf-8")
        run = subprocess.run

        def fake_cargo(_command, **kwargs):
            # A real child process, so the tool's own arguments do the decoding.
            child = [sys.executable, "-c", f"import sys; sys.stdout.buffer.write({output!r})"]
            return run(child, **kwargs)

        with mock.patch.object(tool.subprocess, "run", fake_cargo), \
                mock.patch("locale.getencoding", return_value="cp1252", create=True):
            metadata = tool.cargo_metadata("Cargo.toml", [], offline=True)

        self.assertEqual(metadata["authors"], [author])


if __name__ == "__main__":
    unittest.main()
