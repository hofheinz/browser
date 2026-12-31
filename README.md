# Browser

A small, configurable web browser for Android, built on the system WebView so that the web engine is
updated together with the device rather than with this app.

- Content blocking with uBlock Origin compatible filter lists and per-site rules
- Per-site control of JavaScript, external scripts, cookies and web storage
- Freely configurable toolbars
- Bookmarks in folders, which other browsers can read and write
- Encrypted synchronisation of settings and bookmarks through your own storage

**Status: in development.** It works in automated tests on Android 13 and 17, but has hardly been
used by people yet.

**Installing:** [releases](https://github.com/hofheinz/browser/releases) contain a package for
phones and tablets with Android 13 or later. It needs an up-to-date Android System WebView.
The [fingerprint](docs/RELEASING.md#the-key) of its signature can be checked.

- [docs/DESIGN.md](docs/DESIGN.md): how it works, and what it cannot do
- [docs/FORMAT.md](docs/FORMAT.md): format of settings and synchronised files, for other clients
- [docs/RELEASING.md](docs/RELEASING.md): building and signing
- [tools/](tools/README.md): importing settings from uBlock Origin

License: [GPL-3.0](LICENSE). The app shows the licences of the libraries it contains.
