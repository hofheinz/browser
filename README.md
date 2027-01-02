# Browser

Two small, configurable web browsers, whose web engine is a part of the system and is updated with it
rather than with these programs:

| | |
|---|---|
| **[For Android](android/README.md)** | On phones and tablets, with the system WebView |
| **[For Linux](desktop/README.md)** | On computers, with QtWebEngine. Controlled by commands, keys and a configuration file |

Both block contents with filter lists for uBlock Origin, have rules for what each site may do, and delete the data of
sites that are not wanted any more. They share the code for filters, rules, bookmarks and synchronisation, and so they
can also share the data: encrypted, through storage of your own. Apart from that, they are independent of each other
and have their own [releases](https://github.com/hofheinz/browser/releases): `v0.2.0` is one for Android, and
`desktop-v0.1.0` one for Linux.

## Structure

| | |
|---|---|
| [android/](android/README.md) | The app, in Kotlin. [How it works](android/DESIGN.md) |
| [desktop/](desktop/README.md) | The browser for Linux, in Rust. [How it works](desktop/DESIGN.md), [manual](desktop/README.md#manual) |
| `core/` | What both share, a library in Rust: filters, rules, bookmarks, synchronisation |
| [docs/FORMAT.md](docs/FORMAT.md) | Format of settings and synchronised files, for other clients |
| [docs/RELEASING.md](docs/RELEASING.md) | Building, signing, releases, changing the name |
| [tools/](tools/README.md) | Importing settings from uBlock Origin, and what is needed for development |

License: [GPL-3.0](LICENSE). The app shows the licences of the libraries it contains; the
package `browser-doc` for Linux has them in `/usr/share/licenses/browser`.
