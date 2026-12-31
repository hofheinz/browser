#!/usr/bin/env python3
"""Collects the licences of all libraries in the app into app/src/main/assets/licenses.txt.

    licenses.py            writes the file
    licenses.py --check    fails if the file is not up to date
"""
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "app/src/main/assets/licenses.txt"
TARGET = "aarch64-linux-android"
OWN = {"browser-core", "browser-jni"}
# Where a library offers a choice, the first of these. All are compatible with the GPL 3.
PREFERRED = ["MIT", "Apache-2.0", "BSD-3-Clause", "Zlib", "Unicode-3.0", "MPL-2.0"]
FILES = {
    "MIT": r"(?i)licen[cs]e[-_.]?mit.*|mit[-_]licen[cs]e.*",
    "Apache-2.0": r"(?i)licen[cs]e[-_.]?apache.*",
    "Unicode-3.0": r"(?i)licen[cs]e[-_.]?unicode.*",
    "Zlib": r"(?i)licen[cs]e[-_.]?zlib.*",
}
ANY = r"(?i)(licen[cs]e|copying|unlicense|notice)([-_.].*)?"
OTHERS = """\
adblock-rust and other libraries under the MPL 2.0: their source code is available at
https://crates.io under the names and versions given below.

uBlock Origin (scriptlets, neutered resources, list of filter lists): GPL 3.0
https://github.com/gorhill/uBlock

OkHttp, Okio: Copyright Square, Inc. Apache 2.0, see the end of this text
Kotlin standard library: Copyright JetBrains s.r.o. Apache 2.0
AndroidX: Copyright The Android Open Source Project. Apache 2.0
Material Symbols: Copyright Google LLC. Apache 2.0
"""


def cargo(*arguments):
    return subprocess.run(["cargo", *arguments], cwd=ROOT / "core", check=True, capture_output=True, text=True).stdout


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


def generate():
    tree = cargo("tree", "--locked", "-p", "browser-jni", "-e", "normal", "--target", TARGET, "--prefix", "none", "--format", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    packages = json.loads(cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET))["packages"]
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
    parts = [OTHERS.strip()]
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
    text, missing = generate()
    if missing:
        print("without a licence file:", ", ".join(missing), file=sys.stderr)
    if sys.argv[1:] == ["--check"]:
        if not OUTPUT.is_file() or OUTPUT.read_text() != text:
            raise SystemExit(f"{OUTPUT.relative_to(ROOT)} is not up to date; run {pathlib.Path(__file__).name}")
        return
    OUTPUT.parent.mkdir(exist_ok=True)
    OUTPUT.write_text(text)
    print(f"{len(text) // 1024} KiB")


main()
