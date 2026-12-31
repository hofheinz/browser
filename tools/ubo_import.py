#!/usr/bin/env python3
"""Convert a uBlock Origin backup into an import file for this browser.

In uBlock Origin: Dashboard > Settings > "Back up to file". Then

    python3 ubo_import.py my-ublock-backup.txt -o ubo.records.jsonl

and open the result in the browser under Settings > Import. Nothing is sent anywhere, and the
backup is only read. The output format is described in docs/FORMAT.md. Needs Python 3.8 or later
and no other packages.
"""

import argparse
import json
import re
import sys
import unicodedata

PARTS = ("rules", "switches", "trusted", "lists", "filters", "settings")

ACTIONS = {"block", "allow", "noop"}
RULE_TYPES = {"*", "image", "inline-script", "1p-script", "3p-script", "3p-frame", "3p"}
URL_RULE_TYPES = {
    "*", "beacon", "csp_report", "font", "image", "imageset", "media", "object", "other", "ping",
    "script", "speculative", "stylesheet", "sub_frame", "websocket", "xmlhttprequest",
}
SWITCHES = {
    "no-scripting", "no-popups", "no-cosmetic-filtering", "no-remote-fonts", "no-large-media",
    "no-csp-reports", "no-strict-blocking",
}
# Lists that uBlock Origin and this browser enable by default.
DEFAULT_LISTS = (
    "ublock-filters", "ublock-badware", "ublock-privacy", "ublock-unbreak", "ublock-quick-fixes",
    "easylist", "easyprivacy", "urlhaus-1", "plowe-0",
)
# uBlock Origin's name for requests that belong to no tab, and directives it adds by itself.
INTERNAL_HOSTS = {"behind-the-scene", "chrome-extension-scheme", "moz-extension-scheme"}


class ImportFailed(Exception):
    pass


def to_ascii(host):
    """Host in lower-case punycode, like uBlock Origin computes it, or None if invalid."""
    if host == "*":
        return host
    labels = []
    for label in unicodedata.normalize("NFC", host.lower()).split("."):
        if not label.isascii():
            label = "xn--" + label.encode("punycode").decode("ascii")
        labels.append(label)
    host = ".".join(labels).rstrip(".")
    return host if re.fullmatch(r"[0-9a-z_.\[\]:%-]+", host) else None


