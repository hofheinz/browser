# browser-sites(5): what sites may do, and how the browser filters

Three things decide what a page may do: *switches* such as `cookies`, *rules* that allow or block parts of
pages, and *filter lists*. All three work as in uBlock Origin, and its saved settings can be imported.
`browser:site` shows what applies to the current page, what it has loaded, and what was blocked and why.

The quickest way to change something are keys. `sj` switches JavaScript of the current site off, then on for
its own scripts, and then on for all. `sc` lets it keep its cookies, `sd` makes it dark, and `st` switches all
filtering off, and each of them takes it back the second time. All of this lasts until the browser ends. The
same with a capital letter (`sJ`, `sC`, `sD`, `sT`) is for good. It goes on from the current value, so `sC`
after `sc` takes back what `sc` did. To try something first and then keep it, use the command `keep-changes`.

## Switches

A switch has a value for each site. It is changed by a command, or in the file `~/.config/browser/rules`:

```
site --keep cookies allow
site --keep --everywhere zoom 120
```

```rules
cookies: example.org allow
zoom: * 120
```

`*` stands for all sites. A host includes everything below it: `example.org` is also for `www.example.org`.
If there are several lines for a page, that with the most specific host counts. So what is set for a site is
always stronger than what is set for all, whichever came first.

### `javascript`

`off`, `first-party` or `on`. Default: `on`.

Whether scripts run: none, only those of the site itself, or all. Many sites need some, but they are also what
most tracking and most attacks rely on. With `first-party`, scripts of other sites are not loaded, and their
frames have none, so that videos or maps inside of a page often stay empty. In bars, `javascript` shows
`-3p-js` then, and `-js` with `off`.

This forbids the scripts of other sites everywhere, then allows them on the site of the current page, and
those of a single host on another site:

```
site --keep --everywhere javascript first-party
site --keep javascript on
rule --keep news.example cdn.example * noop
```

uBlock Origin has no such switch, but one for all scripts and a rule for those of other sites. This is how the
file has it, and `site` always changes both together:

| Value | In the file |
|---|---|
| `off` | `no-scripting: example.org true` |
| `first-party` | `no-scripting: example.org false` and `example.org * 3p-script block` |
| `on` | `no-scripting: example.org false` and `example.org * 3p-script noop` |

### `no-scripting`

`true` or `false`. Default: `false`.

Whether all scripts are off. Without a reason to change only this half of it, use `javascript`.

### `no-popups`

`true` or `false`. Default: `false`.

Whether the site cannot open new windows and tabs, not even after a click. Without a click, it never can,
see `web.javascript-windows` in [browser-settings(5)](browser-settings.5.md).

### `no-cosmetic-filtering`

`true` or `false`. Default: `false`.

Whether nothing is hidden on pages, such as the empty places of advertisements. Requests are still blocked.

### `no-remote-fonts`

`true` or `false`. Default: `false`.

Whether pages cannot load fonts. Some use them for symbols.

### `no-strict-blocking`

`true` or `false`. Default: `false`.

Whether a page can be opened although a filter blocks its whole host. Otherwise, an explanation appears
instead of it. Rules never block whole pages.

### `cookies`

`session`, `allow` or `block`. Default: `session`.

How long cookies of the site stay: until the last tab is closed in which it was open, until they expire, or
not at all. To stay logged in on a site, it needs `allow`. With `block`, the site cannot store anything else
either.

### `3p-cookies`

`block` or `allow`. Default: `block`.

Whether other sites inside of a page can use cookies and storage. They are what follows people from site to
site. Some logins through another site need them. The switch is that of the site in the address, and not
that of the other one.

### `storage`

`session`, `allow` or `block`. Default: `session`.

The same as `cookies` for everything else that sites can store. Some keep logins there, and then need
`allow` for both.

### `allow-http`

`true` or `false`. Default: `false`.

Whether the site is opened without encryption, and without a question, if its address says so. See
`encrypted-first` in [browser-settings(5)](browser-settings.5.md).

### `no-autoplay`

`true` or `false`. Default: `true`.

Whether videos and sound wait for a click or key.

### `dark`

`auto`, `off`, `force` or `css`. Default: `auto`.

With `css`, pages get a dark style sheet, see [browser-settings(5)](browser-settings.5.md) for its settings.
With `force`, the engine changes the colours by itself. This keeps more of the look of a page, but there is
less to set up. `auto` and `off` leave pages as they are. If the whole system is dark, or `color-scheme` says
so, many pages are dark by themselves. On a phone, `css` inverts all colours except for those of images.

### `zoom`

A number from 30 to 300. Default: `100`.

Size of pages in percent. The pages of the browser itself, such as `browser:help`, have the host
`browser-scheme` here, so that they can have a size of their own:

