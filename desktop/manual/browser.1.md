# browser(1): a web browser controlled by commands and keys

```text
browser [<options>] [<address> | <words> | ':<commands>']…
```

Opens web pages with the engine QtWebEngine. Everything in it is a command, which can be typed, bound to a
key, put on a button, or sent from a shell. It blocks advertisements and tracking like uBlock Origin, and
deletes what sites have stored when they are closed.

Each argument is an address, a file, or words to search for. An argument that begins with `:` contains
commands. If the browser is running already, it does all this there: addresses open in new tabs, and without
arguments there is a new window.

This is the first of several pages:

- [browser(5)](browser.5.md): the configuration file, keys and bars.
- [browser-settings(5)](browser-settings.5.md): every setting.
- [browser-commands(5)](browser-commands.5.md): every command.
- [browser-sites(5)](browser-sites.5.md): what sites may do, rules and filter lists.
- [browser-forms(5)](browser-forms.5.md): password managers.
- [browser-sync(7)](browser-sync.7.md): synchronisation with other computers and phones.
- [browser-bookmarks(1)](browser-bookmarks.1.md): the program for bookmarks.

The same pages are also in the browser: `browser:help` leads to all of them, and `:help` with the name of a
command or setting explains it.

## Options

### `--config`

`--config <file>`

Uses this configuration file instead of `~/.config/browser/config`. The files for bookmarks, rules,
filters and dark pages are in the same directory. Use it together with `--data`: a browser that is running already ignores
it, and otherwise the bookmarks, rules and filters in that directory replace those that are stored.

### `--data`

`--data <folder>`

Uses this folder for everything else that is stored, instead of `~/.local/share/browser`. A browser with
another folder is another browser: it can run at the same time, and shares nothing with the first one.

### `--help`

Shows a short help.

### `--version`

Shows the version.

### `--`

What follows are only arguments, also if they begin with `--`.

## First steps

The window shows a page, and a line with its address at the bottom. There are no menus. Keys are commands,
as in `vi`:

| Keys | |
|---|---|
| `o` | Open an address, or search for words |
| `O` | The same in a new tab |
| `go` | Change the current address |
| `f` | Follow a link: each gets a label to type |
| `F` | The same, but open it in the background |
| `H` `L` | Back and forward |
| `r` `x` | Reload, and stop loading |
| `j` `k` | Scroll down and up |
| `<Space>` | Scroll by a page. With Shift, upwards |
| `gg` `G` | To the beginning and the end |
| `/` | Search in the page. `n` and `N` go to the next place and back |
| `+` `-` `=` | Larger, smaller, and as usual |
| `J` `K` | Next and previous tab |
| `gt` | Go to a tab by its name |
| `d` `u` | Close a tab, and open it again |
| `yy` `pp` | Copy the address, and open a copied one |
| `M` | Add a bookmark |
| `sj` `ss` | JavaScript of this site: off, only its own, or all; show what applies to it |
| `sd` | Show this site in dark colours, or as it is |
| `gf` `gS` | Fill in a form from a password manager, and store it there |
| `i` | Keys go to the page |
| `<Escape>` | Keys are commands again. Also ends everything else |
| `:` | Type a command |
| `<F1>` | Help |
| `ZZ` `ZQ` | End the browser, with the same tabs the next time or without |

A number in front of them often repeats a command: `3d` closes the third tab, and `5j` scrolls five times as
far. All keys are in `browser:keys`, and can be changed.

After `:`, a list shows the commands that fit. Tab goes through them, and after a space through options and
values. So `:set`, a space and Tab show all settings. Ctrl-p brings back what was typed before. Escape
leaves the line, and so does Backspace if it is empty. The line is edited with the usual keys, and those of
a shell. All of them are bound to the command `line`, and can be changed like other keys.

If you click into a text field, the keys go to the page. The bar then shows `insert`. Escape ends this.

## Questions

Questions appear at the bottom, with the site that asks. The possible answers are in front of them: mostly
`y` and `n`, and for permissions `A` and `N` for *always* and *never*. Escape means no. If a server cannot
prove who it is, the answer that goes on nevertheless is a capital `Y`.

While you are typing into a page, no key answers a question, as a page could choose the moment for it. Press
Escape first. For the same reason, keys only count half a second after the last one. Only messages and
questions that are part of the page itself can be answered at once, as it waits for them.

## Private windows

`gp` opens a page in a private window, which has a different colour. Its pages and what they store are never
written to the disk, and it does not remember pages, closed tabs or typed lines. All private windows share
their cookies, but not with others, and these are deleted when the last private tab is closed. What you ask
for stays: downloads, bookmarks, and rules, also those that the answers *always* and *never* make. Messages
and the list of downloads stay until the browser ends.

Other windows also leave little behind. Cookies and other data of a site are deleted when the last tab is
closed in which it was open, even if that tab shows another site by now. The switches `cookies` and
`storage` can allow more. Visited pages are only remembered until the end, unless `history.days` is set.

## Pages of the browser

### `browser:start`

What a new window shows: bookmarks, and the most important keys.

