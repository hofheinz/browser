# Browser for Linux: design

How to install and use it is in [README.md](README.md). This is about how it works, and why. Priorities, in order:
secure (which includes privacy), configurable, minimal. The app for Android is described in
[android/DESIGN.md](../android/DESIGN.md).

## 1. Engine

**QtWebEngine**, the engine of qutebrowser. It is Chromium without its services and its user
interface, and distributions package it as a library. Our program is linked to that library and
never contains a copy, so an update of the distribution's package is all it takes.

How fast that is, measured on the history of Alpine's packages (edge, January 2025 to December 2026;
days between two updates):

| Package | Median | Longest |
|---|---|---|
| `chromium` | 7 | 28 |
| `firefox` | 13 | 77 |
| `qt6-qtwebengine` | 5 | 150 |
| `webkit2gtk-6.0` | 43 | 546 |

The one long gap of QtWebEngine is the weak point: a promise of a distribution is only as good as the
people behind it. `browser:version` therefore shows which Chromium release the security fixes come
from, and the browser warns if the engine has not changed for `engine.max-age` days.

What does not work: **Widevine**, because Google offers it neither for musl nor to others than
browser makers. Services that insist on it refuse to play. All other video works, as Alpine builds the
engine with the usual formats (H.264, AAC) and its own FFmpeg.

## 2. Structure

```
desktop/                 a Cargo workspace of its own, with its own version, tags, tests and package
  src/backend/mod.rs     what the browser needs from an engine, as Rust traits
  src/backend/qt/        QtWebEngine: about 1000 lines of C++ that only translate, and their Rust side
  src/…                  everything else, in Rust, without any reference to Qt
  src/app/page.js        our script in pages: hints, forms, scrolling
  bookmarks/             the program browser-bookmarks
  packaging/             the package for Alpine
  tests/engine.rs        tests of the whole program with the real engine
core/                    rules, filters, bookmarks, synchronisation: shared with Android
```

Another engine needs another directory next to `qt`. The logic is tested with a pretended engine that
only records what it is told, which also proves that nothing depends on Qt.

What the engine reports is queued, and handled when the engine is not in the middle of something: some of
its functions must not be called while it waits for an answer.

The program runs on one thread, apart from work that takes long (filter lists, synchronisation,
external commands). One process serves all windows. Starting the program again hands the command line
over to it through a socket that only the user can open.

## 3. Configuration

`~/.config/browser/config` is a list of commands, one per line. **There is only one language**: what
can be written in this file can also be typed after `:`, bound to a key, put on a button, or sent from
a shell with `browser ':command'`.

```
# A comment: a line that starts with #.
set font monospace 11
set start-page https://example.org/
set search.w https://en.wikipedia.org/w/index.php?search={}
bind gw open --tab https://en.wikipedia.org/
bind <Ctrl-m> spawn mpv {url}
bind zz zoom 150 ;; scroll top
bind --mode=insert <Ctrl-e> edit-text
alias n open --tab
bar top tabs*
bar bottom mode keys url* button(text="[fill]",click="fill") blocked scroll
source ~/.config/browser/more
set --output sync.password pass show dav
```

- Words are separated by spaces. `'…'` keeps everything as it is, in `"…"` a backslash makes the next
  character an ordinary one. ` ;; ` separates commands, and so does ` || ` if the second one is only for the
  case that the first one fails.
- `{url}`, `{title}`, `{host}`, `{selection}`, `{clipboard}`, `{primary}`, `{count}`, … are replaced
  when a command runs, after it was split into words. So a title can never become a second argument.
  No shell is involved unless asked for (`spawn --shell`), and then these values are only available as
  environment variables.
- Each of them can have a width and a greatest length, written as in Python: `{title:^20}`, `{random:.8}`. This
  is part of replacing names, so it works everywhere, and no setting needs another one for it.
- A line with a mistake is reported with its number, and all others still apply. `config-reload` reads
  the file again; settings that are no longer in it get their default back.
- `set` and `bind` typed after `:` last until the browser ends. With `--save`, the line is also written
  to the file, in place of an older one for the same thing. Comments and order stay as they are.
- The browser notices at once when the file changes, and reads it again. What was changed with `set` without
  `--save` is lost then. It may be a link to a file elsewhere.
