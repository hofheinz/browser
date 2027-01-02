# browser-settings(5): every setting of the browser

Settings are changed with `set`, in the file `~/.config/browser/config` or in the browser after `:`.

```conf
set scroll.step 80
set font Iosevka 11
set search.w https://en.wikipedia.org/w/index.php?search={}
```

What is typed after `:` lasts until the browser ends or reads its configuration again. With `set --save`, it
is also written into the file. `set` without a value shows the current one, `toggle` and `cycle` go from one
value to another, and `reset` returns to the default. The page `browser:settings` shows all current values,
and `:help` with the name of a setting explains it.

The value is the rest of the line, or what is in front of ` ;; `. It can contain spaces. Quotes are only
needed around a value that is empty or begins or ends with a space: `set tab.text ' {title} '`. Each setting
accepts one of these:

- *true or false*: also `on`, `yes`, `1`, and `off`, `no`, `0`.
- *a number*: with a dot for fractions.
- *one of several words*.
- *a colour*: `#rrggbb`, or `#rgb` for short.
- *a text*.
- *a regular expression*, as for `grep -E`, where `\w` is also a letter or digit, `\d` a digit, `\s` a space
  and `\S` anything else. It has to fit the whole text, and capital letters make no difference.
- *a program*: its name and arguments, separated by spaces, with quotes around those that contain some. It
  is started directly and not by a shell; `sh -c '…'` gets one. Names in braces such as `{file}` are
  replaced when it is started. See *Programs* in [browser(5)](browser.5.md).

A value that is not accepted is reported with its line, and the setting keeps the value it had.

## Start

### `start-page`

A text. Default: `browser:start`.

What a new tab shows, the first one and that of the command `home`: anything that can be typed after `open`.
`browser:start` has the bookmarks and the most important keys, `about:blank` is empty.

### `session.restore`

`true` or `false`. Default: `false`.

Whether the browser opens the tabs of the last time again when it starts. For this, it writes their
addresses and titles to the disk when it ends, except for those of private windows. So they are lost after a
crash. Each page is only loaded when its tab is shown. To do this only once, end the browser with
`quit --save`.

### `search.default`

A text. Default: `duckduckgo`.

The search engine for everything that is typed after `open` and is no address. It is the name of one, so that
`w` stands for the address in `search.w`, or an address with `{}` in the place of the words:

```conf
set search.default https://en.wikipedia.org/w/index.php?search={}
```

To search with another one, begin with its name, as in `open w two words`. If this is empty, nothing is ever
searched for by itself, and single words are opened as names of servers.

### `open.address`

A regular expression. Default: `(([\w-]+\.)+([^\W\d_]{2,}|xn--[\w-]+)\.?|localhost|(\d{1,3}\.){3}\d{1,3}|\[[\da-f:.]+\]|[\w.-]+:\d+)([/?#]\S*)?|\[[\da-f:.]+\]:\d+([/?#]\S*)?|[\w-]+/`.

What is an address, if it does not say so itself. Something like `https://…`, `browser:help` or the path of
a file that exists always is one. Of everything else, `open` loads what fits with `https:`, and searches for
the rest with `search.default`. By default, these fit, also with a path after them:

- names with a dot, if the last part has at least two letters and nothing else: `example.org`, but not
  `3.14` or `notes.v2`,
- `localhost`, and numbers of servers such as `192.168.1.1` or `[::1]`,
- any name with a port, such as `nas:5000`,
- any name with a slash at its end, such as `nas/`.

With the first of these, every single word is an address; with the second, only what ends with one of these:

```conf
set open.address \S+
set open.address \S+\.(com|org|net|ch|de)(/\S*)?
```

### `languages`

A text. Default: `en-US,en;q=0.9`. Takes effect at the next start.

Languages that pages are offered, the best one first, as in the header `Accept-Language`. The fewer others
have the same, the easier you are to recognise. Filter lists that are made for these languages are on by
default.

### `user-agent`

A text. Default: empty. Takes effect at the next start.

