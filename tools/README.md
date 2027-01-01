# Tools

| | |
|---|---|
| `ubo_import.py` | Converts a uBlock Origin backup into a file this browser can import. Runs on the desktop; see `--help` |
| `tests/` | `python3 -m unittest discover -s tools/tests` for the importer, `node --test tools/tests/page.test.mjs` for the page script (needs Playwright). `webdav.yaml` and `calendar.ini` configure servers for `SyncTest` of the app |
| `dev/` | Scripts used only during development |
