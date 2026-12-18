#!/usr/bin/env python3
"""Write the licence texts of the normal (non-dev, non-build) third-party
dependencies of a workspace package, for shipping in a binary package.

Usage: python3 -I scripts/third-party-licenses.py --manifest-path Cargo.toml \
           --package alcedo --output THIRD-PARTY-LICENSES

Options for the desktop app's notice (the GNOME packages use none of them):
  --target TRIPLE   only the crates built for this target (repeatable; default:
                    this machine's)
  --offline         cargo metadata without the network
  --npm-lock FILE   also the non-dev npm packages of a package-lock.json, their
                    licence files read from the node_modules folder beside it
  --extra FILE      also the bundled programs listed in a JSON file (a list of
                    name, version, license, repository, license_file; the
                    licence file path is relative to the JSON file)
"""
import argparse
import fnmatch
import json
import os
import subprocess
import sys

LICENCE_PATTERNS = ("LICEN[CS]E*", "COPYING*", "NOTICE*")


def host_triple():
    out = subprocess.run(["rustc", "-vV"], check=True, capture_output=True, encoding="utf-8").stdout
    for line in out.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    sys.exit("third-party-licenses: no host triple in rustc -vV")


def cargo_metadata(manifest_path, targets, offline):
    cmd = ["cargo", "metadata", "--format-version", "1", "--locked"]
    if offline:
        cmd.append("--offline")
    for target in targets:
        cmd += ["--filter-platform", target]
    cmd += ["--manifest-path", manifest_path]
    # Not the system encoding: cargo writes UTF-8, Windows would read cp1252.
    result = subprocess.run(cmd, capture_output=True, encoding="utf-8")
    if result.returncode != 0:
        sys.stderr.write(result.stderr)
        sys.exit(f"third-party-licenses: cargo metadata failed ({result.returncode})")
    return json.loads(result.stdout)


def normal_closure(metadata, package_name):
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    root = next(p["id"] for p in metadata["packages"] if p["name"] == package_name)
    seen = {root}
    stack = [root]
    while stack:
        for dep in nodes[stack.pop()]["deps"]:
            if not any(k["kind"] is None for k in dep["dep_kinds"]):
                continue
            if dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                stack.append(dep["pkg"])
    return seen


def licence_files(package):
    root = os.path.dirname(package["manifest_path"])
    names = {
        n for n in os.listdir(root)
        if os.path.isfile(os.path.join(root, n))
        and any(fnmatch.fnmatchcase(n.upper(), pat) for pat in LICENCE_PATTERNS)
    }
    declared = package.get("license_file")
    if declared and os.path.isfile(os.path.join(root, declared)):
        names.add(declared)
    return [os.path.join(root, n) for n in sorted(names)]


def render(entry):
    header = "{} {} — {} — {}".format(
        entry["name"], entry["version"],
        entry.get("license") or "unknown", entry.get("repository") or "no repository",
    )
    lines = [header, "=" * len(header), ""]
    files = entry["files"]
    if not files:
        lines.append("(no licence file shipped in this crate)")
    for path in files:
        lines.append("--- " + os.path.basename(path) + " ---")
        with open(path, encoding="utf-8", errors="replace") as handle:
            lines.append(handle.read().rstrip("\n"))
        lines.append("")
    lines.append("")
    return "\n".join(lines)


def cargo_entries(metadata, package_name):
    """The normal dependencies of `package_name` that come from a registry or
    git, not Alcedo's own path crates (`source` is null for those)."""
    members = set(metadata["workspace_members"])
    wanted = normal_closure(metadata, package_name) - members
    packages = sorted(
        (p for p in metadata["packages"] if p["id"] in wanted and p.get("source") is not None),
        key=lambda p: (p["name"], p["version"]),
    )
    return [
        {
            "name": p["name"], "version": p["version"], "license": p.get("license"),
            "repository": p.get("repository"), "files": licence_files(p),
        }
        for p in packages
    ]


def licence_files_in(root):
    """Licence files directly in the folder `root`, sorted."""
    if not os.path.isdir(root):
        return []
    return [
        os.path.join(root, n) for n in sorted(os.listdir(root))
        if os.path.isfile(os.path.join(root, n))
        and any(fnmatch.fnmatchcase(n.upper(), pat) for pat in LICENCE_PATTERNS)
    ]


def read_package_json(folder):
    try:
        with open(os.path.join(folder, "package.json"), encoding="utf-8") as handle:
            return json.load(handle)
    except (OSError, ValueError):
        return {}


def npm_entries(lock_path):
    """The non-dev packages of a lockfile (version 2 or 3). Their folders must
    be installed: a notice without their texts would be incomplete."""
    with open(lock_path, encoding="utf-8") as handle:
        packages = json.load(handle).get("packages", {})
    base = os.path.dirname(os.path.abspath(lock_path))
    entries = []
    for key, info in packages.items():
        if not key or info.get("dev") or info.get("link"):
            continue
        folder = os.path.join(base, key)
        files = licence_files_in(folder)
        if not files:
            sys.exit(f"third-party-licenses: no licence file for npm package {key}")
        manifest = read_package_json(folder)
        repository = manifest.get("repository")
        if isinstance(repository, dict):
            repository = repository.get("url")
        entries.append({
            "name": key.rsplit("node_modules/", 1)[-1], "version": info.get("version", "unknown"),
            "license": info.get("license") or manifest.get("license"),
            "repository": repository if isinstance(repository, str) else None, "files": files,
        })
    return sorted(entries, key=lambda e: (e["name"], e["version"]))


def extra_entries(list_path):
    """Programs shipped in the package that no lockfile names."""
    base = os.path.dirname(os.path.abspath(list_path))
    with open(list_path, encoding="utf-8") as handle:
        items = json.load(handle)
    entries = []
    for item in items:
        text = os.path.join(base, item["license_file"])
        if not os.path.isfile(text):
            sys.exit(f"third-party-licenses: missing licence file {text}")
        entries.append({
            "name": item["name"], "version": item["version"], "license": item.get("license"),
            "repository": item.get("repository"), "files": [text],
        })
    return entries


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("--manifest-path", required=True)
    parser.add_argument("--package", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--target", action="append", default=[])
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--npm-lock")
    parser.add_argument("--extra")
    args = parser.parse_args()

    metadata = cargo_metadata(args.manifest_path, args.target or [host_triple()], args.offline)
    entries = cargo_entries(metadata, args.package)
    if args.npm_lock:
        entries += npm_entries(args.npm_lock)
    if args.extra:
        entries += extra_entries(args.extra)
    with open(args.output, "w", encoding="utf-8") as out:
        out.write("".join(render(e) + "\n" for e in entries))


if __name__ == "__main__":
    main()