```rules
zoom: * 120
zoom: browser-scheme 100
```

### `camera`

`ask`, `allow` or `block`. Default: `ask`.

Whether the site can use the camera. With `ask`, there is a question, and its answers *always* and *never*
set this switch.

### `microphone`

`ask`, `allow` or `block`. Default: `ask`.

The same for the microphone.

### `location`

`ask`, `allow` or `block`. Default: `ask`.

The same for the place where the computer is.

There is a question each time for notifications, for pictures of the screen, for the names of fonts, for
changing files, for reading the clipboard, and for hiding the mouse pointer to follow its movement.

The following switches can be in the file because they are shared with phones, but have no effect on a
computer:

- `container`, `desktop-site` and `protected-media` belong to the Android app.
- `no-large-media` and `no-csp-reports` come from uBlock Origin.

## Rules

A rule consists of four words: the site of the page, the host of what it loads, the type of this, and what
should happen. They are in the same file, or are added by a command:

```rules
# No page may load anything from this host.
* ads.example * block
# One site may not run scripts of others, except those of one host.
news.example * 3p-script block
news.example cdn.example * noop
```

```
rule --keep news.example * 3p-script block
```

The first two can be `*` for everything, and include all hosts below them. If the second is a host, the type
is `*`. Otherwise it is one of these:

| Type | |
|---|---|
| `*` | Everything |
| `image` | Images |
| `3p` | Everything from other sites |
| `3p-script` | Scripts from other sites, also those inside of their frames |
| `3p-frame` | Frames from other sites |
| `1p-script` | Scripts of the site itself, in files |
| `inline-script` | Scripts inside of the page |

| Action | |
|---|---|
| `block` | Block it |
| `allow` | Load it, whatever filter lists say |
| `noop` | Cancel broader rules, so that filter lists decide |

The first of these steps in which there is a rule for the page decides:

- First come rules with the host, and the most specific one counts.
- Then `3p-script`, `3p-frame` or `1p-script`.
- Then `3p`.
- Then `image` or `inline-script`.
- At last `*`, for everything.

If there are several in one step, that with the most specific site counts. So a rule with a host for all
sites is stronger than one with a type for a single site. Rules are for what pages load. Pages themselves
can only be blocked by filters.

Instead of a host, the second word can be the beginning of an address, and the type then one that uBlock
Origin knows for filters, such as `script`, `image`, `xmlhttprequest` or `sub_frame`. These rules come
before all others:

```rules
shop.example https://cdn.example/tracking/ * block
```

## Filter lists

`browser:lists` shows all lists that the browser knows. Those on by default are the same as in uBlock
Origin. `list` switches them on or off, and adds others by their address, which has to begin with `https:`:

```
list fanboy-cookiemonster on
list https://lists.example/filters.txt on
```

They are updated by themselves, see `lists.update` in [browser-settings(5)](browser-settings.5.md).

Filters of your own are in the file `~/.config/browser/filters`, which `edit filters` opens. Their language
is that of uBlock Origin, which is explained in [its
documentation](https://github.com/gorhill/uBlock/wiki/Static-filter-syntax). Filters that change the source of
pages (`##^`) and scriptlets whose names begin with `trusted-` have no effect there. Each line is a filter:

```filters
! Block everything from a host, also on its own pages.
||tracker.example^
! Hide elements on a site, chosen like in CSS.
news.example##.newsletter
! Make an exception from a filter of a list.
@@||cdn.example/player.js$script,domain=video.example
```

## Sites without filtering

`trust` adds a site to those on which neither lists, rules nor the switches `no-…` of uBlock Origin have an
effect. This is for the case that a page does not work, and there is no time to look for the reason. The
switches for cookies, storage and permissions still apply. `trust` also removes the site again, and
`browser:site` shows if it is trusted. Trusted sites are not in the file with the rules.

## If a page does not work

- `st` switches filtering off. If this helps, `browser:site` shows what was blocked before, and a rule with
  `noop` or `allow` can do the same for a single host.
- `sj` switches JavaScript on, if it was off, and then also that of other sites.
- `site 3p-cookies allow`, if a login through another site or a video inside of the page fails.
- `site --keep cookies allow` and the same for `storage`, if it forgets who you are.

After this, `keep-changes` makes everything permanent that was changed since the browser was started, and
`forget-changes` takes it back. This is for all sites, and not only for the current one.

## Import from uBlock Origin

*Back up to file* in the settings of uBlock Origin saves everything. The program `tools/ubo_import.py`,
which is in the source code of the browser, converts this file, and then it is imported:

```sh
python3 ubo_import.py my-ublock-backup.txt -o converted.json
browser ":import $PWD/converted.json"
```

## See also

[browser(1)](browser.1.md), [browser(5)](browser.5.md), [browser-commands(5)](browser-commands.5.md)
