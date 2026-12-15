#!/usr/bin/env python3
"""Translation tooling for Alcedo (standard library only).

  i18n.py extract            scan the sources for tr!/trs!/trc!/trf!/ntr!/n_! and write po/<domain>.pot
  i18n.py update             merge the .pot into every po/*.po (adds new, drops obsolete)
  i18n.py compile [OUT_DIR]  build OUT_DIR/<lang>/LC_MESSAGES/<domain>.mo (default target/locale)
  i18n.py check              fail on untranslated, fuzzy or stale entries, mismatched
                             placeholders, wrong plural counts, or strftime patterns GLib
                             cannot format
  i18n.py compile-json [DIR] (web text only) write DIR/<lang>.json, the page's catalogues

`--domain alcedo-desktop` (before the command) works on the desktop app's web text
instead: t('...') and tm('...') in desktop/src, catalogues in po/alcedo-desktop/, compiled
into desktop/src/i18n/catalogues/. Its `check` also fails when a tr! message of the
desktop crate is missing from GNOME's catalogue, which the desktop app shares.

Run directly, it works on this repository (domain `alcedo`, every crate's src/).
Another repository that uses the alcedo-i18n crate can run the same rules on its
own text without a copy of this file: load it with importlib and call
`main(sys.argv, Project.for_repository(...))` with its own root, domain and sources.

xgettext and msgfmt are not required, so this works in the Flatpak sandbox
and on a bare development machine. Extraction only sees plain string
literals as the first argument(s) of the macros in crates/alcedo-i18n; comments may
sit between the parenthesis and the literal. It cannot find strings that were
never wrapped, so review new user-visible text by eye.
"""

import copy
import json
import re
import struct
import sys
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class Project:
    """One repository's translations: where its sources and catalogues live,
    its gettext domain, and how catalogue headers name it."""

    root: Path
    domain: str
    sources: tuple
    po_dir: Path
    out_dir: Path
    name: str
    licence: str
    # "rust" reads the tr! family; "ts" reads t('...') and tm('...').
    extractor: str = "rust"
    # Web text only: where `compile-json` writes <lang>.json.
    json_dir: Path = None
    # Web text only: a project whose identical msgids seed new translations.
    seed: object = None
    # Web text only: Rust text this app shares with `seed`'s catalogue; check
    # fails when that catalogue lacks one of its messages.
    shared_text: object = None

    @classmethod
    def for_repository(cls, root, domain, sources, name, licence):
        """The usual layout: catalogues in `root/po`, compiled into `root/target/locale`."""
        root = Path(root)
        return cls(root, domain, tuple(sources), root / "po", root / "target" / "locale", name, licence)

    @property
    def pot(self):
        return self.po_dir / f"{self.domain}.pot"

    def shown(self, path):
        """`path` relative to the root for messages, or in full when outside it."""
        return path.relative_to(self.root) if path.is_relative_to(self.root) else path


def _alcedo_project():
    root = Path(__file__).resolve().parent.parent
    # Every crate's sources except the macros' own crate (its docs and tests).
    sources = [src for src in sorted((root / "crates").glob("*/src")) if src.parent.name != "alcedo-i18n"]
    return Project.for_repository(root, "alcedo", sources, "Alcedo", "GPL-3.0-or-later")


ALCEDO = _alcedo_project()


def _desktop_project():
    """The desktop app's web text. Its Rust text stays in GNOME's domain."""
    root = ALCEDO.root
    rust = Project.for_repository(root, "alcedo", [root / "desktop" / "src-tauri" / "app" / "src"], "Alcedo", "GPL-3.0-or-later")
    return Project(
        root, "alcedo-desktop", (root / "desktop" / "src",), root / "po" / "alcedo-desktop",
        root / "target" / "locale", "Alcedo Desktop", "GPL-3.0-or-later",
        extractor="ts", json_dir=root / "desktop" / "src" / "i18n" / "catalogues",
        seed=ALCEDO, shared_text=rust)


