#!/usr/bin/env python3
"""Static checks for .github/workflows/desktop-release.yml. Runs nothing.

Usage: check_workflow.py WORKFLOW.yml

The owner's rules for this workflow, checked without actionlint or GitHub:
  * it starts only by hand (`workflow_dispatch`) or on pushed tags
    named desktop-v* (`push: tags`): no `push: branches`, no other tag
    pattern, no pull_request, no schedule;
  * a top-level `permissions` block exists and grants nothing but read;
  * no client id, secret or token is written into the file: secret-looking
    env values must come from `${{ secrets.* }}` or `${{ vars.* }}`;
  * actions are pinned by major version (`@v4`), never a branch (the one
    exception is `dtolnay/rust-toolchain@stable`, whose ref is the Rust channel);
  * nothing publishes a release;
  * a job that may run on Windows runs its steps in bash, not pwsh;
  * crates are fetched before the licence notice is written (it reads them offline);
  * `pip install` only into a Python from actions/setup-python.
PyYAML reads the key `on:` as the boolean True, so both are looked up.
Exit 0 when clean, 1 with one line per problem.
"""

import re
import sys
from pathlib import Path

import yaml

ALLOWED_TRIGGERS = {"workflow_dispatch", "push"}
TAG_PREFIX = "desktop-v"
SECRET_NAME = re.compile(r"CLIENT_ID|SECRET|TOKEN|PASSWORD|PASSPHRASE|API_?KEY|PRIVATE_?KEY", re.I)
FROM_CONTEXT = re.compile(r"^\s*\$\{\{\s*(secrets|vars)\.[A-Za-z0-9_]+\s*\}\}\s*$")
# Looked for anywhere in the raw text, comments included.
SECRET_SHAPES = {
    "a GUID (client id)": re.compile(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b"),
    "a GitHub token": re.compile(r"\bgh[pousr]_[A-Za-z0-9]{20,}"),
    "a private key block": re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
    "a long hex or base64 value": re.compile(r"\b[0-9a-fA-F]{40,}\b"),
}
PINNED_ACTION = re.compile(r"^[\w.-]+/[\w./-]+@v\d+$|^dtolnay/rust-toolchain@stable$")
RELEASE_PUBLISHERS = ("action-gh-release", "create-release", "gh release", "upload-release-asset")
BUNDLE_ENV = "ALCEDO_MICROSOFT_CLIENT_ID"
NOTICE_SCRIPTS = ("bundle_inputs.py", "bundle-linux.sh")


def _triggers(doc: dict) -> object:
    return doc.get(True, doc.get("on"))


def _check_triggers(doc: dict) -> list[str]:
    on = _triggers(doc)
    if not isinstance(on, dict):
        return ["`on:` must be a mapping with workflow_dispatch and push tags"]
    problems = [f"trigger `{name}` is not allowed" for name in on if name not in ALLOWED_TRIGGERS]
    if "push" not in on:
        return problems
    # `push:` with no value runs on every push to every branch.
    push = on["push"]
    if not isinstance(push, dict) or not push.get("tags"):
        return problems + ["`push` must list `tags`"]
    problems += [f"`push: {key}` is not allowed (tags only)" for key in push if key != "tags"]
    tags = push["tags"]
    if not isinstance(tags, list) or not all(isinstance(t, str) and t.startswith(TAG_PREFIX) for t in tags):
        problems.append(f"`push: tags` must be a list of {TAG_PREFIX}* patterns (GNOME's v* tags must not match)")
    return problems


def _check_permissions(doc: dict) -> list[str]:
    if "permissions" not in doc:
        return ["no top-level `permissions` block (use `contents: read`)"]
    problems = []
    blocks = [("top level", doc["permissions"])]
    blocks += [(f"job {n}", j.get("permissions")) for n, j in _jobs(doc).items() if "permissions" in j]
    for where, perms in blocks:
        if not isinstance(perms, dict):
            problems.append(f"{where}: `permissions` must list scopes (not read-all/write-all)")
            continue
        problems += [
            f"{where}: permission `{scope}: {level}` is more than read"
            for scope, level in perms.items()
            if level not in ("read", "none")
        ]
    return problems


def _jobs(doc: dict) -> dict:
    jobs = doc.get("jobs")
    return jobs if isinstance(jobs, dict) else {}


def _walk_env(node, path=""):
    """Yield (path, name, value) for every `env` mapping in the document."""
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "env" and isinstance(value, dict):
                for name, val in value.items():
                    yield path, str(name), val
            yield from _walk_env(value, f"{path}/{key}")
    elif isinstance(node, list):
        for index, item in enumerate(node):
            yield from _walk_env(item, f"{path}[{index}]")


def _check_secrets(doc: dict, text: str) -> list[str]:
    problems = []
    for path, name, value in _walk_env(doc):
        if SECRET_NAME.search(name) and isinstance(value, str) and value.strip() \
                and not FROM_CONTEXT.match(value):
            problems.append(f"env {name} ({path}) holds a literal; use secrets.* or vars.*")
    for number, line in enumerate(text.splitlines(), 1):
        for label, shape in SECRET_SHAPES.items():
            if shape.search(line):
                problems.append(f"line {number}: looks like {label}")
        assigned = re.search(rf"({SECRET_NAME.pattern})\w*\s*[=:]\s*[\"']?([^\s\"'$]\S*)", line, re.I)
        if assigned and not line.lstrip().startswith("#") and "${{" not in line:
            problems.append(f"line {number}: {assigned.group(1)} given a literal value")
    return problems


def _check_bundle_env(doc: dict) -> list[str]:
    bundle = _jobs(doc).get("bundle")
    if bundle is None:
        return ["no `bundle` job"]
    value = (bundle.get("env") or {}).get(BUNDLE_ENV)
    if not isinstance(value, str) or not FROM_CONTEXT.match(value):
        return [f"job bundle must set {BUNDLE_ENV} from `${{{{ vars.* }}}}` or `${{{{ secrets.* }}}}`"]
    return []


def _check_steps(doc: dict) -> list[str]:
    problems = []
    for job_name, job in _jobs(doc).items():
        for step in job.get("steps") or []:
            uses = step.get("uses")
            if uses and not PINNED_ACTION.match(uses):
                problems.append(f"job {job_name}: `{uses}` is not pinned by major version")
            for publisher in RELEASE_PUBLISHERS:
                if publisher in f"{uses or ''} {step.get('run') or ''}":
                    problems.append(f"job {job_name}: `{publisher}` publishes a release")
    return problems


def _default_shell(node: dict) -> object:
    defaults = node.get("defaults")
    run = defaults.get("run") if isinstance(defaults, dict) else None
    return run.get("shell") if isinstance(run, dict) else None


def _check_windows_shell(doc: dict) -> list[str]:
    """On Windows a `run` step defaults to pwsh, which fails a step only on its last
    command's exit code; earlier failures pass unseen. Such steps must use bash."""
    problems = []
    for job_name, job in _jobs(doc).items():
        may_run_on_windows = "windows" in f"{job.get('runs-on')} {job.get('strategy')}".lower()
        if not may_run_on_windows:
            continue
        default = _default_shell(job) or _default_shell(doc)
        for index, step in enumerate(job.get("steps") or []):
            if "run" in step and (step.get("shell") or default) != "bash":
                problems.append(f"job {job_name} step {index + 1}: runs on Windows without `shell: bash`")
    return problems


def _check_fetch_before_notice(doc: dict) -> list[str]:
    """`bundle_inputs.py` (also run by `bundle-linux.sh`) writes the licence notice with
    `cargo metadata --offline`, which fails unless the crates are already fetched."""
    problems = []
    for job_name, job in _jobs(doc).items():
        fetched = False
        for step in job.get("steps") or []:
            run = str(step.get("run") or "")
            scripts = [script for script in NOTICE_SCRIPTS if script in run]
            if scripts and not fetched:
                problems.append(f"job {job_name}: run `cargo fetch` before {scripts[0]}")
            fetched = fetched or "cargo fetch" in run
    return problems


def _check_pip_after_setup_python(doc: dict) -> list[str]:
    """`pip install` into a runner's own Python can be refused (PEP 668, "externally
    managed"), so a job installs packages only into one from actions/setup-python."""
    problems = []
    for job_name, job in _jobs(doc).items():
        has_python = False
        for step in job.get("steps") or []:
            has_python = has_python or str(step.get("uses") or "").startswith("actions/setup-python@")
            if "pip install" in str(step.get("run") or "") and not has_python:
                problems.append(f"job {job_name}: `pip install` needs an actions/setup-python step first")
    return problems


def check(text: str) -> list[str]:
    """Return one message per rule the workflow text breaks."""
    try:
        doc = yaml.safe_load(text)
    except yaml.YAMLError as err:
        return [f"not valid YAML: {err}"]
    if not isinstance(doc, dict):
        return ["the workflow is not a mapping"]
    return (
        _check_triggers(doc)
        + _check_permissions(doc)
        + _check_secrets(doc, text)
        + _check_bundle_env(doc)
        + _check_steps(doc)
        + _check_windows_shell(doc)
        + _check_fetch_before_notice(doc)
        + _check_pip_after_setup_python(doc)
    )


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__.split("\n\n")[0], file=sys.stderr)
        return 2
    problems = check(Path(argv[1]).read_text(encoding="utf-8"))
    for problem in problems:
        print(f"{argv[1]}: {problem}")
    if not problems:
        print(f"{argv[1]}: ok")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
