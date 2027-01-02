# browser(5): configuration file of the browser

The file `~/.config/browser/config` contains commands, one per line. They are the same that can be typed
after `:`, bound to keys, put on buttons, or sent from a shell with `browser ':…'`. So whatever works in one
of these places also works in the others.

```conf
# Lines that begin with # are comments.
set font Iosevka 11
set start-page https://example.org/
set search.w https://en.wikipedia.org/w/index.php?search={}
set editor foot vi {file}

bind gw open --tab https://en.wikipedia.org/
bind <Ctrl-m> spawn mpv {url}
bind zz zoom 150 ;; scroll top
unbind ZZ

alias n open --tab
bar --tabs=2 top tabs*
bar bottom mode keys url* blocked javascript scroll
source colours
```

These commands are allowed in the file: `set`, `reset`, `toggle`, `cycle`, `bind`, `unbind`, `alias`, `bar`
and `source`. What sites may do, and the size of their text, is in another file, see *Files* below. The
commands are explained in [browser-commands(5)](browser-commands.5.md), and all settings in
[browser-settings(5)](browser-settings.5.md).

The file does not have to exist. It only needs to contain what should be different from the defaults, which
are at the end of this page. The browser notices when it is changed, and reads it again at once. For changes
in a file that is read with `source`, or in what a program says, it needs the command `config-reload`. Changes that were made with
`set` or `bind` after `:` are forgotten then, unless they were made with `--save`, which writes them into the
file.

A line with a mistake is reported with its number, and all others still apply. `browser:messages` lists the
reports.

## Syntax

- Spaces separate the words of a command.
- In `'…'`, everything stays as it is. In `"…"`, a backslash makes an ordinary character of the next one.
  Outside of quotes, it does so, too.
- ` ;; ` with spaces around it separates commands. For `bind`, `alias`, `hint`, `repeat` and `later`, all
  commands until the end of the line belong to it. For `spawn` and `js`, the line until its end is the
  program or script.
- ` || ` does the same, but the command after it is only run if the one before fails, which is then not
  reported. So `tab-select mail || open --tab https://mail.example/` shows a tab, or opens one if there is
  none. In `set`, it belongs to the value, as that can be the script of a program.
- Where a text goes until the end of the command, as for `set` or `open`, quotes are not needed and are a
  part of it. Only `set` removes them if they are around the whole value.
- Options are written as `--name`, `--name=value` or `--name value`, and come first. After `--`, there are
  no more options.

## Values

When a command runs, these names in braces are replaced. This also works in the texts of bars, in
`window.title`, and with those of pages in `tab.text`. `browser ':get {scroll}'` shows one of them. Other
names stay as they are. In the configuration file itself, nothing is replaced: in `bind gs spawn mpv {url}`,
it only happens when the keys are typed.

| Value | |
|---|---|
| `{url}` | Address of the page |
| `{title}` | Title of the page |
| `{scheme}` | How it was loaded, such as `https` |
| `{host}` | Host of the page, such as `www.example.org` |
| `{path}` | What follows the host, such as `/news?page=2` |
| `{origin}` | Scheme, host and port, such as `https://www.example.org` |
| `{site}` | The site, which is the part of the host that somebody has registered, such as `example.org` |
| `{hover}` | Address of the link under the mouse |
| `{scroll}` | Position in the page: `top`, a percentage, `end`, or `all` if everything is visible |
| `{zoom}` | Size of the page, if it is not that of all sites |
| `{progress}` | How much of the page is loaded, while it is |
| `{found}` | Number of the current place and of all places that `find` has found |
| `{blocked}` | How many requests of this page were blocked |
| `{javascript}` | `-js` if scripts are off, `-3p-js` if only those of other sites are |
| `{cookies}` | `keep` if the cookies of this site stay, `-cookies` if it cannot store any |
| `{trusted}` | `unfiltered` if filtering is off |
| `{audio}` | `[sound]` if the page plays some, `[muted]` if it cannot |
| `{private}` | `private` in private windows |
| `{index}` | Number of the tab |
| `{total}` | Number of tabs in the window |
| `{count}` | Number that was typed before the keys |
| `{mode}` | Mode of the keyboard, if it is not `normal`; `question` while one waits for an answer |
| `{keys}` | Keys typed so far |
| `{message}` | The last message |
| `{selection}` | Selected text |
| `{clipboard}` | What was copied |
| `{primary}` | What was selected last in any program, and is pasted by the middle mouse button |
| `{downloads}` | How many downloads are running, and how far they are |
| `{sync}` | `syncing` while it happens, or `sync failed` |
| `{version}` | Versions of Qt and its engine |
| `{config}` | Path of the configuration file |
| `{link}` | In `hint`: address of the link that was chosen |