ALCEDO_DESKTOP = _desktop_project()

PLURAL_FORMS = {
    "fr": "nplurals=2; plural=(n > 1);",
    "es": "nplurals=2; plural=(n != 1);",
    "de": "nplurals=2; plural=(n != 1);",
    "it": "nplurals=2; plural=(n != 1);",
}
LANGUAGE_NAMES = {"fr": "French", "es": "Spanish", "de": "German", "it": "Italian"}

LIT = r'"((?:[^"\\]|\\.)*)"'
# Whitespace and comments allowed between the macro's tokens.
GAP = r"(?:\s|//[^\n]*|/\*.*?\*/)*"
MACRO = re.compile(
    r"(?<![\w!])(tr|trs|trc|trf|ntr|n_)!\((" + GAP + r")" + LIT
    + r"(?:" + GAP + r"," + GAP + LIT + r")?",
    re.S,
)
# A script once wrote its whole {'de': …, 'fr': …} table into each catalogue.
LANGUAGE_DICTIONARY = re.compile(r"^\{'[a-z]{2}(_[A-Z]{2})?': ")
PLACEHOLDER = re.compile(r"\{[a-z_][a-z0-9_]*\}")
STRFTIME_CONTEXT = "strftime pattern"
# Conversions g_date_time_format accepts (GLib formats every pattern first).
STRFTIME_CONVERSIONS = set("aAbBcCdeFgGhHIjklmMnpPrRsStTuVwxXyYzZ%")
STRFTIME_DIRECTIVE = re.compile(r"%([-_0]?)([EO]?)(.?)", re.S)


class Entry:
    def __init__(self, msgid, plural=None, context=None):
        self.msgid = msgid
        self.plural = plural
        self.context = context
        self.refs = []
        self.comments = []
        self.msgstr = ""  # singular form, or "" if untranslated
        self.msgstr_plural = []  # list of forms for plural entries
        self.fuzzy = False

    @property
    def key(self):
        return (self.context, self.msgid, self.plural)


def unescape(text):
    return bytes(text, "utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8")


def escape(text):
    return (text.replace("\\", "\\\\").replace('"', '\\"')
            .replace("\n", "\\n").replace("\t", "\\t"))


def extract(sources, root, extractor="rust"):
    entries = {}
    if extractor == "ts":
        paths = sorted(path for src in sources for path in src.rglob("*") if is_web_source(path))
        find = find_web_messages
    else:
        paths = sorted(path for src in sources for path in src.rglob("*.rs"))
        find = find_messages
    for path in paths:
        text = path.read_text(encoding="utf-8")
        try:
            found = list(find(text))
        except ValueError as err:
            raise SystemExit(f"{path.relative_to(root)}: {err}")
        for entry, line_no, comments in found:
            existing = entries.setdefault(entry.key, entry)
            existing.refs.append(f"{path.relative_to(root)}:{line_no}")
            for comment in comments:
                if comment not in existing.comments:
                    existing.comments.append(comment)
    return list(entries.values())


def find_messages(text):
    """Yield (Entry, line number, translator comments) for each macro call in `text`."""
    lines = text.split("\n")
    for match in MACRO.finditer(text):
        kind, gap, first, second = match.groups()
        line_no = text.count("\n", 0, match.start()) + 1
        if any("\\\n" in lit for lit in (first, second) if lit):
            # Rust drops the newline and the next line's indentation; this tool
            # cannot, so the msgid would never match at run time.
            raise ValueError(f"line {line_no}: a translated literal uses a \\ line continuation; write it on one line")
        if kind == "trc":
            if second is None:
                continue
            entry = Entry(unescape(second), context=unescape(first))
        elif kind == "ntr":
            if second is None:
                continue
            entry = Entry(unescape(first), plural=unescape(second))
        else:
            entry = Entry(unescape(first))
        comments = translator_comments(lines, line_no - 1) + translator_comments(gap.split("\n"), None)
        yield entry, line_no, comments


