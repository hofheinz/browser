import contextlib
import io
import json
import pathlib
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import ubo_import  # noqa: E402

BACKUP = (HERE / "ubo_backup.json").read_text(encoding="utf-8")
# Also read by core/browser-core/tests/ubo_import.rs, which checks that the core accepts it.
EXPECTED = HERE.parents[1] / "core/testdata/ubo_import.records.jsonl"


def changed(**fields):
    return json.dumps({**json.loads(BACKUP), **fields})


class Import(unittest.TestCase):
    maxDiff = None

    def test_full_backup(self):
        converter = ubo_import.convert(BACKUP)
        self.assertEqual(converter.snapshot(), EXPECTED.read_text(encoding="utf-8"))
        self.assertEqual(converter.notes, [
            "skipped invalid rule: news.example cdn.example image block",
            "skipped invalid rule: * * banana block",
            "skipped invalid URL rule: * https://ads.example/ main_frame block",
            "skipped unknown switch: no-future-thing: news.example true",
        ])

    def test_rules_without_effect_are_not_converted(self):
        text = changed(userSettings={})
        converter = ubo_import.convert(text)
        self.assertNotIn("rule", converter.counts())
        self.assertIn("NOT converted", converter.notes[0])
        self.assertEqual(ubo_import.convert(text, force_rules=True).counts()["rule"], 4)

    def test_untouched_ubo_has_nothing_to_warn_about(self):
        text = changed(userSettings={}, urlFilteringString="",
                       dynamicFilteringString="behind-the-scene * * noop",
                       hostnameSwitchesString="no-large-media: behind-the-scene false")
        converter = ubo_import.convert(text)
        self.assertEqual(converter.notes, [])
        self.assertNotIn("switch", converter.counts())

    def test_old_backup_format(self):
        text = changed(whitelist=None, netWhitelist="a.example\nb.example", userFilters="x\r\n\ny")
        converter = ubo_import.convert(text, ("trusted", "filters"))
        self.assertEqual(converter.counts(), {"trusted": 2, "userfilter": 2})
        self.assertEqual(sorted(converter.records.values(), key=str), [True, True, "x", "y"])

    def test_disabled_default_list(self):
        records = ubo_import.convert(BACKUP).records
        self.assertEqual(records[("list", "plowe-0")], {"on": False})
        self.assertEqual(records[("list", "DEU-0")], {"on": True})
        self.assertEqual(records[("list", "https://lists.example/b.txt")], {"on": False})

    def test_not_a_backup(self):
        for text in ("", "[]", "{}", "no json"):
            with self.assertRaises(ubo_import.ImportFailed):
                ubo_import.convert(text)

    def test_command_line(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder) / "out.jsonl"
            errors = io.StringIO()
            with contextlib.redirect_stderr(errors):
                status = ubo_import.main([str(HERE / "ubo_backup.json"), "-o", str(out)])
            self.assertEqual(status, 0)
            self.assertEqual(out.read_bytes(), EXPECTED.read_bytes())
            self.assertIn("4 trusted", errors.getvalue())
            with contextlib.redirect_stderr(errors):
                self.assertEqual(ubo_import.main([str(out)]), 1)


if __name__ == "__main__":
    unittest.main()