- Each setting and each file to `source` can be the output of a program (`--output`), so that there is nothing
  special about passwords. Most are needed at once: at the start, the browser waits for them, and when the
  file is read again, it first collects all output in another thread and then changes everything together. Only the
  settings that say where and as whom to synchronise wait until this happens, as their programs may ask for a
  password.
- `browser:settings`, `browser:commands` and `browser:keys` list everything there is, with its current
  value.

**Three more files** are in the same directory, because they can be synchronised, unlike settings and keys:

| | |
|---|---|
| `bookmarks` | One per line: an address, then a title. `[News/Science]` begins a folder. [FORMAT.md](../docs/FORMAT.md#6-bookmarks-as-text) |
| `rules` | What [sites may do](#sites): `a.example * 3p-script block`, `no-scripting: a.example true` |
| `filters` | Own filters, as in uBlock Origin |

They can be changed with any editor or program, for example `browser-bookmarks`, while the browser is running
or not. They are only another view of the store of the shared core, which has the same format as on the
phone. So when one of them was edited, every line is compared with the store, and only what is really
different becomes a change that other devices get. If the store changes, by a command or by another device,
the files are written again. Comments stay.

`dark.css`, with own rules for [dark pages](#dark-pages), is not synchronised.

## 4. Commands

A command has a name, options and arguments; `:help <command>` explains it, and the prompt completes
names, options and values. `browser:commands` explains all of them. Groups:

| | |
|---|---|
| Pages | `open` (in this tab, `--tab`, `--background`, `--window`, `--private`), `back`, `forward`, `reload`, `stop`, `home`, `up`, `increment`, `decrement`, `save`, `print`, `download`, `view-source`, `inspect`, `zoom`, `find`, `find-next`, `find-previous`, `scroll` |
| Tabs, windows | `tab-close`, `tab-next`, `tab-previous`, `tab-select`, `tab-move`, `tab-clone`, `tab-only`, `tab-reopen`, `tab-detach`, `tab-mute`, `window-close`, `fullscreen`, `quit` |
| Without a mouse | `hint`, `insert`, `mode`, `prompt`, `press`, `keys`, `edit-text`, `focus-input`, `escape` |
| In the prompt | `accept`, `complete`, `recall`, `line` (everything that edits it) |
| Text | `yank`, `text` (copy, cut, paste, undo, …) |
| Forms | `fill`, `store` |
| Sites | `site`, `rule`, `trust`, `keep-changes`, `forget-changes`, `edit`, `list`, `lists-update`, `clear-data`, `import`, `export` |
| Bookmarks | `bookmark-add`, `bookmark-remove` |
| Synchronisation | `sync`, `sync-connect`, `sync-disconnect`, `sync-share` |
| Configuration | `set`, `toggle`, `cycle`, `reset`, `bind`, `unbind`, `alias`, `bar`, `source`, `config-reload` |
| Programs | `spawn`, `js`, `repeat`, `again`, `later`, `message`, `get`, `help`, `download-open`, `download-cancel` |

Keys are bound per **mode**: `normal`, `insert` (keys go to the page), `pass` (all of them, except for
the one that ends it), `prompt` (typing in the line of the browser) and `hint`. Sequences (`gg`) and
counts (`3J`) work as in vi. Mouse buttons and the wheel can be bound like keys.

A command that has nothing to do, such as `line left` at the start, fails without a message. Together with
` || `, this is enough for keys that do different things at different times, without a setting for each
case: `escape --empty || line delete-left` is what Backspace does.

### Sites

`site` changes a switch for the site of the page, for its host, or for all sites. These three are kept apart,
and the most specific one counts, so the order in which they were set does not matter. Nothing that was set for a
site is deleted when something is set for all. Otherwise, somebody who wants another default would lose all
exceptions without noticing it. `default` is what deletes one. The message after a change says so if something
more specific still counts for the page.

Instead of a command for each way to go from value to value, `site` accepts several values and goes to the
next one. So there is no need to know which states there are, and a key can leave out some of them. The current
value is that of the scope that is changed. For `--everywhere`, it is not the one of the page, as a page with a
value of its own would otherwise give the same answer each time.

**JavaScript** has three values: `off`, `first-party` and `on`. uBlock Origin spreads them over its switch
`no-scripting` and the rule `* 3p-script`, and this is also how they are stored, because its settings can be
imported, phones have the same rules, and older versions know nothing else. `javascript` is only a name of
`site`, of bars and of `browser:site` for both together. With `on`, the rule is `noop` and not just absent, as this
is what makes a site an exception if scripts of others are blocked everywhere.

## 5. Window

A window is a page and any number of **bars**: single lines of text in a configurable font, at the top
or at the bottom. There are no menus, no dialogs, and no icons. Each `bar` line in the configuration
adds one, and consists of elements:

```
bar     = "bar" [ "--tabs=" number ] ( "top" | "bottom" ) { element }
element = name [ "*" [ weight ] ] [ "(" setting { "," setting } ")" ]
```

| Element | |
|---|---|
| `tabs` | The tab bar |
| `url` | Address. A click makes it editable |
| `title`, `mode`, `keys`, `scroll`, `zoom`, `progress`, `blocked`, `javascript`, `cookies`, `hover`, `found`, `downloads`, `message`, `sync`, `index`, `total`, `private`, `audio`, … | The value of the same name; takes no space if it is empty |
| `text(text="…")` | Any text, with `{…}` for the values above |
| `button(text="…",click="command")` | The same; only a clearer name |
| `space` | Nothing. `space*` pushes what follows to the other side |

With `--tabs=2`, a bar is only there if the window has at least two tabs.

`*` makes an element share the remaining width, in proportion to its weight. Every element accepts
`text`, `click`, `middle`, `right`, `wheel-up`, `wheel-down` (commands), `width`, `min`, `max` (in
characters), `align`, `padding` (also in characters), `bold`, `foreground` and `background`. For `url`,
`text="{host}{path}"` and the like say what is shown, and the host still has its colour and is the last
to be cut off.

A text knows which of its parts are values. If there is too little space, only these get shorter, the longest one
first, and the host last and from its beginning. So spaces around a title (`set tab.text '  {title}  '`) or a
bracket after it always stay.

Whatever has to be typed or answered appears in **one line above the bottom bar**, or below the top bar
(`prompt.position`), together with completions or explanations as lines next to it, and disappears afterwards: commands, addresses, a search,
names for downloads, and questions. Questions of pages (`alert`, permissions, logins) also appear there,
always with the site that asks. They cannot cover the address, and pages cannot imitate them because
they cannot draw there.

### The line for typing

The engine's toolkit only draws the text, and inserts characters. Every other key is a command, and the
cursor is drawn by the browser, as that of the toolkit has only one shape and blinks the same way everywhere.
A prompt can begin with a text that cannot be changed (`prompt --fixed=open`). The toolkit does not know
about it: it is drawn in front of the line, and the browser puts both together to complete, to remember and
to run it, and to decide what may be pasted. So no way of editing can get there.

While a key is held down, it only repeats what it was pressed for. Once the mode has changed, or a question
has appeared or gone, nothing happens until it is pressed again.

What was typed into the line is forgotten when it closes, including what `undo` and `paste-deleted` know, as
the next line is the same object, and may have been a password before.

### Dark pages

The setting `color-scheme` is what pages are told that the user likes. The switch `dark` is for those that do
not care, with a value for each site like all switches. `force` is the dark mode of the engine. `css` adds one
style sheet: one of two that are built in (`src/dark/`), with the colours from the settings in place of
variables, and the rules of the user in `dark.css`, where `@site host { … }` is for single sites. There is no
analysis of the page's own styles, which would be slow, long, and never finished. Instead, everything gets
the same few colours (`flat`), or is inverted (`invert`).

Pictures and gradients are the exception, as a style sheet cannot tell a bright area from an icon. So the
script looks at the background of each element once, when it appears and before it is drawn: whether it covers
the element, and whether there is something in front of it. Then the element gets a mark, for which the style
sheet has a rule: a light gradient goes, and a picture becomes dark. The mark is an attribute that pages can see,
like the colours, so its name is another random one in each document.

The script of the browser adds the style sheet to each document and each component before anything is drawn,
and takes it out of effect if the page turns out to be dark by itself. The rules are in layers, as `!important`
there is stronger than that of the page, and those of the user are in the first one, which is the strongest.
Pages only see what counts for them, and no names of settings or other sites.

### Before there is a page

The engine shows an empty space until a page has something to draw, and again when the next page comes from
another site, as this is another process. It is white if nobody says otherwise. The browser does: for a new
tab, it is the colour that fits what pages are going to look like (`color.page.background`). Afterwards, the script
in the page tells which colour the page has, and this is the one that stays until the next page is drawn.

This colour is also what is behind a page that has none of its own. Such a page expects white, and its texts
are black. So as soon as such a page has something to be read, the space becomes white.

## 6. Addresses, and words to search for

What is typed is an address if it has a scheme, or is a file that exists, or if it fits the regular expression
in `open.address`. Everything else is searched for with `search.default`, and never looked up as a name of a
server, which others in the network could see. If nothing can be searched for, there is an error and not a guess.

## 7. Scrolling

The keys of the browser belong to commands, and `scroll` moves the page by a script in it, which finds the area
that can be moved, like the engine does for its own keys. It does so in `scroll.duration`, like a spring without
swinging: each new command only changes where the page has to go and keeps its speed, so that a key that is
held moves it evenly, whatever the rate of the keyboard. With `0`, it jumps.

## 8. Hints

`hint` shows a short label at everything that can be clicked, and typing the label activates it. The
letters, the kinds of elements (`set hint.links a[href]`, or any other name) and what happens are
configurable: follow, open in a tab or in the background, copy the address, download, hover, focus, put
into the prompt, or give to a program (`hint links spawn mpv {link}`).

Labels are drawn by a script that runs apart from the scripts of the page, in an element whose contents
the page cannot read. All frames are covered, also those of other sites. Following is a real click of the
mouse at the right place whenever possible, so that pages behave as usual. Only if something else covers that
place, the element is activated by the script.

## 9. Security and privacy

What each switch of the shared rules does, and how:

| Control | Mechanism | Strength |
|---|---|---|
| JavaScript | Setting of the engine, chosen for each page before it loads, also after redirects and forms | Engine |
| Inline scripts, types of requests | Rules and lists are asked for every request, with its real type and origin. Policies for inline scripts are added by our script | Engine |
| Scripts of other sites | The same, and [no scripts at all](../android/DESIGN.md#31-rules-a-strict-superset-of-ubos-rule-text) in their frames | Engine |
| Third-party cookies and storage | Filter of the engine. It covers cookies, `localStorage`, IndexedDB, caches and service workers | Engine |
| Cookies and storage of a site off | The same filter | Engine |
| Cookies allowed, storage not | Script, as on Android | Script |
| Session only (default) | Deleted when the last tab closes in which the site was open, when the browser ends, and, after a crash, at the next start. QtWebEngine does not tell which cookies are there from earlier sessions, so its developer tools list them before the first page | Engine |
| Private tabs | A profile that exists only in memory | Engine |
| Hiding elements, scriptlets | Our script, as on Android, but in two parts: most of it runs apart from the scripts of the page | Script |

Compared to the Android app, the gaps listed there for redirects, types of requests, WebSockets, forms
and single hosts do not exist, as QtWebEngine reports all of this. Further decisions:

- **Every site has processes of its own** (`--site-per-process`), which QtWebEngine does not do by
  itself. This costs memory, and is what stops a successful attack at the border of a site. The browser
  refuses to run as root, where the engine would only work without its sandbox.
- **Encrypted by default.** Addresses without a scheme and links to `http:` are tried with `https:`. If
  that fails, a question offers to go on without. Forms that would be sent without encryption are not changed
  on their way, but asked about.
- **Permissions** (camera, microphone, location, notifications, screen, clipboard, files) are refused or
  asked for. Answers last for the visit, or are kept as switches of the site.
- **Questions cannot be answered by accident**, as a page knows when somebody is typing and could choose
  the moment. While keys go to the page (insert mode) or to hints, they never answer a question. It waits
  until Escape is pressed or it is clicked. The same holds if a page may have ended this, by loading another one,
  or by opening, closing or showing a window, as whoever is typing may not have noticed. Keys also do not count until half a second without
  any other has passed, and answers that last (*always*, *never*) need Shift. Exceptions are the page's own
  dialogs, for which the page is waiting, too.
- **Every question of a page says who asks**, also if the page has no address of its own. Only those of the
  browser do not name a site. If a page fills the screen, a line says which one and how to end it. The address of
  the link under the mouse cannot take away the space for the address of the page.
- **Values from pages are only ever values.** Addresses, titles and selected texts cannot become commands, options,
  or variables, neither in programs nor in the prompt, where the line is read once more. This includes everything
  that is pasted into the prompt, as pages can change what is copied: `;;` loses one of its semicolons, for example, and
  where a command, an option or a script is expected, nothing can be pasted, unless `prompt.paste-commands` is
  set. `javascript:` only runs if it is typed or a bookmark, and not if it is pasted or a link.
  In the name of a file, as in `save ~/pages/{title}`, a value cannot lead to another directory, and existing files
  are only replaced after a question.
- Errors in certificates are explained. Going on is possible until the browser ends, never for good, and
  not at all where the site demands encryption.
- No visited pages are recorded, unless `history.days` is set. The cache is in memory only. The browser's own
  files are only readable by the user, and downloads and saved pages are like files of other programs (see `umask`).
  What the engine writes down by itself (visited links, names of servers, remains
  in its databases) is deleted when the browser starts and ends. If some sites may keep their storage, its databases
  stay, and names of other sites can remain in them for some time. This includes the sites that have demanded
  encryption for the future (HSTS), which would be a list of visited ones. Instead, encryption is tried first everywhere.
- Not sent: the name of this program, pings of links, DNS lookups for links not followed. WebRTC does not
  reveal local addresses.
- Downloads are never opened by themselves. Links to other programs (`mailto:`) do nothing unless
  `handler.mailto` names a command, which gets the address as one argument, and after a question.
- The pages of the browser (`browser:…`) contain no scripts, and web pages can neither open nor read them.
- Scripts of pages cannot reach any function of the browser. Questions of our own scripts go to an
  address whose random name changes with every start. What they say about the page is checked against what
  the engine reports.
- What runs among the scripts of a page contains no names or numbers of this browser or its user. Addresses that
  replace blocked requests are random and work once. A page that looks for it can find out that it is this browser, and like
  with every blocker, which filters and rules have an effect on it.

Known gaps: no containers yet (`container`), as a tab cannot change its profile; no lookup of CNAMEs;
no filters for the contents of answers; extensions of Chrome are not supported.

## 10. Password manager

The browser stores no passwords. It runs two commands:

```
set form.query passmenu --url {url}
set form.store passstore
```

### 10.1 `fill`

`form.query` gets the address of the page as `{url}` in its arguments, in the environment variable
`BROWSER_URL`, and as a line on its standard input, whichever suits it. The setting `form.query.url` is the
format of all three. Parts of the address are there as well (`{page}`, `{origin}`, `{scheme}`, `{host}`, `{path}`,
`{site}`, and `BROWSER_PAGE` and so on), but not as an argument that could be taken for an option. It may take its time, for example to show a menu. Then it prints **one JSON object** (UTF-8) and ends with status
0. No output means that nothing was chosen; any other status is shown as an error.

```json
{ "eid": "form.52077216350916480271", "type": "form", "url": "https://www.example.org",
  "info": "second account", "field.user:text": "name", "field.:password": "secret" }
```

| Key | Value |
|---|---|
| `eid` | Identifier of the entry: `form.` and a random decimal number (the browser uses 20 digits) |
| `type` | Always `form` |
| `url` | Origin of the page: scheme, host, and port unless it is the usual one |
| `info` | For humans; ignored |
| `field.<name>:<type>` | Content of the input element with this `name` and `type` |

- Names of fields, `url` and `eid` have this form with the usual settings. 10.4 is about others.
- Without the attribute `type`, `:<type>` is missing. Without `name`, or if it is empty, `#` and the attribute `id`
  take its place: `field.#<id>:<type>`. Without both, only `field.:<type>` remains; `:<type>` is accepted as well.
- Nothing is filled if the page was left in the meantime.
- If `url` is not for the origin of the form, the browser asks first. This is the protection against
  imitated sites, so it only makes an exception for `http:` that became `https:`. An address without a scheme
  counts as `https:`. With `set form.check host`, other ports are fine, too, and with `site` other hosts of the
  same site.
- Only keys that can be names of fields are given to the page. An entry may contain other secrets.
- Forms inside a frame of another site are found too. The command then gets the address of the frame.
- A name that no field has is looked for among their attributes `id`, also without `#`.
- Fields are filled as if the user had typed: the field gets a click, then each letter comes with the events of
  its key, and the engine itself inserts it, as it does for a real key. Setting the value is not enough for
  pages that keep the content somewhere else, for example to show stars of their own in place of a password.
  `set form.typing false` sets the value at once, and `form.delay` waits between letters. What was filled in
  is compared with what should be there, and a difference is reported.

### 10.2 `store`

`form.store` gets the same kind of object on standard input, never as an argument, where other programs
could see it. It contains the fields of the form with the cursor, or else of the form with a password, that
are not empty. If a page shows stars of its own in place of a password, the password is taken from the hidden
field where such pages keep it. If there is none, nothing is stored.

### 10.3 Suggestions for the format

The browser accepts the original format. These additions only matter in cases that it leaves open:

1. **Valid JSON**, so with `"` and not `'` around texts.
2. **A colon in a name** (`login:user`) needs no special treatment: the browser never takes names apart, but
   compares them with what the fields of the page would be called. Only to recognise a renamed password field (see
   below), it looks for the type after the last colon.
3. **Several fields with the same name and type**, like a password and its repetition without names:
   the second one becomes `field.:password#2`, and so on.
4. **Other elements**: `field.<name>:select` and `field.<name>:textarea`. Checkboxes and radio buttons are
   stored with their value if they are chosen.
5. **Not stored**: hidden fields, which often contain tokens for a single use, and buttons, files and searches.
6. **Changed passwords**: `store --update` keeps the `eid` of the entry that was filled before, so that the
   password manager can replace it. Without it, the entry is new.
7. **Renamed fields**: if no name matches, but entry and page both have exactly one password field, it is
   used nevertheless, and the same for the field before it.

### 10.4 Formats

What is fixed in the format above is a default of four settings. All are templates with values in braces, like those
of the bars.

- `form.query.url` (`{url}`) and `form.store.url` (`{origin}`) are the address that the first program gets, and the one in
  an entry. They are two settings, as a program that looks for entries on its own needs the whole address, while
  one that only compares needs the same format on both sides. They never decide what is filled in where: this is
  only up to `form.check`, and what the address in an entry does not say counts as a difference there.
- `form.eid` (`form.{random}`) only has values that a page cannot choose freely, as many password managers use it as
  the name of a file. So there is no `{path}`.
- `form.fields` is a list, and a field gets the first format whose values all exist. So there is no syntax for
  conditions or alternatives, and what is missing falls back to the next one. Values are `{type}` and the attributes of
  the element, all of them, so that `{placeholder}` or `{data-test}` need no support of their own. Only
  `{autocomplete}` has a rule: `on` and `off` count as missing.

When a form is filled, a key belongs to the field that would be called so now. If there is none, every format of
the setting is tried for every field, and then those of the default and of older versions. So changing the setting,
or a page that adds the attribute `name` to a field, does not make old entries worthless.

## 11. Distribution

`desktop/packaging/build.sh` builds the packages for Alpine: the browser, and its manpages and licences. The workflow `desktop.yml` does the same in a
container with Alpine edge, installs the result, and tests it with Alpine's QtWebEngine and its sandbox: when
`desktop/` or `core/` have changed, and every week, as Alpine changes as well. Versions are tags of the form
`desktop-v0.1.0`, independent of those of the Android app. See [RELEASING.md](../docs/RELEASING.md).

The pages in `desktop/manual` are the only explanation of settings, commands and so on: the program
`browser-manual` makes manpages of them when the package is built, and the browser shows the same text on its own pages
and in the completion. Tests compare them with the code, so that nothing is missing or outdated.

The mouse pointer is a special case. Under X11, Qt ignores `XCURSOR_THEME`, and without a theme it uses the small
pointers of the X server. So the browser collects the files of the theme in a directory of its own, and tells only Qt
about it, before it starts (`desktop/src/pointer.rs`).

A change of QtWebEngine needs no new version of the browser, as Qt 6 keeps its binary interface.
