# Browser for Linux

A web browser controlled by commands, keys and a text file, like qutebrowser. The engine, QtWebEngine
(Chromium), belongs to the distribution and is updated with it. Written in Rust.

- Filter lists of uBlock Origin, and rules for each site: JavaScript, third parties, cookies, storage
- No data of sites stay when their last tab is closed, unless you say so
- Hints: follow links and fill in fields without a mouse
- Every key, bar, colour and button can be configured
- Any password manager, through two commands
- Encrypted synchronisation of bookmarks, rules and filters with other computers and the
  [Android app](../README.md)

**Status: new.** It is tested automatically on Alpine edge, but has hardly been used by people yet.

[docs/DESKTOP.md](../docs/DESKTOP.md) explains how it works, and its limits.

## Installing

For Alpine Linux edge. Either build the package from this repository, which takes some minutes:

```
doas apk add alpine-sdk
doas addgroup $USER abuild        # then log in again
abuild-keygen --append --install
git clone https://github.com/hofheinz/browser && cd browser
desktop/packaging/build.sh
doas apk add desktop/target/package/browser-0*.apk
```

Or take the one from a [release](https://github.com/hofheinz/browser/releases) whose name begins with
`desktop-`. It is not signed with a key that `apk` knows, so compare its checksum and use
`apk add --allow-untrusted`.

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
| `sj`, `ss` | JavaScript on or off for this site, everything about this site |
| `gf`, `gS` | Fill in a form from the password manager, or store it there |
| `i`, `Escape` | Keys go to the page, or to the browser again. A click into a text field does the first, too |
| `y`, `n`, … | Answer a question at the bottom, after Escape if you were typing into the page |
| `:` | Type a command. The Tab key completes it, `:help` explains it |

The pages `browser:help`, `browser:commands`, `browser:keys`, `browser:settings` and `browser:bars` list
everything there is, with the current values.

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

Values like `{title}` and `{selection}` are always one argument. Titles can begin with `-`, which programs take for
an option. Therefore the browser refuses this, unless `--` is in front of it: `spawn notify-send -- {title}`.

Text that is pasted into the prompt is a value, too. Commands cannot be pasted, because pages can change what is copied.
Whoever wants it nevertheless can `set prompt.paste-commands true`.

In the same directory are `bookmarks`, `rules` and `filters`, which can be edited in the same way, and are
synchronised. The setting for the size of all pages is among the rules, for example: `zoom: * 120`.

## Password manager

```
set form.query my-password-menu
set form.store my-password-store
```

`fill` runs the first one. It finds the address of the page on standard input, in `$BROWSER_URL`, or as an
argument if `{url}` is written here, and prints a JSON object such as

```
{"eid": "form.52077216350916480271", "type": "form", "url": "https://www.example.org",
 "field.user:text": "name", "field.pass:password": "secret"}
```

`store` gives such an object to the second one, on standard input. The
[details](../docs/DESKTOP.md#8-password-manager) also explain what happens in unusual cases.

A store that keeps one file per entry, encrypted with `age`, could be as short as this:

```
#!/bin/sh
# my-password-store
umask 077
entry=$(cat)
number=$(printf %s "$entry" | jq -r '.eid | ltrimstr("form.")')
case $number in '' | *[!0-9]*) exit 1 ;; esac
printf %s "$entry" | age -R ~/.passwords/key.pub -o ~/.passwords/form."$number".age
```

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
set sync.password my-password-tool dav
```

Then `:sync-connect` asks for the password that encrypts the data, which has to be the same as on the phone. By
default, this happens a minute after changes, once a day, and with `:sync`. `browser:sync` shows the state, and
what is shared with which devices.