What pages are told about the browser. Empty: what the engine says, but without the name of QtWebEngine and
its version, which few others have. Some sites only work with a browser that they know. A rare text makes
you easier to recognise.

## Bars, tabs and windows

How bars are made is explained in [browser(5)](browser.5.md).

### `font`

A text. Default: `monospace 10`.

Font of all bars: one or more names, separated by commas, and then the size in points (from 1 to 200) or
pixels. If the first font does not exist or lacks a character, the next one is used.

```conf
set font DejaVu Sans Mono, monospace 10.5
set font Inter Medium 15px
```

Names are those of fontconfig, including aliases in `fonts.conf`; `fc-list : family` shows them. How letters
are smoothed is taken from there as well, if it is set for the font itself and not for an alias. Size and
weight are not.

### `bar.padding`

A number from 0 to 40. Default: `3`.

Pixels above and below the text of each bar, and of each line above them.

### `bar.side-padding`

A number from 0 to 100. Default: `0.5`.

Space to the left and right of the text, in characters: of each element of a bar, such as the address, of each
tab, and of the prompt, messages and questions. `padding=` changes it for a single element, as explained in
[browser(5)](browser.5.md). Without any, `bar.side-padding 0`, the texts of neighbouring elements touch each
other.

### `pointer.theme`

A text. Default: empty. Takes effect at the next start.

Theme of the mouse pointer. Themes are directories that contain a directory `cursors`, in `/usr/share/icons`,
`~/.local/share/icons` or `~/.icons`, or what the environment variable `XCURSOR_PATH` says instead. This shows
which ones there are:

```sh
ls -d /usr/share/icons/*/cursors
ls -d ~/.local/share/icons/*/cursors ~/.icons/*/cursors
```

If the setting is empty, the theme is that of `XCURSOR_THEME`, or else what the X resource `Xcursor.theme`
says, or else the theme `default`. Without any theme, the X server only has small pointers in black and
white. Under Wayland, some compositors choose the pointer themselves.

### `pointer.size`

A number from 0 to 512. Default: `0`. Takes effect at the next start.

Size of the mouse pointer in pixels of the screen, for example 48 on a screen with a high resolution. Themes
only have certain sizes, and the nearest one is used. `0`: what `XCURSOR_SIZE` or the X resource
`Xcursor.size` says, or else a size that depends on the resolution.

```conf
set pointer.theme Adwaita
set pointer.size 48
```

Pointers that a page brings along and a few rare ones, such as those for zooming, do not belong to the theme
and keep their own size.

### `window.title`

A text. Default: `{title}`.

Title of the window, for the window manager. All values in [browser(5)](browser.5.md) can be in it, for
example `{title} - {host}`, or `{title:.60}` for at most 60 characters.

### `tab.text`

A text. Default: `{index}: {audio} {title}`.

Text of each tab in the tab bar. Besides `{index}`, it can contain the values that belong to a page:
`{title}`, `{url}`, `{host}`, `{audio}`, `{progress}`, `{blocked}` and so on. Those without a value leave no
gap.

If a tab is too narrow, only the values get shorter, the longest one first. Everything else stays. So there
are always two spaces on both sides of the title with this, and a bracket after it with the second line:

```conf
set tab.text '  {title}  '
set tab.text [{index}: {title}]
```

To change only the space, without writing it into the text, set `padding` for the tabs in a bar:
`bar top tabs*(padding=2)`.

### `tab.min`

A number from 1 to 200. Default: `8`.

Smallest width of a tab, in characters. If there is not enough space for all of them, only the tabs around
the current one are shown.

### `tab.max`

A number from 1 to 1000. Default: `1000`.

Largest width of a tab, in characters. By default, the tabs fill the whole bar.

### `tab.align`

`left` or `centre`. Default: `left`.

Where the text is in a tab.

### `tab.gap`

A number from 0 to 40. Default: `1`.

Pixels between two tabs, where the background of the bar is seen.

### `tab.position`

`next` or `last`. Default: `next`.

Where new tabs appear: to the right of the one they were opened from, behind others that were opened from
there, or at the end.

### `tab.after-close`

`last-used`, `left` or `right`. Default: `last-used`.

