# Browser for Linux

A web browser controlled by commands, keys and a text file, like qutebrowser. The engine, QtWebEngine
(Chromium), belongs to the distribution and is updated with it. Written in Rust.

- Filter lists of uBlock Origin, and rules for each site: JavaScript, third parties, cookies, storage
- No data of sites stay when their last tab is closed, unless you say so
- Hints: follow links and fill in fields without a mouse
- Every key, bar, colour and button can be configured
- Dark pages, with one of two small style sheets and rules of your own
- Any password manager, through two commands
- Encrypted synchronisation of bookmarks, rules and filters with other computers and the
  [Android app](../android/README.md)

**Status: new.** It is tested automatically on Alpine edge, but has hardly been used by people yet.

## Manual

Every setting and command is explained in the manual, which is part of the browser: `F1` or `:help` leads to all
pages, and `:help tab.max` to a single setting or command. The same pages as manpages, for `man browser`, are in the
package `browser-doc`.

| | |
|---|---|
| [browser(1)](manual/browser.1.md) | Starting it, first steps, its own pages, files, environment |
| [browser(5)](manual/browser.5.md) | The configuration file, keys and bars, all defaults |
| [browser-settings(5)](manual/browser-settings.5.md) | Every setting |
| [browser-commands(5)](manual/browser-commands.5.md) | Every command |
| [browser-sites(5)](manual/browser-sites.5.md) | What sites may do, rules, filter lists |
| [browser-forms(5)](manual/browser-forms.5.md) | Password managers, with an example for `pass` |
| [browser-sync(7)](manual/browser-sync.7.md) | Synchronisation |
| [browser-bookmarks(1)](manual/browser-bookmarks.1.md) | The program for bookmarks |

[DESIGN.md](DESIGN.md) explains how the browser works inside, and its limits.

## Installing

For Alpine Linux edge. Either build the package from this repository, which takes some minutes:

```
doas apk add alpine-sdk
doas addgroup $USER abuild        # then log in again
abuild-keygen --append --install
git clone https://github.com/hofheinz/browser && cd browser
desktop/packaging/build.sh
doas apk add desktop/target/package/browser-*.apk mandoc
```

Or download both packages of a [release](https://github.com/hofheinz/browser/releases) whose name begins with
`desktop-`. They are not signed with a key that `apk` knows, so compare the checksums, and then:

```
doas apk add --allow-untrusted ./browser-*.apk mandoc
```

`browser-<version>.apk` is the program. `browser-doc-<version>.apk` has the manpages and licences, and `mandoc` shows
them. Without these two, `man browser` finds nothing, but the browser has the same manual inside.

Elsewhere, `cargo build --release --workspace` in this directory needs Rust, a C++ compiler, and the
development files of QtWebEngine 6 and libcurl.

Pages need fonts, for example the package `font-dejavu`. Alpine has no Widevine, so services that insist on it
do not play; other videos do.

## First steps

| Key | |
|---|---|
| `o`, `O` | Open an address or search, in this tab or a new one |
| `f`, `F` | Labels on links: follow, or open in the background |
| `H`, `L`, `r` | Back, forward, reload |
| `J`, `K`, `d`, `u` | Next and previous tab, close it, open it again |
| `/`, `n`, `N` | Search in the page |
| `sj`, `ss` | JavaScript for this site: off, only its own, or all; everything about this site |
| `gf`, `gS` | Fill in a form from the password manager, or store it there |
| `i`, `Escape` | Keys go to the page, or to the browser again. A click into a text field does the first, too |
| `y`, `n`, … | Answer a question at the bottom, after Escape if you were typing into the page |
| `:` | Type a command. The Tab key completes it, `:help` explains it |

The pages `browser:commands`, `browser:keys`, `browser:settings` and `browser:bars` list everything there is, with the
current values.

## Configuration

`~/.config/browser/config` contains commands, one per line: the same that can be typed after `:`, bound to
keys, put on buttons, or sent from a shell with `browser ':command'`. The browser notices when the file
changes. An example:

```
set font Iosevka 11
set start-page https://example.org/
set search.w https://en.wikipedia.org/w/index.php?search={}
set editor foot vi {file}
set handler.mailto foot aerc {url}

bind gw open --tab https://en.wikipedia.org/
bind <Ctrl-m> spawn mpv {url}
bind ;m hint links spawn mpv {link}
bind zz zoom 150 ;; scroll top
bind yp spawn --shell printf %s "$BROWSER_TITLE" | wl-copy
unbind ZZ

bar --tabs=2 top tabs*
bar bottom mode keys button(text="[fill]",click="fill") url* blocked javascript scroll
```

In the same directory are `bookmarks`, `rules` and `filters`, which can be edited in the same way, and are
synchronised. The setting for the size of all pages is among the rules, for example: `zoom: * 120`.

## Password manager

```
set form.query my-password-menu
set form.store my-password-store
```

`fill` runs the first one, which gets the address of the page and prints a JSON object with the fields. `store` gives
such an object to the second one. Addresses, the names of entries and those of fields can have the format that your
password manager likes best, for example:

```
set form.query.url {scheme}://{host}
set form.store.url {scheme}://{host}
set form.fields {autocomplete} {name} #{id} {type}
```

[browser-forms(5)](manual/browser-forms.5.md) explains all of this, and has an example with two short scripts for
`pass`.

## Bookmarks

`M` adds the page. Apart from that, they are lines in a [text file](../docs/FORMAT.md#6-bookmarks-as-text).
The program `browser-bookmarks` works with it, whether the browser is running or not:

```
browser-bookmarks add --folder=News/Science https://science.example/ Science
browser-bookmarks find science
browser-bookmarks import bookmarks.html
browser-bookmarks export --format=html > bookmarks.html
```

## Synchronisation

The same targets as in the Android app: WebDAV, CalDAV, CardDAV, or a folder that another program copies.

```
set sync.kind webdav
set sync.url https://dav.example.org/browser
set sync.user name
set --output sync.password my-password-tool dav
```

Then `:sync-connect` asks for the password that encrypts the data, which has to be the same as on the phone. By
default, this happens a minute after changes, once a day, and with `:sync`. `browser:sync` shows the state, and
what is shared with which devices.