A value is always only a value: whatever a page has for its title, it cannot become a second argument, an
option or another command.

### Width and length

After a colon, a name in braces can say how wide the value is, as in Python:

| Written like this | |
|---|---|
| `{title:.20}` | At most 20 characters. Of `host`, `origin` and `site`, the end stays, as it says whose they are |
| `{title:20}` | At least 20 characters, with spaces after it |
| `{index:>3}` | At least 3 characters, with spaces before it |
| `{title:^20}` | The same, with the value in the middle |
| `{index:0>3}` | With another character than a space, in this case `007` |
| `{title:<20.20}` | Always exactly 20 characters |

This works everywhere where values are replaced, also in `form.eid` and the other formats for the password
manager: `{random:.8}` are 8 random digits. Without a value, there are only the spaces. If something has to
fit into a bar or tab, give it a `width`, `min` or `max` there instead, which is for letters of any width.

## Programs

`spawn`, and settings such as `editor`, start programs. The line is split into words as above, and then the
values are put in, so that each is a single argument at most. No shell is involved, and so `~`, `$HOME` and
`|` mean nothing. With `spawn --shell`, the line is run by `sh`. Values in braces are not replaced there, as
pages could then run programs. Instead, there are environment variables, which `spawn` sets in both cases.
Only `BROWSER_SELECTION` has to be mentioned in the command, as the browser asks the page for it:

| Variable | |
|---|---|
| `BROWSER_URL` | Address of the page |
| `BROWSER_TITLE` | Its title |
| `BROWSER_HOST` | Its host |
| `BROWSER_SELECTION` | Selected text |
| `BROWSER_LINK` | Address of the link that was chosen with `hint` |
| `BROWSER_HOVER` | Address of the link under the mouse |
| `BROWSER_COUNT` | Number that was typed before the keys |

```conf
bind yp spawn --shell printf %s "$BROWSER_TITLE" | wl-copy
bind gn spawn notify-send -- {title}
```

Many programs take an argument that begins with `-` for an option. Therefore, `spawn` refuses to start the program
if a value would make an argument begin like this, unless there is `--` somewhere before it.

A program can also control the browser: with `browser ':…'`, or by printing commands if it was started with
`spawn --commands`, which runs them when the program has ended.

### Settings from programs

Every setting can be the output of a program, with the option `--output` of `set`. Its first line is the
value. With the same option, `source` runs everything that a program writes as if it were in the file:

```conf
set --output sync.user pass show dav.example.org/name
set --output sync.password pass show dav.example.org/password
set --output font sh -c 'test $(hostname) = tv && echo Sans 20'
source --output sh -c '~/.config/browser/colours.sh dark'
```

- Values in braces are not replaced here. As above, there is no shell, unless the program is one, as in the
  last two lines.
- At the start, the browser waits for these programs, for at most a minute each. When the file is read again,
  it can still be used while they run.
- `sync.url`, `sync.user` and `sync.password` are an exception: as they are only needed for synchronising,
  their programs do not run before that.
- If a program fails, this is reported like a mistake in the file, and the setting keeps the value it had.
- What `source --output` runs can do everything that the file can, including other programs. So it should only
  be a program that you trust as much as the file.

## Keys

`bind` takes keys and a command: `bind gd download`. Most characters stand for themselves, and several of
them are typed one after the other. Everything else is written between `<` and `>`:

- `<Ctrl-x>`, `<Alt-x>`, `<Meta-x>` (the key with a logo), and together `<Ctrl-Alt-x>`. Letters are small
  here, and `<Ctrl-Shift-x>` is for the capital one.
- `<Escape>`, `<Tab>`, `<Backspace>`, `<Return>`, `<Insert>`, `<Delete>`, `<Home>`, `<End>`, `<PageUp>`,
  `<PageDown>`, `<Left>`, `<Up>`, `<Right>`, `<Down>`, `<Menu>`, `<Back>`, `<Forward>`, and `<F1>` to
  `<F24>`.
- `<Space>`, `<Less>`, `<Greater>` and `<Minus>`, for characters that mean something here. With Shift, other
  characters are simply written as what appears: `?`, `G`.
- `<MouseMiddle>` and `<MouseRight>` on a page, and `<Ctrl-WheelUp>` and `<Ctrl-WheelDown>`, also with other
  modifiers.