Which tab is shown after the current one was closed: the one used before, or a neighbour.

### `tab.close-last`

`window` or `start-page`. Default: `window`.

What happens if the only tab of a window is closed: the window is closed, which ends the browser if it is
the last one; or the tab shows the start page.

### `completion.lines`

A number from 0 to 50. Default: `10`.

How many proposals are shown next to the prompt. With `0`, the key Tab still goes through them.

### `message.seconds`

A number from 1 to 3600. Default: `5`.

How long messages are shown. Errors stay twice as long. `browser:messages` lists the last ones.

## Keys

What keys do is set with `bind`, which is explained in [browser(5)](browser.5.md).

### `key.timeout`

A number from 0 to 60000. Default: `700`.

Milliseconds to wait for another key, if what was typed is bound but also the beginning of something longer,
such as `g` if both `g` and `gg` are bound. If it is not bound itself, the browser waits without a limit.
Escape ends this. A key that does not fit ends it, too, and then does what it does on its own.

### `scroll.step`

A number from 1 to 10000. Default: `60`.

Pixels for each `scroll up`, `down`, `left` and `right`.

### `scroll.duration`

A number from 0 to 5000. Default: `150`.

Milliseconds in which a page moves to another place after `scroll`. While a key is held, or pressed again
before the page is there, it moves on evenly. With `0`, it jumps. This is only for keys and other commands;
for the wheel, there is `web.smooth-scrolling`.

### `insert.on-click`

`true` or `false`. Default: `true`.

Whether a click into a text field changes to the mode `insert`, in which all keys go to the page. A click
elsewhere then ends it.

### `insert.on-focus`

`true` or `false`. Default: `false`.

Whether this mode also begins if the page itself puts the cursor into a text field. Pages can then take the
keyboard whenever they want.

### `insert.leave-on-load`

`true` or `false`. Default: `true`.

Whether the mode `insert` ends when another page is loaded in the tab.

### `prompt.position`

`bottom` or `top`. Default: `bottom`.

Where the prompt appears, and also questions, messages and proposals: above the bars at the bottom, or below
those at the top. At the top, the proposals are below the line in which you type.

### `prompt.cursor`

`line`, `block` or `underline`. Default: `line`.

Shape of the cursor in the prompt: a thin line between characters, or a block or a line below the character
that follows.

### `prompt.cursor-width`

A number from 1 to 20. Default: `1`.

How thick the line is, in pixels. Without effect for `block`.

### `prompt.cursor-blink`

A number from 0 to 10000. Default: `500`.

For how many milliseconds the cursor is visible, and then invisible. With 0, it does not blink. It is always
visible right after something was typed.

### `prompt.paste-commands`

`true` or `false`. Default: `false`.

Whether everything can be pasted into the prompt. By default, only values can, such as the address after
`open`, but no commands, options and scripts: pages can change what is copied, and a command that was pasted
could start programs.

## Hints

Labels to choose something on the page without a mouse. The command is `hint`.

### `hint.letters`

A text. Default: `asdfghjkl`.

Letters for the labels, at least two, and each only once. The more there are, the shorter the labels. It
does not matter whether they are typed as small letters or capitals.

### `hint.capitals`

`true` or `false`. Default: `false`.

Whether labels are shown in capitals.

### `hint.style`

A text. Default:
`background:#fabd2f;color:#1d2021;font:bold 12px monospace;padding:0 2px;border:1px solid #1d2021;border-radius:2px`.

Look of the labels, as declarations of CSS.

### `hint.typed-style`

A text. Default: `color:#9d6b00`.

Look of the letters of a label that were typed already, as declarations of CSS.

### `hint.<group>`

A text. Default: empty.

What gets a label with `hint <group>`, as a CSS selector. Any name can be used for a new group. For example,
this marks the results of a page that has each of them in an element `article`:

```conf
set hint.results article a[href]
bind ;e hint results
```

These groups exist from the beginning, and can be changed:

- `hint.all`, for `hint` without a group: everything that can be clicked or typed into. Its value is
  `a[href], area[href], button, select, summary, textarea, input:not([type=hidden]), iframe, label[for], [onclick], [contenteditable]:not([contenteditable=false]), [role=button], [role=link], [role=checkbox], [role=menuitem], [role=option], [role=radio], [role=switch], [role=tab], [tabindex]:not([tabindex^='-'])`.
- `hint.links`: `a[href], area[href]`.
- `hint.inputs`, text fields:
  `textarea, select, [contenteditable]:not([contenteditable=false]), input:not([type=hidden], [type=button], [type=submit], [type=reset], [type=image], [type=checkbox], [type=radio], [type=file])`.
- `hint.images`: `img, svg, canvas, video`.

## Search engines

### `search.<name>`

A text. Default: empty.

A search engine: an address with `{}` in the place of the words. After this, `open` with the name in front
searches there:

```conf
set search.w https://en.wikipedia.org/w/index.php?search={}
set search.a https://pkgs.alpinelinux.org/packages?name={}
set search.default w
```

With these, `open a mandoc` searches for a package, and `open two words` in Wikipedia. There is one from the
beginning, `search.duckduckgo`, with `https://duckduckgo.com/?q={}`. An empty value removes an engine. The
name `default` is taken by the setting above.

## Pages

What can differ from site to site is not set here, but with the command `site`, also if it is meant for all
sites: JavaScript, cookies, or the size of pages. [browser-sites(5)](browser-sites.5.md) lists all of this.

```
site --keep --everywhere zoom 120
site --keep --everywhere javascript first-party
```

### `images`

`true` or `false`. Default: `true`.

Whether images are loaded. Takes effect when a page is loaded the next time.

### `encrypted-first`

`true` or `false`. Default: `true`.

Whether addresses with `http:` are tried with `https:` first. If that fails, a question offers to go on
without encryption: *yes* is for this host until the browser ends, and *always* sets the switch `allow-http`
for it. Before a form is sent without encryption, there is also a question. After *yes*, the form has to be
sent again.

All this does not apply to this computer itself (`localhost`), and to sites with the switch `allow-http`. With
`false`, pages and forms are sent without encryption and without a question, if the address says so.
Addresses that are typed without `http:` or `https:` are opened with `https:` in any case, except for
`localhost`.

### `history.days`

A number from 0 to 10000. Default: `0`.

How many days visited pages are remembered, at most 5000 of them. They are only used for proposals when an
address is typed. `0`: until the browser ends, and never written to the disk. `clear-data history` deletes
them. Those in private windows are never remembered.

The names of sites are also on the disk as long as data of them have to be deleted or may stay, as the
browser has to know where to look after a crash.

## Dark pages

Many pages have dark colours of their own, and use them if they are told that you like them. That is the
setting `color-scheme`. For all others, there is the switch `dark`, with a value for each site. With `css`,
the browser adds a small style sheet of its own. This is good for dark pages everywhere:

```
set --save color-scheme dark
site --keep --everywhere dark css
```

The key `sd` switches the dark style sheet on and off for the current site, `sD` does it for good. All
settings below take effect in open pages at once, except for the first one.

### Rules for one site

The style sheet only consists of a few general rules, so some pages look odd. To correct this, use
`edit dark`. It opens the file `dark.css` next to the configuration, for your own rules. They apply as soon as
the file is saved:

```css
/* The top is still bright, as it is a picture. */
@site 192.168.1.1 {
  .header { background: var(--dark-raised) !important; }
}
/* The logo is black. */
@site example.org, example.net {
  #logo { filter: invert(1) !important; }
}
/* Headings have a colour everywhere. */
h1, h2, h3 { color: var(--dark-link) !important; }
```

- With `!important`, a rule is stronger than all of the page and of `dark.style`. Without it, it is weaker.
- `var(--dark-background)` and so on stand for the settings with these names.
- `@site` is for the named hosts and everything below them. Addresses made of numbers are possible, and ports
  are not written.

To find out what to write in front of the braces, type `:inspect`. Click on the arrow in the corner of the
tools, and then on the part of the page that is too bright. Its name is marked then: for
`<div class="header row" id="top">`, write `.header` or `#top`. Look at `background` in the list beside it. If
there is nothing, the colour belongs to one of the elements around it.