# t('text') and tm('text'): the page's functions. A literal may be '...', "..." or a
# `...` without ${}; it may start on the next line (Prettier wraps long calls).
WEB_CALL = re.compile(
    r"(?<![\w$.])(?:t|tm)\(\s*(?:'((?:[^'\\\n]|\\.)*)'|\"((?:[^\"\\\n]|\\.)*)\"|`((?:[^`\\$]|\\.|\$(?!\{))*)`)")
# t(name) or t(a + b): its text cannot be found, so it is refused.
WEB_DYNAMIC_CALL = re.compile(
    r"(?<![\w$.])(?<!function )(?:t|tm)\(\s*(?!['\"\s)]|`(?:[^`\\$]|\\.|\$(?!\{))*`)")
JS_ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f", "v": "\v", "0": "\0"}
JS_ESCAPE = re.compile(r"\\(?:u\{([0-9a-fA-F]+)\}|u([0-9a-fA-F]{4})|x([0-9a-fA-F]{2})|(.))", re.S)
WEB_SKIPPED_DIRS = {"bindings", "test", "i18n"}


def is_web_source(path):
    """A page source whose text is shown: not a test, a binding or the i18n code itself."""
    if path.suffix not in (".ts", ".tsx") or any(part in WEB_SKIPPED_DIRS for part in path.parts):
        return False
    return ".test." not in path.name and not path.name.endswith(".d.ts")


def js_unescape(text):
    def one(match):
        code = match.group(1) or match.group(2) or match.group(3)
        if code:
            return chr(int(code, 16))
        return JS_ESCAPES.get(match.group(4), match.group(4))
    return JS_ESCAPE.sub(one, text)


# A string on one line, and a block comment closed on the same line: what comes
# before a call on its line once they are taken out says whether it is a comment.
JS_LINE_STRING = re.compile(r"""'(?:[^'\\\n]|\\.)*'|"(?:[^"\\\n]|\\.)*"|`(?:[^`\\\n]|\\.)*`""")
JS_CLOSED_BLOCK_COMMENT = re.compile(r"/\*.*?\*/")


def in_comment(text, start):
    """True when offset `start` of `text` is on a comment line, after `//`, or after a
    `/*` not closed before it on that line. `//` inside a string ("https://") does not count."""
    line_start = text.rfind("\n", 0, start) + 1
    code = JS_CLOSED_BLOCK_COMMENT.sub(" ", JS_LINE_STRING.sub('""', text[line_start:start]))
    return code.lstrip().startswith("*") or "//" in code or "/*" in code


def find_web_messages(text):
    """Yield (Entry, line number, translator comments) for each t()/tm() call in `text`."""
    lines = text.split("\n")
    for match in WEB_DYNAMIC_CALL.finditer(text):
        if not in_comment(text, match.start()):
            line_no = text.count("\n", 0, match.start()) + 1
            raise ValueError(f"line {line_no}: t() needs a string literal (mark table text with tm() and call t(variable) where it is shown)")
    for match in WEB_CALL.finditer(text):
        if in_comment(text, match.start()):
            continue
        line_no = text.count("\n", 0, match.start()) + 1
        # t('a' + b) would be extracted as 'a' but look up a different text.
        if not text[match.end():].lstrip().startswith((",", ")")):
            raise ValueError(f"line {line_no}: t() needs one whole string literal, not one joined to more text")
        literal = next(group for group in match.groups() if group is not None)
        yield Entry(js_unescape(literal)), line_no, translator_comments(lines, line_no - 1)


def translator_comments(lines, index):
    """The `// TRANSLATORS:` block directly above line `index`, or the one ending
    `lines` when `index` is None (comments inside the macro call)."""
    found = []
    i = len(lines) - 1 if index is None else index - 1
    while i >= 0 and (lines[i].strip().startswith("//") or (index is None and not lines[i].strip())):
        if lines[i].strip():
            found.insert(0, lines[i].strip().lstrip("/").strip())
        i -= 1
    if found and found[0].upper().startswith("TRANSLATORS:"):
        return found
    return []


