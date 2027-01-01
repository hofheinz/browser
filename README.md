# Browser

Two small, configurable web browsers, whose web engine is a part of the system and is updated with it
rather than with these programs:

- **for Android**, built on the system WebView. This page is mostly about it.
- **for Linux**, built on QtWebEngine and controlled by commands, keys and a configuration file, like
  qutebrowser. See [desktop/](desktop/README.md).

They share the code for filters, rules, bookmarks and synchronisation, and so can share the data.

## The app for Android

- Content blocking with uBlock Origin compatible filter lists and per-site rules
- Per-site control of JavaScript, external scripts, cookies and web storage
- Freely configurable toolbars
- Bookmarks in folders, which other browsers can read and write
- Encrypted synchronisation of bookmarks, settings and filters through your own storage: WebDAV,
  CalDAV, CardDAV, or a folder that another app copies. What is shared with which devices is up to you

**Status: in development.** It works in automated tests on Android 13 and 17, but has hardly been
used by people yet.

**Installing:** [releases](https://github.com/hofheinz/browser/releases) with a name like `v0.2.0` contain a
package for phones and tablets with Android 13 or later. It needs an up-to-date Android System WebView.
The [fingerprint](docs/RELEASING.md#the-key) of its signature can be checked.

- [docs/DESIGN.md](docs/DESIGN.md): how it works, and what it cannot do
- [docs/DESKTOP.md](docs/DESKTOP.md): the same for Linux, whose manual is in
  [desktop/manual](desktop/README.md#manual)
- [docs/FORMAT.md](docs/FORMAT.md): format of settings and synchronised files, for other clients
- [docs/RELEASING.md](docs/RELEASING.md): building and signing
- [tools/](tools/README.md): importing settings from uBlock Origin

License: [GPL-3.0](LICENSE). The app shows the licences of the libraries it contains; the
package `browser-doc` for Linux has them in `/usr/share/licenses/browser`.