To write everything yourself, use `dark.style none`. If there is no file yet, `edit dark` begins with the
rules of `flat` then.

A page can find out that it is shown in other colours, and read the rules that count for it. If that
matters, only use the style for some sites.

### `color-scheme`

`system`, `light` or `dark`. Default: `system`. Takes effect at the next start.

Which colours pages are told that you like. It is also for the pages of the browser itself, and for new tabs
until there is something to be seen. `system` asks the desktop environment, and means `light` if there is
none.

### `dark.style`

`flat`, `invert` or `none`. Default: `flat`.

The style sheet for sites with `dark css`. `flat` gives everything the same few colours, which are set below,
and only images stay as they are, except for those behind something else, see `dark.backgrounds`. `invert`
turns light into dark and keeps the colours, so a page that is partly dark becomes partly light. With `none`,
there is only your own file.

### `dark.only-bright`

`true` or `false`. Default: `true`.

Whether pages that are dark already are left alone. This is found out by the colour of the background in five
places.

### `dark.keep`

A text. Default: empty.

Parts of pages that keep their colours, as selectors of CSS with commas between them, for example
`pre, .chart` for programs and diagrams. This is best for parts that have a background of their own.

### `dark.background`

A colour. Default: `#1d2021`.

Background of pages with `dark.style flat`, as all colours below.

### `dark.raised`

A colour. Default: `#32302f`.

Background of fields, buttons and programs in pages.

### `dark.foreground`

A colour. Default: `#d5c4a1`.

Text of pages.

### `dark.border`

A colour. Default: `#504945`.

Lines and frames in pages.

### `dark.link`

A colour. Default: `#83a598`.

Links that were not visited yet.

### `dark.visited`

A colour. Default: `#d3869b`.

Links that were visited.

### `dark.images`

A number from 10 to 100. Default: `85`.

Brightness of images and videos in percent.

### `dark.backgrounds`

A number from 0 to 100. Default: `10`.

How much is still visible, in percent, of pictures behind a text or behind other parts of the page, with
`dark.style flat`. So they cannot make a page bright. With `0`, they are gone, and with `100`, they stay as they
are. Small icons and pictures with nothing in front of them always stay. Light gradients behind something are
always removed.

## Abilities of pages

### `web.webgl`

`true` or `false`. Default: `true`.

3D graphics. Without them, maps and games do not work, but there is less to attack, and less by which a
device can be recognised.

### `web.canvas-reading`

`true` or `false`. Default: `true`.

Whether pages can read what they have drawn. This is used to recognise devices, as each draws a bit
differently, but also by image editors.

### `web.canvas-acceleration`

`true` or `false`. Default: `true`.

Whether the graphics processor is used for drawing.

### `web.webrtc-public-only`

`true` or `false`. Default: `true`.

Whether video calls hide addresses of the local network from pages. Calls between two computers in the same
network can need them.

### `web.dns-prefetch`

`true` or `false`. Default: `false`.

Whether the names of servers in links are looked up before a link is followed. This is a bit faster, and
tells the DNS server which links you see.

### `web.clipboard-write`

`true` or `false`. Default: `false`.

Whether a click is enough for a page to change the clipboard, as with buttons for copying. Otherwise, there
is a question each time. Pages that use the older function `execCommand` do not need it.

### `web.clipboard-read`

`true` or `false`. Default: `false`.

Whether scripts can paste into a page by themselves. Ctrl-v in the mode `insert` always works.

### `web.screen-capture`

`true` or `false`. Default: `false`.

Whether pages can ask for pictures of the screen, as for video calls. There is still a question each time.

### `web.javascript-windows`

`true` or `false`. Default: `false`.

Whether pages can open windows or tabs without a click. What they open is still checked by the filters, and
by the switch `no-popups`.

### `web.pdf-viewer`

`true` or `false`. Default: `true`.

Whether PDF files are shown in the browser. Otherwise, they are downloaded.