def header(lang, project):
    forms = PLURAL_FORMS.get(lang, "nplurals=2; plural=(n != 1);")
    name = LANGUAGE_NAMES.get(lang, lang)
    title = "SOME DESCRIPTIVE TITLE." if lang is None else f"{name} translation of {project.name}."
    language = "" if lang is None else lang
    return (
        f"# {title}\n"
        f"# Copyright (C) Windward Logic. Same licence as {project.name} ({project.licence}).\n"
        "#\n"
        'msgid ""\n'
        'msgstr ""\n'
        f'"Project-Id-Version: {project.domain}\\n"\n'
        f'"Language: {language}\\n"\n'
        '"MIME-Version: 1.0\\n"\n'
        '"Content-Type: text/plain; charset=UTF-8\\n"\n'
        '"Content-Transfer-Encoding: 8bit\\n"\n'
        f'"Plural-Forms: {forms}\\n"\n\n'
    )


def render_entry(entry):
    out = []
    for comment in entry.comments:
        out.append(f"#. {comment}")
    for ref in entry.refs:
        out.append(f"#: {ref}")
    if entry.fuzzy:
        out.append("#, fuzzy")
    if entry.context is not None:
        out.append(f'msgctxt "{escape(entry.context)}"')
    out.append(f'msgid "{escape(entry.msgid)}"')
    if entry.plural is not None:
        out.append(f'msgid_plural "{escape(entry.plural)}"')
        forms = entry.msgstr_plural or ["", ""]
        for number, form in enumerate(forms):
            out.append(f'msgstr[{number}] "{escape(form)}"')
    else:
        out.append(f'msgstr "{escape(entry.msgstr)}"')
    return "\n".join(out) + "\n"


def write_po(path, lang, entries, project):
    path.parent.mkdir(parents=True, exist_ok=True)
    body = "\n".join(render_entry(e) for e in sorted(entries, key=lambda e: e.refs[0] if e.refs else ""))
    path.write_text(header(lang, project) + body, encoding="utf-8")


def parse_po(path):
    """Parse a .po file into Entry objects (header entry excluded)."""
    entries, current, field = [], None, None
    pending_comments, pending_refs, pending_fuzzy = [], [], False

    def finish():
        nonlocal current
        if current is not None and current.get("msgid") is not None:
            entries.append(current)
        current = None

    def start():
        nonlocal current
        if current is None:
            current = {"msgid": None, "ctx": None, "plural": None, "str": {}, "fuzzy": pending_fuzzy,
                       "comments": list(pending_comments), "refs": list(pending_refs)}

    for raw in path.read_text(encoding="utf-8").split("\n"):
        line = raw.strip()
        if not line:
            finish()
            pending_comments, pending_refs, pending_fuzzy, field = [], [], False, None
            continue
        if line.startswith("#."):
            if current is not None and current["msgid"] is not None:
                finish()
                pending_comments, pending_refs, pending_fuzzy = [], [], False
            pending_comments.append(line[2:].strip())
            continue
        if line.startswith("#:"):
            if current is not None and current["msgid"] is not None:
                finish()
                pending_comments, pending_refs, pending_fuzzy = [], [], False
            pending_refs.extend(line[2:].split())
            continue
        if line.startswith("#,"):
            pending_fuzzy = "fuzzy" in line
            continue
        if line.startswith("#"):
            continue
        m = re.match(r'^(msgctxt|msgid_plural|msgid|msgstr(?:\[(\d+)\])?)\s+' + LIT + "$", line)
        if m:
            start()
            kind, index, value = m.group(1), m.group(2), unescape(m.group(3))
            if kind == "msgctxt":
                current["ctx"], field = value, ("ctx",)
            elif kind == "msgid":
                current["msgid"], field = value, ("msgid",)
            elif kind == "msgid_plural":
                current["plural"], field = value, ("plural",)
            else:
                idx = int(index) if index is not None else 0
                current["str"][idx], field = value, ("str", idx)
            continue
        m = re.match("^" + LIT + "$", line)
        if m and current is not None and field is not None:
            value = unescape(m.group(1))
            if field[0] == "str":
                current["str"][field[1]] += value
            else:
                key = {"ctx": "ctx", "msgid": "msgid", "plural": "plural"}[field[0]]
                current[key] += value
            continue
        raise SystemExit(f"{path}: cannot parse line: {raw}")
    finish()

    result = []
    for item in entries:
        if item["msgid"] == "":
            continue  # header
        entry = Entry(item["msgid"], item["plural"], item["ctx"])
        entry.refs, entry.comments, entry.fuzzy = item["refs"], item["comments"], item["fuzzy"]
        if item["plural"] is not None:
            count = max(item["str"]) + 1 if item["str"] else 2
            entry.msgstr_plural = [item["str"].get(i, "") for i in range(count)]
        else:
            entry.msgstr = item["str"].get(0, "")
        result.append(entry)
    return result


