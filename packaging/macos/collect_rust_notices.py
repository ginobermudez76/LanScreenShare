#!/usr/bin/env python3
"""Prints the license notices of every crate linked into the macOS ffi_bridge."""

import json
import subprocess
import sys
from pathlib import Path

ROOT_CRATE = "ffi_bridge"
TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")
NOTICE_PREFIXES = ("license", "licence", "copying", "copyright", "notice", "unlicense")


def cargo_metadata(target):
    command = ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]
    return json.loads(subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout)


def runtime_dependencies(node):
    for dependency in node["deps"]:
        if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
            yield dependency["pkg"]


def linked_crates(metadata):
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    pending = [key for key, package in packages.items() if package["name"] == ROOT_CRATE]
    seen = set()
    while pending:
        key = pending.pop()
        if key not in seen:
            seen.add(key)
            pending.extend(runtime_dependencies(nodes[key]))
    return {key: packages[key] for key in seen if packages[key]["source"]}


def notice_files(package):
    folder = Path(package["manifest_path"]).parent
    return sorted(
        path for path in folder.iterdir()
        if path.is_file() and path.name.lower().startswith(NOTICE_PREFIXES)
    )


def render(package):
    if not package["license"]:
        sys.exit(f"error: {package['name']} does not declare a license")
    lines = [
        "=" * 80,
        f"{package['name']} {package['version']}",
        f"License: {package['license']}",
        f"Authors: {', '.join(package['authors']) or 'see repository'}",
        f"Source: https://crates.io/crates/{package['name']}/{package['version']}",
    ]
    for path in notice_files(package):
        lines += ["", f"--- {path.name} ---", path.read_text(encoding="utf-8", errors="replace").strip()]
    return "\n".join(lines)


def main():
    crates = {}
    for target in TARGETS:
        crates.update(linked_crates(cargo_metadata(target)))
    ordered = sorted(crates.values(), key=lambda package: (package["name"], package["version"]))
    header = "Third-party Rust crates linked into LanScreenShare for macOS."
    sys.stdout.reconfigure(encoding="utf-8")
    print("\n\n".join([header, *map(render, ordered)]))
    bare = [package["name"] for package in ordered if not notice_files(package)]
    print(f"{len(ordered)} crates collected", file=sys.stderr)
    if bare:
        print(f"crates without a bundled license file: {', '.join(bare)}", file=sys.stderr)


if __name__ == "__main__":
    main()