### `web.smooth-scrolling`

`true` or `false`. Default: `false`.

Whether the engine animates scrolling with the wheel, and with keys that a page gets itself. For the command
`scroll`, and so for all keys of the browser, there is `scroll.duration`.

### `web.scrollbars`

`true` or `false`. Default: `true`.

Whether pages have scroll bars.

### `web.back-forward-cache`

`true` or `false`. Default: `false`.

Whether pages stay in memory after they were left, so that it is faster to go back to them.

### `web.print-background`

`true` or `false`. Default: `true`.

Whether colours and images behind the text are printed.

### `web.font.standard`

A text. Default: empty.

Font for pages that do not choose one. As for the following ones, empty means that of the engine, and pages
can still choose others.

### `web.font.serif`

A text. Default: empty.

Font for pages that ask for one with serifs.

### `web.font.sans-serif`

A text. Default: empty.

Font for pages that ask for one without serifs.

### `web.font.fixed`

A text. Default: empty.

Font for pages that ask for letters of the same width.

### `web.font-size.default`

A number from 0 to 200. Default: `0`.

Size of text in pixels, for pages that do not choose one. `0`: that of the engine, which is 16. To make
everything larger on all pages, use `zoom` instead, as shown above.

### `web.font-size.fixed`

A number from 0 to 200. Default: `0`.

The same for letters of the same width. That of the engine is 13.

### `web.font-size.minimum`

A number from 0 to 200. Default: `0`.

Smallest size of text in pixels, whatever pages choose.

### `web.spelling`

A text. Default: empty.

Languages in which the spelling in text fields is checked, separated by spaces, such as `en-US de-DE`. Each
needs a dictionary with this name and the ending `.bdic`. The program `qwebengine_convert_dict` of
QtWebEngine makes them from those of Hunspell, and the environment variable `QTWEBENGINE_DICTIONARIES_PATH`
says in which directory they are.

## Engine

### `engine.flags`

Words. Default: empty. Takes effect at the next start.

Further options for Chromium, separated by spaces, for example `--disable-gpu` if the graphics driver makes
trouble. Some of them switch off what protects you. `--site-per-process` is always set, so that sites do not
share processes.

The dark colours of the switch `dark force` can be changed here, too:

```conf
set engine.flags --dark-mode-settings=ImagePolicy=1
```

`ImagePolicy=1` leaves all images as they are, and `2` decides for each. `InversionAlgorithm` from 1 to 4 and
`BackgroundBrightnessThreshold` from 0 to 255 say how colours are changed, and how dark a background has to be
to stay. Several of them are separated by commas.

### `engine.max-age`

A number from 0 to 10000. Default: `45`.

After how many days without a new version of QtWebEngine to warn at each start. They are counted from the
first start with the present version, as the browser does not know when it was released. Every month, security
holes become known that an old one still has. `0`: never.

## Programs and files

### `editor`

A program. Default: `xterm -e vi {file}`.

Editor for `edit` and `edit-text`. `{file}` is the file. The program must not end before the file is closed,
so some need an option for this:

```conf
set editor foot vi {file}
set editor gvim --nofork {file}
set editor emacsclient --create-frame {file}
```

### `file-picker`

A program. Default: empty.

Program to choose files that a page wants to have. It writes their paths to its standard output, one per
line; nothing means that none was chosen. The environment variable `BROWSER_FILES` says what is wanted
(`one`, `several` or `directory`), and `BROWSER_FILE_TYPES` which types the page accepts, such as `image/*`
or `.pdf`, separated by spaces. Empty: the browser asks for the path itself, where Tab completes it.

```conf
set file-picker zenity --file-selection
```

### `print.command`

A program. Default: empty.

Program that prints the PDF file `{file}`, for the command `print` without a name. The file is deleted when
the program ends. Empty: `print` asks where to write a file. An example is `lp {file}`.

### `download.directory`

A text. Default: `~/Downloads`.

Directory for downloads and saved pages. The first download makes it if it does not exist.

### `download.ask`

`true` or `false`. Default: `true`.