### `browser:help`

An overview of all of these, and of the manual.

### `browser:settings`

All settings with their current values.

### `browser:commands`

All commands.

### `browser:keys`

All keys that are bound, and all aliases.

### `browser:bars`

What can be on a bar.

### `browser:site`

What applies to the current site, and what the page has loaded.

### `browser:lists`

Filter lists.

### `browser:bookmarks`

Bookmarks.

### `browser:downloads`

Downloads.

### `browser:messages`

The last 200 messages.

### `browser:sync`

State of the synchronisation.

### `browser:version`

Versions of the browser and its engine.

## Control from a shell

If an argument begins with `:`, the browser runs the commands in it. If it was running already, what they
report is printed, and if one of them fails, the status is 1. This is only what is known at once, and not
the end of a download or what a program writes. `get` prints values, and [browser(5)](browser.5.md) lists
them all:

```sh
browser ':get {url}'
browser ':tab-select news ;; reload'
browser ':open --private example.org'
```

The commands apply to the window that was used last.

## Security updates

The engine, QtWebEngine, belongs to the distribution and is updated with it. This is important, as security
holes are found in it every month. So update the system regularly, and start the browser again afterwards.
At the start, the browser warns if it has seen no new engine for too long, see `engine.max-age` in
[browser-settings(5)](browser-settings.5.md). `browser:version` shows its version and the newest security
fixes in it.

The browser does not run as `root`, as pages would then run without their sandbox.

## Files

### `~/.config/browser/config`

The configuration. It does not have to exist. See [browser(5)](browser.5.md).

### `~/.config/browser/bookmarks`

Bookmarks. See [browser-bookmarks(1)](browser-bookmarks.1.md).

### `~/.config/browser/rules`

What sites may do. See [browser-sites(5)](browser-sites.5.md).

### `~/.config/browser/filters`

Filters of your own. See the same page.

### `~/.config/browser/dark.css`

Rules of your own for dark pages. See [browser-settings(5)](browser-settings.5.md).

### `~/.local/share/browser`

Everything that the browser stores itself: bookmarks, rules and filters in its own form, filter lists, data
of sites that may keep them and the names of these sites, and, if they are wanted, tabs for the next start,
visited pages and the key for synchronisation. Only you can read it.

### `$XDG_RUNTIME_DIR/browser`

The socket for other programs, the cache, and files for programs that the browser starts. This directory
normally is only in memory.

## Environment

### `XDG_CONFIG_HOME`

Used instead of `~/.config`.

### `XDG_DATA_HOME`

Used instead of `~/.local/share`.

### `XDG_RUNTIME_DIR`

Directory for the socket and the cache. Without it, they are in `/tmp/browser-` and the number of the user,
which may be on the disk.

### `https_proxy`

Proxy for encrypted connections, for pages as well as for filter lists and synchronisation:
`https_proxy=http://localhost:8080`.

### `http_proxy`

The same for connections without encryption.

### `no_proxy`

Hosts for which none of them is used, separated by commas.

### `LANG`

Together with the setting `languages`, decides which filter lists for single languages are on by default.
`LC_ALL` and `LC_MESSAGES` come first.

### `XCURSOR_THEME`

Theme of the mouse pointer, if the setting `pointer.theme` is empty.

### `XCURSOR_SIZE`

Size of the mouse pointer in pixels, if the setting `pointer.size` is 0.

### `XCURSOR_PATH`

Directories with themes of the mouse pointer, separated by colons, instead of the usual ones.

### `QT_QPA_PLATFORM`

Whether to use `wayland` or `xcb`, which is X11. Normally, Qt finds out itself.

### `QT_SCALE_FACTOR`

Makes everything larger, including the bars, for example `1.5`.

### `QTWEBENGINE_DICTIONARIES_PATH`

Directory with dictionaries, see `web.spelling` in [browser-settings(5)](browser-settings.5.md).

Programs that the browser starts get more variables, which [browser(5)](browser.5.md) lists.

## Signals

`SIGTERM`, `SIGINT` and `SIGHUP` end the browser like the command `quit`, so that data of sites are deleted.
If it was killed in another way, this happens at the next start.

## Exit status

0 if everything went well. 1 if the browser could not be started, if an option is wrong, or if a command
that was sent to a running browser has failed at once.

## Examples

Open a page and a search, in two tabs:

```sh
browser example.org 'weather tomorrow'
```

Use a separate browser with its own settings and data, for example for work:

```sh
browser --config ~/work/browser/config --data ~/work/browser/data
```

Use it for links in other programs:

```sh
xdg-settings set default-web-browser browser.desktop
```

Remember the address of the current page, for example with a key of the window manager:

```sh
browser ':get {url}' >> ~/urls
```

## See also

[browser(5)](browser.5.md), [browser-settings(5)](browser-settings.5.md),
[browser-commands(5)](browser-commands.5.md), [browser-sites(5)](browser-sites.5.md),
[browser-forms(5)](browser-forms.5.md), [browser-sync(7)](browser-sync.7.md),
[browser-bookmarks(1)](browser-bookmarks.1.md)