def cmd_extract(project):
    entries = extract(project.sources, project.root, project.extractor)
    write_po(project.pot, None, entries, project)
    print(f"wrote {project.shown(project.pot)}: {len(entries)} strings")


def seed_translations(project, lang):
    """msgid -> translation from the seed project's catalogue (plain messages only)."""
    path = project.seed.po_dir / f"{lang}.po" if project.seed else None
    if path is None or not path.exists():
        return {}
    return {e.msgid: e.msgstr for e in parse_po(path)
            if e.context is None and e.plural is None and e.msgstr and not e.fuzzy}


def cmd_update(project):
    template = extract(project.sources, project.root, project.extractor)
    write_po(project.pot, None, template, project)
    for po in sorted(project.po_dir.glob("*.po")):
        lang = po.stem
        old = {e.key: e for e in parse_po(po)}
        seeds = seed_translations(project, lang)
        merged, added, seeded = [], 0, 0
        for shared in template:
            entry = copy.copy(shared)  # `template` is reused for every language
            previous = old.get(entry.key)
            if previous is None:
                added += 1
            else:
                entry.msgstr, entry.msgstr_plural, entry.fuzzy = (
                    previous.msgstr, previous.msgstr_plural, previous.fuzzy)
            if not entry.msgstr and entry.plural is None and entry.context is None and entry.msgid in seeds:
                entry.msgstr, entry.fuzzy = seeds[entry.msgid], False
                seeded += 1
            merged.append(entry)
        write_po(po, lang, merged, project)
        dropped = len(set(old) - {e.key for e in template})
        suffix = f", {seeded} seeded" if project.seed else ""
        print(f"{po.name}: {len(merged)} strings, {added} new{suffix}, {dropped} obsolete dropped")


def placeholders(text):
    return sorted(PLACEHOLDER.findall(text))


def problems(entries, lang):
    found = []
    expected_forms = 2
    for entry in entries:
        label = f"{lang}: {entry.msgid!r}"
        forms = entry.msgstr_plural if entry.plural is not None else [entry.msgstr]
        if not any(forms):
            found.append(("missing", f"{label}: untranslated"))
            continue
        if entry.fuzzy:
            found.append(("fuzzy", f"{label}: marked fuzzy"))
        if entry.plural is not None and len(forms) != expected_forms:
            found.append(("error", f"{label}: expected {expected_forms} plural forms, got {len(forms)}"))
        if any(LANGUAGE_DICTIONARY.match(form) for form in forms):
            found.append(("error", f"{label}: translation is a dictionary of languages, not text"))
            continue
        want = placeholders(entry.msgid)
        # A plural form may use any name from either English form ({n} is often
        # only in the plural), and must keep every name except the count.
        allowed = set(want) | set(placeholders(entry.plural or ""))
        required = allowed - {"{n}"}
        for form in forms:
            have = set(placeholders(form))
            if not form:
                found.append(("missing", f"{label}: empty plural form"))
            elif entry.plural is None and placeholders(form) != want:
                found.append(("error", f"{label}: placeholders {placeholders(form)} differ from {want}"))
            elif entry.plural is not None and (not have <= allowed or not required <= have):
                found.append(("error", f"{label}: placeholders {sorted(have)} do not fit {sorted(allowed)}"))
            elif (entry.context or "").startswith(STRFTIME_CONTEXT):
                for problem in strftime_problems(form):
                    found.append(("error", f"{label}: {problem}"))
    return found