class Converter:
    def __init__(self, backup, force_rules=False):
        if not isinstance(backup, dict) or "userSettings" not in backup:
            raise ImportFailed("this does not look like a uBlock Origin backup")
        self.backup = backup
        self.force_rules = force_rules
        self.records = {}
        self.notes = []

    def note(self, text):
        self.notes.append(text)

    def add(self, collection, key, value):
        self.records[(collection, key)] = value

    def lines(self, *names):
        """Lines of the first of the given fields that exists, which may be a string or a list."""
        for name in names:
            value = self.backup.get(name)
            if isinstance(value, str):
                value = value.split("\n")
            if isinstance(value, list):
                return [line.strip() for line in value if isinstance(line, str)]
        return []

    def rules(self):
        host_rules = [l for l in self.lines("dynamicFilteringString") if l]
        url_rules = [l for l in self.lines("urlFilteringString") if l]
        custom = [l for l in host_rules if l.split()[0] not in INTERNAL_HOSTS]
        if not (custom or url_rules):
            return
        # uBlock Origin ignores these rules unless the user is an "advanced user".
        if not self.backup["userSettings"].get("advancedUserEnabled") and not self.force_rules:
            self.note(
                "%d dynamic rules were NOT converted: they have no effect in uBlock Origin while "
                '"I am an advanced user" is off. Use --force-rules to convert them anyway.'
                % len(custom + url_rules)
            )
            return
        for line in custom:
            parts = line.split()
            if len(parts) == 4:
                source, destination = to_ascii(parts[0]), to_ascii(parts[1])
                kind, action = parts[2:]
                if (source and destination and kind in RULE_TYPES and action in ACTIONS
                        and (destination == "*" or kind == "*")):
                    self.add("rule", f"{source} {destination} {kind}", action)
                    continue
            self.note(f"skipped invalid rule: {line}")
        for line in url_rules:
            parts = line.split()
            if len(parts) == 4:
                source, (url, kind, action) = to_ascii(parts[0]), parts[1:]
                if source and "://" in url and kind in URL_RULE_TYPES and action in ACTIONS:
                    self.add("url-rule", f"{source} {url} {kind}", action)
                    continue
            self.note(f"skipped invalid URL rule: {line}")

    def switches(self):
        for line in self.lines("hostnameSwitchesString"):
            parts = line.split()
            if not parts:
                continue
            if len(parts) == 3 and parts[1] in INTERNAL_HOSTS:
                continue
            if len(parts) == 3 and parts[0].endswith(":"):
                name, host, value = parts[0][:-1], to_ascii(parts[1]), parts[2]
                if name in SWITCHES and host and value in ("true", "false"):
                    self.add("switch", f"{name}: {host}", value)
                    continue
            self.note(f"skipped unknown switch: {line}")

    def trusted(self):
        for line in self.lines("whitelist", "netWhitelist"):
            if not line or line.startswith("#") or line in INTERNAL_HOSTS:
                continue
            directive = line if "/" in line else to_ascii(line)
            if directive:
                self.add("trusted", directive, True)
            else:
                self.note(f"skipped invalid trusted site: {line}")

    def lists(self):
        settings = self.backup["userSettings"]
        selected = self.backup.get("selectedFilterLists")
        if not isinstance(selected, list):
            return
        imported = settings.get("importedLists") or []
        external = settings.get("externalLists") or ""
        if isinstance(external, str):
            external = external.split()
        for key in (*DEFAULT_LISTS, *imported, *external):
            self.add("list", key, {"on": key in selected})
        for key in selected:
            if key != "user-filters":
                self.add("list", key, {"on": True})
        if "user-filters" not in selected and any(self.lines("userFilters")):
            self.note('"My filters" are switched off in uBlock Origin, but were converted')

    def filters(self):
        lines = [l for l in self.lines("userFilters") if l]
        for number, line in enumerate(lines, 1):
            self.add("userfilter", f"{number << 32:016x}-ubo", line)

    def settings(self):
        for name, value in self.backup["userSettings"].items():
            if name not in ("importedLists", "externalLists"):
                self.add("ext/ubo/settings", name, value)

    def snapshot(self):
        lines = [{"format": "browser-records", "major": 1, "minor": 0}]
        lines += [{"c": c, "k": k, "v": v} for (c, k), v in sorted(self.records.items(), key=lambda r: r[0])]
        return "".join(
            json.dumps(line, ensure_ascii=False, separators=(",", ":")) + "\n" for line in lines
        )

    def counts(self):
        result = {}
        for collection, _ in self.records:
            result[collection] = result.get(collection, 0) + 1
        return result


def convert(text, parts=PARTS, force_rules=False):
    """Converts the text of a backup file. Returns a Converter."""
    try:
        backup = json.loads(text)
    except ValueError as e:
        raise ImportFailed(f"this is not a JSON file: {e}") from None
    converter = Converter(backup, force_rules)
    for part in parts:
        getattr(converter, part)()
    return converter


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Convert a uBlock Origin backup into an import file for this browser."
    )
    parser.add_argument("backup", help="backup file written by uBlock Origin")
    parser.add_argument("-o", "--output", help="file to write (default: standard output)")
    parser.add_argument("--only", metavar="PARTS", help="comma-separated: " + ",".join(PARTS))
    parser.add_argument(
        "--force-rules", action="store_true",
        help='convert dynamic rules even if "I am an advanced user" is off',
    )
    args = parser.parse_args(argv)
    parts = args.only.split(",") if args.only else PARTS
    unknown = sorted(set(parts) - set(PARTS))
    if unknown:
        parser.error("unknown part: " + ", ".join(unknown))

    try:
        with open(args.backup, encoding="utf-8-sig") as f:
            converter = convert(f.read(), parts, args.force_rules)
        if args.output:
            with open(args.output, "w", encoding="utf-8", newline="\n") as f:
                f.write(converter.snapshot())
        else:
            sys.stdout.reconfigure(encoding="utf-8", newline="\n")
            sys.stdout.write(converter.snapshot())
    except (OSError, UnicodeDecodeError, ImportFailed) as e:
        print(f"error: {e}", file=sys.stderr)
        return 1

    for collection, count in sorted(converter.counts().items()):
        print(f"{count:6} {collection}", file=sys.stderr)
    for note in converter.notes:
        print(f"note: {note}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