Whether to ask for the name of each download. Otherwise, downloads start by themselves, and get a number if
there is such a file already. A page can then write as many files into the directory as it wants. Nothing is
ever opened by itself.

### `handler.<scheme>`

A program. Default: empty.

Program for links with this scheme, which the browser cannot open itself, such as `mailto:`, `tel:` or
`magnet:`. Gets the link as `{url}`. There is a question each time. Pages can only open such a link after a
click on it, and not in frames. Without a program, there is only a message.

```conf
set handler.mailto foot aerc {url}
set handler.magnet transmission-remote --add {url}
```

## Password manager

The commands `fill` and `store` use these programs. What they get and have to write is explained in
[browser-forms(5)](browser-forms.5.md).

### `form.query`

A program. Default: empty.

Program that finds the entry for a page and writes it as JSON. Gets the address as `{url}`, in
`$BROWSER_URL`, and on its standard input, in the format of `form.query.url`. What else there is for
it, and what an entry looks like, is explained in [browser-forms(5)](browser-forms.5.md).

### `form.store`

A program. Default: empty.

Program that stores an entry. Gets it as JSON on its standard input.

### `form.query.url`

A text. Default: `{url}`.

Format of the address that `form.query` gets. It can contain `{url}`, `{origin}`, `{scheme}`, `{host}`,
`{path}` and `{site}`. With the following, it has neither a port nor a path:

```conf
set form.query.url {scheme}://{host}
```

### `form.store.url`

A text. Default: `{origin}`.

Format of the address in a new entry, its `url`, with the same values. `form.store` gets it as `{url}` and
in `$BROWSER_URL` as well. If it does not contain the port, think of `form.check`, too.

### `form.eid`

A text. Default: `form.{random}`.

Format of the name of a new entry, its `eid`. It can contain `{random}`, which are 20 digits, `{time}`, the
seconds since 1970, and `{scheme}`, `{host}` and `{site}`. `{random:.8}` are only 8 digits. With very few, a
new entry could get the name of one that exists, and then depends on what your program does.

### `form.fields`

Words. Default: `field.{name}:{type} field.{name} field.#{id}:{type} field.#{id} field.:{type}`.

Formats for the names of fields in an entry. Each field gets the first one whose values all exist. Values
are attributes of the field in the page, whichever you like, and `{type}`. Examples are in
[browser-forms(5)](browser-forms.5.md).

### `form.check`

`origin`, `host` or `site`. Default: `origin`.

When a form is filled without a question. Everything else is only filled after one, as this is how imitated
sites are noticed.

- `origin`: if the entry was made for the same scheme, host and port
- `host`: also if the port is another one, or the entry does not contain it
- `site`: also if the entry is from another host of the same site, such as `login.example.org` and
  `www.example.org`, but not on pages without encryption

An entry for `http:` is always fine on the same page with `https:`, and never the other way round. An entry
without a scheme counts as one for `https:`.

### `form.typing`

`true` or `false`. Default: `true`.

Whether `fill` types letter by letter, like a person, instead of replacing the content of a field at once.
Many pages need this, for example those with password fields of their own.

### `form.delay`

A number from 0 to 1000. Default: `0`.

Pause after each letter that `fill` types, in milliseconds, for pages that cannot keep up. Even with 0, the
page gets the time to react to the letter.

## Filter lists

### `lists.update`

`true` or `false`. Default: `true`.

Whether filter lists are updated by themselves. Every hour, the browser looks whether one of them is older
than it says itself, which is mostly some days. Otherwise, lists are only loaded with `lists-update`, and if one
is missing that was switched on by `list`, `import` or another device. The browser comes without any lists, so
with `false`, type `lists-update` once to have some.

## Synchronisation

How it works, and how to begin, is explained in [browser-sync(7)](browser-sync.7.md).

### `sync.kind`

`webdav`, `caldav`, `carddav` or `folder`. Default: `webdav`.

Where the synchronised data are: in a directory on a WebDAV server, in a calendar, in an address book, or in
a folder of this computer that another program copies.

### `sync.url`

A text. Default: empty.