Digits before the keys are a count for the command, unless a binding begins with them. If a key does not
continue what was typed, it begins something new.

Each binding belongs to a mode:

- `normal`: keys are commands. Of those that are not bound, characters do nothing, and all others such as
  Return and Tab go to the page.
- `insert`: keys go to the page, except for those that are bound. Begins with `insert`, with a click into a
  text field, or with a hint for one. Ends with Escape, or when another tab is chosen.
- `pass`: like `insert`, but by default only Shift-Escape is bound, which ends it, and it also stays for other
  tabs. For pages with many keys of their own.
- `prompt`: typing in the line for commands and questions.
- `hint`: choosing a label.

```conf
bind --mode=insert <Ctrl-g> mode normal
bind --mode=insert <Alt-p> fill
bind --mode=prompt <Ctrl-j> complete next
unbind <Ctrl-q>
```

`unbind --all` removes all bindings, for those who want to begin from nothing. Then at least `:` in `normal`
and `<Return>` in `prompt` should be bound. `browser:keys` shows all that there are.

## Bars

A window has any number of bars at the top and bottom. Each is a line of elements:

```conf
bar --tabs=2 top tabs*
bar bottom mode keys url*2 title* button(text="[fill]",click="fill")
```

The first `bar` in the file replaces the default bars, and the others add to it. With only `bar --none`, there
are none. With `--tabs=2`, the bar is only there if the window has at least two tabs. Bars at the same edge are
in the order of the file, from top to bottom.

An element is a name. After it, there can be:

- `*` or `*2`: it gets a share of the space that others do not need, in this case twice the one of an
  element with `*`. Without it, an element is as wide as its text.
- Settings in brackets, separated by commas: `title*(max=40,align=centre)`.

Elements without a text take no space. If there is not enough for a text, only its values get shorter, the
longest one first, and everything around them stays.

| Element | |
|---|---|
| `tabs` | The tabs. A click selects one, the middle button closes it |
| `url` | The address, with the host in another colour. A click makes it editable |
| `space` | Nothing. `space*` moves everything after it to the other side |
| `text` | What the setting `text` says |
| `button` | The same |

All values above are elements as well, such as `title` or `scroll`, except for `origin`, `scheme`, `path`,
`site`, `count`, `selection`, `clipboard`, `primary`, `config` and `link`.

| Setting | |
|---|---|
| `text` | What to show, with values in braces: `text="{host}: {title}"` |
| `width` | Width in characters |
| `min` | Smallest width |
| `max` | Largest width |
| `align` | `left`, `centre` or `right` |
| `padding` | Space to the left and right of the text, in characters, instead of `bar.side-padding` |
| `bold` | Bold letters, with or without `=true`. For `url`, also `host`, for only this part |
| `foreground` | Colour of the text. For `url`, of everything but the host |
| `background` | Colour behind it |
| `click` | Command for the left mouse button |
| `middle` | Command for the middle one |
| `right` | Command for the right one |
| `wheel-up` | Command for the wheel |
| `wheel-down` | The same in the other direction |

A value needs quotes if it contains a space, a comma or a bracket. In a command, `{url}` and the others are
replaced when it runs:

```conf
bar top url*(right="yank") button(text="[js]",click="site javascript")
```

### The address

Without `text`, `url` shows the whole address. With `text`, it shows what this says. The host keeps its
colour, and is the last to be cut off if there is not enough space:

```conf
bar top url*(text="{host}")
bar top url*(text="{host}{path}",bold=host)
bar top url*(text="{title} ({scheme}, {host})",foreground=#ebdbb2)
```

In `url`, `{host}` includes the port. For pages without a host, such as files, it is the whole address, so that
there is always something to be seen. Without `{url}` and `{host}`, `text` is shown like that of any other element.

## Examples

A light look:

```conf
set color.bar.foreground #3c3836
set color.bar.background #ebdbb2
set color.url.secure #427b58
set color.url.insecure #9d0006
set color.tab.foreground #7c6f64
set color.tab.background #d5c4a1
set color.tab.current.foreground #fbf1c7
set color.tab.current.background #504945
set color.prompt.foreground #282828
set color.prompt.background #fbf1c7
set color.completion.foreground #3c3836
set color.completion.background #f2e5bc
```

Without bars, but with the address in the title of the window and a key that shows a bar:

```conf
bar --none
set window.title {host} - {title}
bind gb bar bottom mode url* scroll
```

Buttons for the mouse:

```conf
bar top button(text=" < ",click="back") button(text=" > ",click="forward") url*
bar top tabs*(wheel-up="tab-previous",wheel-down="tab-next")
```

Everything at the top, and more space between the texts:

```conf
bar top tabs*(padding=1)
bar top url*(text="{host}{path}",bold=host) scroll
set bar.side-padding 0.8
set tab.gap 4
set prompt.position top
```

Videos, and a page read later:

```conf
alias play hint links spawn mpv {link}
bind ;m play
bind gl bookmark-add --folder=Later ;; tab-close
```

## Files

### `config`

The configuration. It may be a link to another file, for example one under version control.

### `bookmarks`

One per line: an address, and then a title. The format is explained in
[browser-bookmarks(1)](browser-bookmarks.1.md).

### `rules`

What sites may do: JavaScript, cookies, or how large their text is. For example, `zoom: * 120` makes all
pages larger, including those of the browser itself. The format is explained in [browser-sites(5)](browser-sites.5.md).

### `filters`

Filters of your own. The same page explains them.

All four are in `~/.config/browser`, or in `$XDG_CONFIG_HOME/browser`, or in the directory of the file after
`--config`. The last three can be synchronised. The browser changes them itself, for example with
`bookmark-add`. They can also be changed with any editor or program, and while the browser is running.

When the browser changes `rules`, it sorts the lines. Comments stay, each in front of the line that was below
it. If there is a mistake in `bookmarks` or `rules`, nothing in this file counts until it is corrected, and
the last correct state still applies. In `filters`, a line that is not understood is ignored without a
message.

## Defaults

What applies before the configuration file is read:

```conf
# What applies before the configuration file is read. It has the same
# commands.

bar --tabs=2 top tabs*
bar bottom mode keys url* hover audio blocked javascript found progress zoom scroll

# Pages
bind o prompt open
bind O prompt open --tab
bind go prompt open {url}
bind gO prompt open --tab {url}
bind w prompt open --window
bind gp prompt open --private
bind t open --tab
bind T tab-clone
bind gh home
bind H back
bind L forward
bind <Back> back
bind <Forward> forward
bind r reload
bind R reload --force
bind <F5> reload
bind x stop
bind gu up
bind <Ctrl-a> increment
bind <Ctrl-x> decrement
bind pp open {clipboard}
bind Pp open --tab {clipboard}
bind pP open {primary}
bind PP open --tab {primary}
bind gs view-source
bind gi inspect
bind gd download

# Scrolling and searching
bind j scroll down
bind k scroll up
bind h scroll left
bind l scroll right
bind <Down> scroll down
bind <Up> scroll up
bind <Left> scroll left
bind <Right> scroll right
bind <Space> scroll page-down
bind <Shift-Space> scroll page-up
bind <PageDown> scroll page-down
bind <PageUp> scroll page-up
bind <Ctrl-f> scroll page-down
bind <Ctrl-b> scroll page-up
bind <Ctrl-d> scroll half-down
bind <Ctrl-u> scroll half-up
bind gg scroll top
bind G scroll bottom
bind <Home> scroll top
bind <End> scroll bottom
bind / prompt find
bind ? prompt find --backward
bind n find-next
bind N find-previous
bind + zoom in
bind - zoom out
bind = zoom reset
bind <Ctrl-WheelUp> zoom in
bind <Ctrl-WheelDown> zoom out

# Tabs
bind d tab-close
bind u tab-reopen
bind J tab-next
bind K tab-previous
bind <Ctrl-Tab> tab-next
bind <Ctrl-Shift-Tab> tab-previous
bind <Ctrl-PageDown> tab-next
bind <Ctrl-PageUp> tab-previous
bind gt prompt tab-select
bind ga tab-select last
bind g0 tab-select 1
bind g$ tab-select -1
bind gJ tab-move +1
bind gK tab-move -1
bind gm tab-mute
bind <Alt-1> tab-select 1
bind <Alt-2> tab-select 2
bind <Alt-3> tab-select 3
bind <Alt-4> tab-select 4
bind <Alt-5> tab-select 5
bind <Alt-6> tab-select 6
bind <Alt-7> tab-select 7
bind <Alt-8> tab-select 8
bind <Alt-9> tab-select -1

# Hints
bind f hint
bind F hint links background
bind ;t hint links tab
bind ;b hint links background
bind ;r hint --rapid links background
bind ;w hint links window
bind ;y hint links yank
bind ;h hint all hover
bind ;i hint inputs focus
bind ;d hint links download
bind ;o hint links prompt open {link}
bind ;O hint links prompt open --tab {link}
bind ;I hint images download

# Forms
bind gf fill
bind gS store

# Text
bind yy yank
bind yt yank title
bind ys yank selection
bind ym yank markdown
bind <Ctrl-c> text copy
bind <Ctrl-Insert> text copy

# Sites
bind sj site javascript off first-party on
bind sJ site --keep javascript off first-party on
bind sc site cookies toggle
bind sC site --keep cookies toggle
bind sd site dark toggle
bind sD site --keep dark toggle
bind st trust
bind sT trust --keep
bind ss open --tab browser:site
bind M bookmark-add

# Modes
bind : prompt
bind i insert
bind gI focus-input
bind <Ctrl-v> mode pass
bind <Escape> escape
bind . again
bind <F1> help
bind <F11> fullscreen
bind ZQ quit
bind ZZ quit --save
bind <Ctrl-q> quit

bind --mode=insert <Escape> mode normal
bind --mode=insert <Ctrl-e> edit-text
bind --mode=insert <Ctrl-Tab> tab-next
bind --mode=insert <Ctrl-Shift-Tab> tab-previous
bind --mode=insert <Shift-Insert> text paste
bind --mode=pass <Shift-Escape> mode normal
bind --mode=hint <Escape> escape

bind --mode=prompt <Return> accept
bind --mode=prompt <Escape> escape
bind --mode=prompt <Tab> complete next
bind --mode=prompt <Shift-Tab> complete previous
bind --mode=prompt <Down> complete next
bind --mode=prompt <Up> complete previous
bind --mode=prompt <PageDown> complete page-down
bind --mode=prompt <PageUp> complete page-up
bind --mode=prompt <Ctrl-p> recall older
bind --mode=prompt <Ctrl-n> recall newer
bind --mode=prompt <Backspace> escape --empty || line delete-left
bind --mode=prompt <Shift-Backspace> keys <Backspace>
bind --mode=prompt <Ctrl-h> keys <Backspace>
bind --mode=prompt <Delete> line delete-right
bind --mode=prompt <Ctrl-d> line delete-right
bind --mode=prompt <Ctrl-w> line --spaces delete-word-left
bind --mode=prompt <Ctrl-Backspace> line delete-word-left
bind --mode=prompt <Alt-Backspace> line delete-word-left
bind --mode=prompt <Ctrl-Delete> line delete-word-right
bind --mode=prompt <Alt-d> line delete-word-right
bind --mode=prompt <Ctrl-u> line delete-to-start
bind --mode=prompt <Ctrl-k> line delete-to-end
bind --mode=prompt <Ctrl-y> line paste-deleted
bind --mode=prompt <Ctrl-t> line swap
bind --mode=prompt <Left> line left
bind --mode=prompt <Right> line right
bind --mode=prompt <Ctrl-b> line left
bind --mode=prompt <Ctrl-f> line right
bind --mode=prompt <Ctrl-Left> line word-left
bind --mode=prompt <Ctrl-Right> line word-right
bind --mode=prompt <Alt-b> line word-left
bind --mode=prompt <Alt-f> line word-right
bind --mode=prompt <Home> line start
bind --mode=prompt <End> line end
bind --mode=prompt <Ctrl-a> line start
bind --mode=prompt <Ctrl-e> line end
bind --mode=prompt <Shift-Left> line --select left
bind --mode=prompt <Shift-Right> line --select right
bind --mode=prompt <Ctrl-Shift-Left> line --select word-left
bind --mode=prompt <Ctrl-Shift-Right> line --select word-right
bind --mode=prompt <Shift-Home> line --select start
bind --mode=prompt <Shift-End> line --select end
bind --mode=prompt <Ctrl-Shift-a> line select-all
bind --mode=prompt <Ctrl-c> line copy
bind --mode=prompt <Ctrl-Insert> line copy
bind --mode=prompt <Ctrl-x> line cut
bind --mode=prompt <Shift-Delete> line cut
bind --mode=prompt <Ctrl-v> line paste
bind --mode=prompt <Shift-Insert> line paste
bind --mode=prompt <Ctrl-Shift-Insert> line paste-primary
bind --mode=prompt <Ctrl-z> line undo
bind --mode=prompt <Ctrl-Shift-z> line redo
```

## See also

[browser(1)](browser.1.md), [browser-settings(5)](browser-settings.5.md),
[browser-commands(5)](browser-commands.5.md), [browser-sites(5)](browser-sites.5.md)
