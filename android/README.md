# Browser for Android

A web browser on top of the system WebView, which is updated through the Play Store or with the system, and not with
this app.

- Content blocking with uBlock Origin compatible filter lists and per-site rules
- Per-site control of JavaScript, external scripts, cookies and web storage
- Freely configurable toolbars
- Bookmarks in folders, which other browsers can read and write
- Encrypted synchronisation of bookmarks, settings and filters through your own storage: WebDAV,
  CalDAV, CardDAV, or a folder that another app copies. What is shared with which devices is up to you, also with the
  [browser for Linux](../desktop/README.md)

**Status: in development.** It works in automated tests on Android 13 and 17, but has hardly been
used by people yet.

**Installing:** [releases](https://github.com/hofheinz/browser/releases) with a name like `v0.2.0` contain a
package for phones and tablets with Android 13 or later. It needs an up-to-date Android System WebView.
The [fingerprint](../docs/RELEASING.md#the-key) of its signature can be checked.

[Building it](../docs/RELEASING.md#building) needs the Android SDK and Rust. [DESIGN.md](DESIGN.md) explains how it
works inside, and what it cannot do. [ubo_import.py](../tools/README.md) converts the settings of uBlock Origin into a
file that the app can import.
