"""Behaviour tests for the web-text side of scripts/i18n.py (t()/tm(), seeding, JSON catalogues).

Usage: python3 -m unittest discover -s scripts/tests
"""

import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "i18n.py"
SPEC = importlib.util.spec_from_file_location("i18n", SCRIPT)
i18n = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(i18n)

PO_HEADER = 'msgid ""\nmsgstr ""\n"Language: x\\n"\n\n'


def web_messages(text):
    return [(entry.msgid, comments) for entry, _line, comments in i18n.find_web_messages(text)]


class FindWebMessages(unittest.TestCase):
    def test_reads_both_quote_styles_a_template_literal_and_a_wrapped_call(self):
        text = (
            "t('Reactions'); t(\"Don't\"); tm(`Heart`);\n"
            "t(\n  'Long text',\n  { n },\n);\n"
        )
        self.assertEqual([m for m, _ in web_messages(text)], ["Reactions", "Don't", "Heart", "Long text"])

    def test_unescapes_javascript_escapes(self):
        self.assertEqual(web_messages(r"t('It\'s é\n')")[0][0], "It's é\n")

    def test_ignores_method_calls_declarations_and_comments(self):
        text = "x.t('no'); const format = (a) => a; // t('commented')\n * t('doc')\nconst split('no');\n"
        self.assertEqual(web_messages(text), [])

    def test_a_comment_marker_inside_a_string_or_a_closed_comment_hides_nothing(self):
        text = (
            '<a href="https://example.org" title={t(\'Open site\')}>\n'
            "/* note */ const a = t('After a comment');\n"
            "const b = '//'; // t('commented')\n"
            "f(); /* t('in an open comment')\n"
        )
        self.assertEqual([m for m, _ in web_messages(text)], ["Open site", "After a comment"])

    def test_refuses_a_literal_joined_to_more_text(self):
        for text in ("t('Hello ' + name)", "t('a' as string)", "tm(`b` + c)"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                web_messages(text)

    def test_keeps_a_translators_comment_above_the_call(self):
        text = "// TRANSLATORS: an example address.\nconst a = t('https://');\n"
        self.assertEqual(web_messages(text), [("https://", ["TRANSLATORS: an example address."])])

    def test_refuses_a_call_with_a_variable(self):
        with self.assertRaisesRegex(ValueError, "string literal"):
            list(i18n.find_web_messages("const a = t(name);"))

    def test_a_template_with_a_substitution_is_refused(self):
        with self.assertRaises(ValueError):
            list(i18n.find_web_messages("const a = t(`x ${y}`);"))

    def test_skips_tests_bindings_and_the_i18n_folder(self):
        root = Path("/repo/desktop/src")
        self.assertTrue(i18n.is_web_source(root / "components/Reader.tsx"))
        for skipped in ("components/Reader.test.tsx", "bindings/Intent.ts", "test/fixtureIpc.ts", "i18n/t.ts", "styles.css"):
            self.assertFalse(i18n.is_web_source(root / skipped), skipped)


class WebProject(unittest.TestCase):
    """A temp repository: GNOME's catalogue (seed), a page source, and the web project."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)
        (self.root / "po").mkdir()
        (self.root / "crates" / "app" / "src").mkdir(parents=True)
        (self.root / "desktop" / "src").mkdir(parents=True)
        (self.root / "desktop" / "src-tauri" / "app" / "src").mkdir(parents=True)
        self.gnome = i18n.Project.for_repository(self.root, "alcedo", [self.root / "crates" / "app" / "src"], "Alcedo", "GPL")
        self.shared = i18n.Project.for_repository(
            self.root, "alcedo", [self.root / "desktop" / "src-tauri" / "app" / "src"], "Alcedo", "GPL")
        self.web = i18n.Project(
            self.root, "alcedo-desktop", (self.root / "desktop" / "src",), self.root / "po" / "alcedo-desktop",
            self.root / "target" / "locale", "Alcedo Desktop", "GPL", extractor="ts",
            json_dir=self.root / "desktop" / "src" / "i18n" / "catalogues", seed=self.gnome, shared_text=self.shared)
        self.web.po_dir.mkdir()
        for lang in ("de", "fr"):
            (self.web.po_dir / f"{lang}.po").write_text(PO_HEADER)
            (self.root / "po" / f"{lang}.po").write_text(
                PO_HEADER + f'msgid "Send"\nmsgstr "send-{lang}"\n\n'
                f'msgctxt "menu"\nmsgid "Reply"\nmsgstr "ctx-{lang}"\n\n'
                f'msgid "Open"\nmsgstr ""\n')
        (self.root / "po" / "alcedo.pot").write_text(PO_HEADER)

    def write_source(self, text):
        (self.root / "desktop" / "src" / "App.tsx").write_text(text)

    def run_command(self, *args, project=None):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = i18n.main(["i18n.py", *args], project or self.web)
        return code, out.getvalue()

    def check_fails(self):
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as raised:
            i18n.main(["i18n.py", "check"], self.web)
        return raised.exception.code

    def test_update_seeds_from_identical_gnome_text_in_each_language_separately(self):
        self.write_source("t('Send'); t('Open'); t('Reply'); t('New text');")
        self.run_command("update")
        by_lang = {lang: {e.msgid: e.msgstr for e in i18n.parse_po(self.web.po_dir / f"{lang}.po")} for lang in ("de", "fr")}
        # Plain, translated GNOME messages are copied; contextual and empty ones are not.
        self.assertEqual(by_lang["de"], {"Send": "send-de", "Open": "", "Reply": "", "New text": ""})
        self.assertEqual(by_lang["fr"]["Send"], "send-fr")

    def test_update_keeps_an_existing_translation_over_the_seed(self):
        self.write_source("t('Send');")
        self.run_command("update")
        path = self.web.po_dir / "de.po"
        path.write_text(path.read_text().replace("send-de", "mine"))
        self.run_command("update")
        self.assertEqual(i18n.parse_po(path)[0].msgstr, "mine")

    def test_compile_json_writes_only_finished_messages(self):
        self.write_source("t('Send'); t('New text');")
        self.run_command("update")
        self.run_command("compile-json")
        text = (self.web.json_dir / "de.json").read_text(encoding="utf-8")
        self.assertEqual(text, '{\n "Send": "send-de"\n}\n')

    def test_check_fails_while_the_json_is_stale_and_passes_once_compiled(self):
        self.write_source("t('Send');")
        self.run_command("update")
        self.assertEqual(self.check_fails(), 1)
        self.run_command("compile-json")
        self.assertEqual(self.run_command("check")[0], 0)
        (self.web.json_dir / "de.json").write_text("{}\n")
        self.assertEqual(self.check_fails(), 1)

    def test_check_fails_on_an_untranslated_message(self):
        self.write_source("t('Send'); t('New text');")
        self.run_command("update")
        self.run_command("compile-json")
        self.assertEqual(self.check_fails(), 1)

    def test_check_fails_when_gnomes_catalogue_lacks_a_desktop_rust_message(self):
        self.write_source("t('Send');")
        (self.root / "desktop" / "src-tauri" / "app" / "src" / "lib.rs").write_text('fn f() { tr!("Missing in GNOME"); }')
        self.run_command("update")
        self.run_command("compile-json")
        out = io.StringIO()
        with contextlib.redirect_stdout(out), self.assertRaises(SystemExit):
            i18n.main(["i18n.py", "check"], self.web)
        self.assertIn("Missing in GNOME", out.getvalue())


class ChooseDomain(unittest.TestCase):
    def test_no_flag_means_the_gnome_project_and_leaves_argv_alone(self):
        self.assertEqual(i18n.choose_project(["i18n.py", "check"]), (["i18n.py", "check"], i18n.ALCEDO))

    def test_domain_flag_selects_the_desktop_project_and_is_removed(self):
        argv, project = i18n.choose_project(["i18n.py", "--domain", "alcedo-desktop", "check"])
        self.assertEqual((argv, project.domain), (["i18n.py", "check"], "alcedo-desktop"))

    def test_unknown_domain_is_refused(self):
        with self.assertRaises(SystemExit):
            i18n.choose_project(["i18n.py", "--domain", "nope", "check"])

    def test_the_gnome_project_keeps_rust_text_and_no_json(self):
        self.assertEqual((i18n.ALCEDO.extractor, i18n.ALCEDO.json_dir), ("rust", None))


if __name__ == "__main__":
    unittest.main()