def strftime_problems(pattern):
    """Directives in a translated date pattern that GLib cannot format."""
    found = []
    for match in STRFTIME_DIRECTIVE.finditer(pattern):
        conversion = match.group(3)
        if conversion == "":
            found.append(f"pattern {pattern!r} ends with a lone %")
        elif conversion not in STRFTIME_CONVERSIONS:
            found.append(f"pattern {pattern!r} uses unsupported %{match.group(1)}{match.group(2)}{conversion}")
    return found


def shared_text_problems(project):
    """Messages of `project.shared_text` (the desktop crate's tr!) that GNOME's
    catalogue lacks or has untranslated: the desktop app loads that catalogue."""
    shared = project.shared_text
    wanted = {e.key: e for e in extract(shared.sources, shared.root)}
    found = []
    pot = {e.key for e in parse_po(shared.pot)} if shared.pot.exists() else set()
    for key in sorted(set(wanted) - pot, key=str):
        found.append(f"{shared.shown(shared.pot)} lacks {key[1]!r} (used at {wanted[key].refs[0]})")
    for po in sorted(shared.po_dir.glob("*.po")):
        done = {e.key for e in parse_po(po) if not problems_missing(e)}
        for key in sorted(set(wanted) - done, key=str):
            found.append(f"{po.name} has no translation of {key[1]!r} (used at {wanted[key].refs[0]})")
    return found


def problems_missing(entry):
    forms = entry.msgstr_plural if entry.plural is not None else [entry.msgstr]
    return entry.fuzzy or not all(forms)


def web_catalogues(project):
    """lang -> the JSON text the page loads: msgid -> translation, complete entries only."""
    result = {}
    for po in sorted(project.po_dir.glob("*.po")):
        table = {e.msgid: e.msgstr for e in parse_po(po) if e.plural is None and e.msgstr and not e.fuzzy}
        result[po.stem] = json.dumps(table, ensure_ascii=False, indent=1, sort_keys=True) + "\n"
    return result


def stale_json(project):
    """Names of the files under `json_dir` that differ from what `compile-json` writes."""
    wanted = web_catalogues(project)
    have = {path.stem: path.read_text(encoding="utf-8") for path in project.json_dir.glob("*.json")}
    return [f"{lang}.json" for lang in sorted(set(wanted) | set(have)) if wanted.get(lang) != have.get(lang)]


def cmd_check(project):
    template = extract(project.sources, project.root, project.extractor)
    keys = {e.key for e in template}
    failed = False
    if project.shared_text is not None:
        for message in shared_text_problems(project):
            print(message)
            failed = True
    if project.json_dir is not None:
        for name in stale_json(project):
            print(f"{project.shown(project.json_dir / name)} is out of date: run scripts/i18n.py --domain {project.domain} compile-json")
            failed = True
    pot = project.pot
    pot_entries = {e.key: e for e in parse_po(pot)} if pot.exists() else {}
    if set(pot_entries) != keys:
        print(f"{project.shown(pot)} is out of date: run scripts/i18n.py update")
        failed = True
    for po in sorted(project.po_dir.glob("*.po")):
        entries = parse_po(po)
        have = {e.key for e in entries}
        for missing in sorted(keys - have, key=str):
            print(f"{po.stem}: not in catalogue (run update): {missing[1]!r}")
            failed = True
        issues = problems([e for e in entries if e.key in keys], po.stem)
        for kind, message in issues:
            print(message)
            failed = failed or kind == "error" or kind == "missing" or kind == "fuzzy"
        print(f"{po.name}: {len(entries)} entries, {sum(1 for k, _ in issues if k == 'missing')} untranslated")
    if failed:
        raise SystemExit(1)
    print("OK")