Address of the directory, calendar or address book, or the path of the folder. Empty: nothing is
synchronised.

### `sync.user`

A text. Default: empty.

Name of the user on the server.

### `sync.password`

A text. Default: empty.

Password for the server. It is never shown, but it is better not to write it into the file. Let a program
say it instead, as any other setting:

```conf
set --output sync.user pass show dav.example.org/name
set --output sync.password pass show dav.example.org/password
```

The programs for `sync.url`, `sync.user` and `sync.password` are only run when the browser synchronises, each
time again, and may ask you something. Empty: the browser asks when it needs the password, and remembers it until
it ends or there is an error. This is not the password that encrypts the data.

### `sync.on-change`

`true` or `false`. Default: `true`.

Whether to synchronise a minute after something was changed here.

### `sync.hours`

A number from 0 to 10000. Default: `24`.

After how many hours to synchronise by itself, to get what others have changed. `0`: never.

## Colours

### `color.page.background`

A text. Default: empty.

Colour of a new tab until there is something to be seen of its page, as `#rrggbb`. If this is empty, it is the
one that fits: `dark.background` if the switch `dark` is on for the page, otherwise a dark grey if pages are
told that you like dark colours, and white if not. When another page is loaded in the same tab, the
colour of the one before stays so long.

### `color.bar.foreground`

A colour. Default: `#d5c4a1`.

Text of bars.

### `color.bar.background`

A colour. Default: `#1d2021`.

Background of bars.

### `color.url.secure`

A colour. Default: `#b8bb26`.

Host in the address of a page that was loaded with encryption, and of pages of the browser and files. Also if
the certificate of the server was wrong, and you have gone on nevertheless.

### `color.url.insecure`

A colour. Default: `#fb4934`.

Host in the address of a page that was loaded without encryption, also from `localhost`.

### `color.url.rest`

A colour. Default: `#928374`.

Everything else in an address.

### `color.tab.foreground`

A colour. Default: `#a89984`.

Text of tabs.

### `color.tab.background`

A colour. Default: `#32302f`.

Background of tabs.

### `color.tab.current.foreground`

A colour. Default: `#1d2021`.

Text of the current tab.

### `color.tab.current.background`

A colour. Default: `#d5c4a1`.

Background of the current tab.

### `color.private.background`

A colour. Default: `#4c2a5a`.

Background of bars in private windows, instead of `color.bar.background`.

### `color.mode.foreground`

A colour. Default: `#1d2021`.

Text of the element `mode`.

### `color.mode.insert`

A colour. Default: `#b8bb26`.

Background of the element `mode` while keys go to the page, in the modes `insert` and `pass`.

### `color.mode.other`

A colour. Default: `#83a598`.

Background of the element `mode` in other modes.

### `color.prompt.foreground`

A colour. Default: `#fbf1c7`.

Text of the line for typing.

### `color.prompt.cursor`

A colour. Default: `#fbf1c7`.

The cursor there. A character inside a block has the colour of the background.

### `color.prompt.background`

A colour. Default: `#282828`.

Background of the line for typing.

### `color.completion.foreground`

A colour. Default: `#d5c4a1`.

Text of proposals.

### `color.completion.background`

A colour. Default: `#282828`.

Background of proposals.

### `color.completion.more`

A colour. Default: `#928374`.

Explanations next to proposals.

### `color.completion.current.foreground`

A colour. Default: `#1d2021`.

Text of the chosen proposal.

### `color.completion.current.background`

A colour. Default: `#83a598`.

Background of the chosen proposal.

### `color.question.foreground`

A colour. Default: `#1d2021`.

Text of questions.

### `color.question.background`

A colour. Default: `#fabd2f`.

Background of questions.

### `color.message.foreground`

A colour. Default: `#fbf1c7`.

Text of messages, also of errors.

### `color.message.background`

A colour. Default: `#3c5a6b`.

Background of messages.

### `color.error.background`

A colour. Default: `#9d0006`.

Background of error messages.

## See also

[browser(1)](browser.1.md), [browser(5)](browser.5.md), [browser-commands(5)](browser-commands.5.md)
