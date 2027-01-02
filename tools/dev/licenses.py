#!/usr/bin/env python3
"""Collects the licences of all libraries in the programs into one file for each of them.

    licenses.py            writes the files
    licenses.py --check    fails if they are not up to date
"""
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
OWN = {"browser-core", "browser-jni", "browser", "browser-bookmarks", "browser-manual"}
# Where a library offers a choice, the first of these. All are compatible with the GPL 3.
PREFERRED = ["MIT", "Apache-2.0", "BSD-3-Clause", "Zlib", "Unicode-3.0", "MPL-2.0"]
FILES = {
    "MIT": r"(?i)licen[cs]e[-_.]?mit.*|mit[-_]licen[cs]e.*",
    "Apache-2.0": r"(?i)licen[cs]e[-_.]?apache.*",
    "Unicode-3.0": r"(?i)licen[cs]e[-_.]?unicode.*",
    "Zlib": r"(?i)licen[cs]e[-_.]?zlib.*",
}
ANY = r"(?i)(licen[cs]e|copying|unlicense|notice)([-_.].*)?"
COMMON = """\
adblock-rust and other libraries under the MPL 2.0: their source code is available at
https://crates.io under the names and versions given below.

uBlock Origin (scriptlets, neutered resources, list of filter lists): GPL 3.0
https://github.com/gorhill/uBlock
"""
ANDROID = """
OkHttp, Okio: Copyright Square, Inc. Apache 2.0, see the end of this text
Kotlin standard library: Copyright JetBrains s.r.o. Apache 2.0
AndroidX: Copyright The Android Open Source Project. Apache 2.0
Material Symbols: Copyright Google LLC. Apache 2.0
"""
# Result, workspace, its packages, target, and what is not from crates.io.
PROGRAMS = [
    ("android/app/src/main/assets/licenses.txt", "android/jni", ["browser-jni"], "aarch64-linux-android", COMMON + ANDROID),
    # Qt, curl and zlib are packages of the distribution.
    ("desktop/packaging/licenses.txt", "desktop", ["browser", "browser-bookmarks"], "x86_64-unknown-linux-musl", COMMON),
]


def cargo(workspace, *arguments):
    return subprocess.run(["cargo", *arguments], cwd=ROOT / workspace, check=True, capture_output=True, text=True).stdout


def choose(expression):
    """The licences to show for an SPDX expression."""
    result = []
    for part in re.split(r"\s+AND\s+", expression):
        options = re.split(r"\s+OR\s+|/", part.strip("() "))
        result.append(next((p for p in PREFERRED if p in options), options[0]))
    return result


def texts(directory, licences):
    files = sorted(f for f in directory.iterdir() if f.is_file())
    found = []
    for licence in licences:
        matching = [f for f in files if licence in FILES and re.fullmatch(FILES[licence], f.name)]
        found += matching or [f for f in files if re.fullmatch(ANY, f.name)][:1]
    return [f.read_text(errors="replace").replace("\r\n", "\n").strip() for f in dict.fromkeys(found)]


def generate(workspace, programs, target, others):
    chosen = [a for p in programs for a in ("-p", p)]
    tree = cargo(workspace, "tree", "--locked", *chosen, "-e", "normal", "--target", target, "--prefix", "none", "--format", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    packages = json.loads(cargo(workspace, "metadata", "--locked", "--format-version", "1", "--filter-platform", target))["packages"]
    groups, missing, directories = {}, [], []
    for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
        if p["name"] in OWN or (p["name"], "v" + p["version"]) not in used:
            continue
        licences = choose(p["license"])
        directories.append(pathlib.Path(p["manifest_path"]).parent)
        content = texts(directories[-1], licences)
        title = f"{p['name']} {p['version']} ({' and '.join(licences)})"
        if not content:
            missing.append(title)
            authors = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in p["authors"])
            content = [f"Copyright {authors or 'the authors of ' + p['name']}\n{p['repository'] or ''}".strip()]
        groups.setdefault("\n\n".join(content), []).append(title)
    parts = [others.strip()]
    parts += ["\n".join(names) + "\n\n" + text for text, names in sorted(groups.items(), key=lambda g: g[1])]
    parts.append(apache(directories))
    return ("\n\n" + "=" * 40 + "\n\n").join(parts) + "\n", missing


def apache(directories):
    """The text of the Apache licence, from the first library that has it."""
    for file in (d / "LICENSE-APACHE" for d in directories):
        text = file.read_text(errors="replace").replace("\r\n", "\n") if file.is_file() else ""
        head, end, _ = text.partition("END OF TERMS AND CONDITIONS")
        if end:
            return "Apache License 2.0\n\n" + head.strip("\n") + end
    raise SystemExit("no text of the Apache licence found")


def main():
    for output, *program in PROGRAMS:
        text, missing = generate(*program)
        if missing:
            print(f"{output}: without a licence file:", ", ".join(missing), file=sys.stderr)
        path = ROOT / output
        if sys.argv[1:] == ["--check"]:
            if not path.is_file() or path.read_text() != text:
                raise SystemExit(f"{output} is not up to date; run {pathlib.Path(__file__).name}")
            continue
        path.parent.mkdir(exist_ok=True)
        path.write_text(text)
        print(f"{output}: {len(text) // 1024} KiB")


main()