def build_mo(entries, lang, domain):
    messages = {}
    for entry in entries:
        forms = entry.msgstr_plural if entry.plural is not None else [entry.msgstr]
        if entry.fuzzy or not all(forms):
            continue  # fall back to English for anything incomplete
        key = entry.msgid if entry.context is None else f"{entry.context}\x04{entry.msgid}"
        if entry.plural is not None:
            key += "\x00" + entry.plural
        messages[key] = "\x00".join(forms)
    forms_line = PLURAL_FORMS.get(lang, "nplurals=2; plural=(n != 1);")
    messages[""] = (
        f"Project-Id-Version: {domain}\nContent-Type: text/plain; charset=UTF-8\n"
        f"Content-Transfer-Encoding: 8bit\nLanguage: {lang}\nPlural-Forms: {forms_line}\n")
    keys = sorted(messages, key=lambda k: k.encode("utf-8"))
    ids, strs, offsets = b"", b"", []
    for key in keys:
        kb, vb = key.encode("utf-8"), messages[key].encode("utf-8")
        offsets.append((len(ids), len(kb), len(strs), len(vb)))
        ids += kb + b"\x00"
        strs += vb + b"\x00"
    count = len(keys)
    table_start = 7 * 4
    id_table = table_start
    str_table = id_table + count * 8
    data_start = str_table + count * 8
    id_data = data_start
    str_data = id_data + len(ids)
    out = struct.pack("<7I", 0x950412DE, 0, count, id_table, str_table, 0, 0)
    out += b"".join(struct.pack("<2I", length, id_data + off) for off, length, _, _ in offsets)
    out += b"".join(struct.pack("<2I", length, str_data + off) for _, _, off, length in offsets)
    return out + ids + strs


def cmd_compile(project, out_dir):
    out_dir = Path(out_dir)
    for po in sorted(project.po_dir.glob("*.po")):
        target = out_dir / po.stem / "LC_MESSAGES" / f"{project.domain}.mo"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(build_mo(parse_po(po), po.stem, project.domain))
        print(f"wrote {target}")


def cmd_compile_json(project, out_dir):
    if project.json_dir is None:
        raise SystemExit(f"{project.domain} has no web catalogues")
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    wanted = web_catalogues(project)
    for old in out_dir.glob("*.json"):
        if old.stem not in wanted:
            old.unlink()
    for lang, text in wanted.items():
        (out_dir / f"{lang}.json").write_text(text, encoding="utf-8")
        print(f"wrote {project.shown(out_dir / f'{lang}.json')}")


def main(argv, project=ALCEDO):
    command = argv[1] if len(argv) > 1 else ""
    if command == "extract":
        cmd_extract(project)
    elif command == "update":
        cmd_update(project)
    elif command == "compile":
        cmd_compile(project, argv[2] if len(argv) > 2 else project.out_dir)
    elif command == "compile-json":
        cmd_compile_json(project, argv[2] if len(argv) > 2 else project.json_dir)
    elif command == "check":
        cmd_check(project)
    else:
        print(__doc__)
        return 2
    return 0


def choose_project(argv):
    """`argv` without `--domain NAME`, and the project NAME selects (GNOME's by default)."""
    if "--domain" not in argv:
        return argv, ALCEDO
    at = argv.index("--domain")
    if at + 1 >= len(argv):
        raise SystemExit("--domain needs a name")
    known = {p.domain: p for p in (ALCEDO, ALCEDO_DESKTOP)}
    if argv[at + 1] not in known:
        raise SystemExit(f"unknown domain {argv[at + 1]!r}; known: {', '.join(sorted(known))}")
    return argv[:at] + argv[at + 2:], known[argv[at + 1]]


if __name__ == "__main__":
    ARGV, PROJECT = choose_project(sys.argv)
    sys.exit(main(ARGV, PROJECT))
