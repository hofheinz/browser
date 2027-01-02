# browser-commands(5): every command of the browser

Commands can be typed after `:`, bound to keys, put on buttons, written into the configuration, or sent from
a shell:

```sh
browser ':open --tab example.org'
```

A command is followed by its options and then by its arguments. Below, `[…]` is around what can be left out,
`<…>` stands for something to fill in, and `…` means that everything until the end belongs to it, including
spaces. Options have a long form, and most of them a short one, such as `--tab` or `-t`. Values of options
are written as `--mode=insert` or `--mode insert`. After `--`, nothing is taken for an option any more.

Several commands on one line are separated by ` ;; `. If one of them fails, the rest is not run. After
` || ` is a command that is only run if the one before fails: `escape --empty || line delete-left`. Names in
braces such as `{url}` are replaced by their values. [browser(5)](browser.5.md) lists them, and explains
quotes and keys.

A number typed before the keys of a command is its *count*: `3J` runs `tab-next` with the count 3. Commands
that do not mention it ignore it.

## Where a page opens

`open`, `home`, `up`, `increment`, `decrement` and `tab-clone` have the same options for this:

- `--tab`: in a new tab, which is shown.
- `--background`: in a new tab, while the current one stays visible.
- `--window`: in a new window. From a private one, this is a private one, too.
- `--private`: in a new private window. See [browser(1)](browser.1.md).
- `--here`: in the current tab. This is what happens without any of them, except for `tab-clone`.

## Pages

### `open`

`open [-t|--tab] [-b|--background] [-w|--window] [-p|--private] [--here] [<address>…]`

Opens an address, or searches for words. Without anything, opens the start page. What is typed is understood
like this:

- The name of a search engine and words search there: `w alpine linux`, if there is a setting `search.w`.
- Something with a scheme is opened as it is: `http://example.org`, `browser:settings`.
- Something that begins with `/` or `~/` is a file or directory of this computer, if it exists.
- What fits the expression in `open.address` is opened with `https:`, by default names with a dot such as
  `example.org`, or with a port or a slash at the end as in `nas:5000` and `nas/`. `localhost` is opened with
  `http:`.
- Everything else is searched for with the engine in `search.default`.

An address that begins with `javascript:` is a script for the current page. It only runs if it was typed
here or is a bookmark, and not if it was pasted.

### `back`

`back [-t|--tab] [-b|--background]`

Goes back to the page before. With a count, by as many pages. With `--tab` or `--background`, opens that
page in a new tab.

### `forward`

`forward [-t|--tab] [-b|--background]`

Goes forward again. With a count, by as many pages. The options are those of `back`.

### `reload`

`reload [-f|--force]`

Loads the page again. With `--force`, without using anything that was stored in the cache. If the page could
not be loaded, tries it again.

### `stop`

Stops loading.

### `home`

`home [-t|--tab] [-b|--background] [-w|--window] [-p|--private] [--here]`

Opens the start page, which is set with `start-page`.

### `up`

`up [-t|--tab] [-b|--background] [-w|--window] [-p|--private] [--here]`

Goes up in the path of the address. First, everything after `?` or `#` is removed, and then one directory
after the other. With a count, by as many levels.

### `increment`

`increment [-t|--tab] [-b|--background] [-w|--window] [-p|--private] [--here] [<by>]`

Adds to the last number in the address, for pages that are numbered. Adds the argument, or the count, or 1.
Numbers in the name of the server do not count.

### `decrement`

`decrement [-t|--tab] [-b|--background] [-w|--window] [-p|--private] [--here] [<by>]`

Subtracts from the last number in the address, in the same way, but not below 0.

### `save`

`save [--format=<html|complete|mhtml>] [<file>…]`

Saves the page. Asks for a name if there is none. `complete` is the default: an HTML file and a directory
with everything that belongs to it. `html` is only the page itself, and `mhtml` a single file with
everything. In the name of the file, `{title}` and the like are replaced, but cannot lead to another
directory. Existing files are only replaced after a question.

### `print`

`print [<file>…]`

Writes the page to a PDF file. Without a name, gives it to the program in `print.command`; if there is none,
asks for a name.

### `download`

`download [<address>…]`

Downloads an address, or the page itself. Where to is set with `download.directory` and `download.ask`, and
`browser:downloads` shows all downloads.

### `download-cancel`

`download-cancel [<number>]`

Cancels a download that is still running: the last one, or the one with this number in `browser:downloads`.

### `download-open`

`download-open [<program>…]`

Opens a download with a program: of those that are finished, the one that was started last. `{file}` is the
file; if it is missing, the file is the last argument. Without a program, `xdg-open` chooses one.

### `view-source`

Shows the source of the page in a new tab.

### `inspect`

Opens the developer tools of the engine for this page in a new tab.

### `zoom`

`zoom [-k|--keep] [<change>]`

Changes the size of the page: `in` and `out` by one step, `reset` to the usual one, or a number from 30 to
300 to this percentage. Without an argument, the count is the percentage. This lasts until another page is
loaded in the tab. With `--keep`, it also applies to all pages of this site in the future, as the switch
`zoom`. All pages of the browser itself, such as `browser:help`, are one site in this sense. For the size of
everything, see `site`.

### `find`

`find [-b|--backward] [<text>…]`

Searches for a text in the page, and marks all places. With `--backward`, upwards. Capitals only matter if
the text contains some. Without a text, removes the marks.

### `find-next`

Goes to the next place where the text was found, or upwards to the one before after `find --backward`. With
a count, by as many.

### `find-previous`

Goes in the other direction than `find-next`. With a count, by as many.

### `scroll`

`scroll <where>`

Scrolls the page, or the area or frame in which the cursor is. `where` is one of these:

- `up`, `down`, `left`, `right`: by the pixels in `scroll.step`, and in the time in `scroll.duration`.
- `page-up`, `page-down`: by almost the height of the window.
- `half-up`, `half-down`: by half of it.
- `top`, `bottom`: to the beginning or the end. With a count, both go to this percentage of the page.
- A number: by so many pixels downwards, or upwards if it is negative.
- A number with `%`: to this place.

With a count, all but the last one and `top` and `bottom` scroll so many times.

### `js`

`js [-p|--page] [-f|--frames] [-s|--show] <code>…`

Runs JavaScript in the page, until the end of the line. It sees the page, but runs apart from the scripts of
the page, which do not notice it. With `--page`, it runs among them, and can use their functions and
variables. With `--frames`, it runs in all frames. With `--show`, its result is shown as a message. Names in
braces are not replaced here. This also works if the switch `no-scripting` is on, except for `--page`.

## Tabs and windows

### `tab-close`

`tab-close [<number>]`

Closes this tab, or the one with this number, or the one whose number is the count. What the sites have
stored that were open in it is deleted, except for those that were also open in another tab, and unless the
switches `cookies` and `storage` say otherwise.

### `tab-next`

Goes to the next tab, or by as many as the count. After the last one comes the first one.

### `tab-previous`

Goes to the previous tab, or by as many as the count.

### `tab-select`

`tab-select [<number>…]`

Goes to a tab: a number, `-1` for the last one, `last` for the one used before, or words from its title or
address. Uses the count if there is nothing else.

### `tab-move`

`tab-move [<position>]`

Moves the tab to this position, or to that of the count. `+1` and `-1` move it by one, and around the ends.

### `tab-clone`

`tab-clone [-t|--tab] [-b|--background] [-w|--window] [-p|--private] [--here]`

Opens the same page again, in a new tab if there is no option.

### `tab-only`

`tab-only [-l|--left] [-r|--right]`

Closes all other tabs of the window. With `--left` or `--right`, only those on that side.

### `tab-reopen`

Opens the tab again that was closed last. This can be repeated. Private tabs cannot be opened again.

### `tab-detach`

Moves the tab to a window of its own.

### `tab-mute`

Switches the sound of the tab off or on.

### `window-close`

Closes the window with all its tabs, without a question. Closing the last window ends the browser.

### `fullscreen`

Shows only the page, on the whole screen, or ends this.

### `quit`

`quit [--save]`

Ends the browser, without a question, and deletes what sites have stored and may not keep. Downloads that are
still running are cancelled. With `--save`, the next start opens the same tabs, without those of private
windows.

## Without a mouse

### `hint`

`hint [-r|--rapid] [<group>] [<action>…]`

Shows labels to choose something on the page. The letters of a label choose it, and Escape ends this. The
group says what gets a label: `all` (the default), `links`, `inputs`, `images`, or any other for which there
is a setting `hint.<group>`. With `--rapid`, the labels stay for further choices. The action is what happens
then:

- `follow`, the default: clicks on it. In a text field, begins to type.
- `tab`, `background`, `window`, `private`: opens its address there.
- `yank`: copies its address.
- `download`: downloads its address.
- `prompt`: opens the prompt with its address after `open`, to change it.
- `hover`: moves the mouse there, for menus that open by this.
- `focus`: puts the cursor there.
- A command in which `{link}` stands for the address. It goes until the end of the line, so it can also be
  several.

```conf
bind ;m hint links spawn mpv {link}
bind ;p hint images open --tab {link}
bind ;t hint --rapid links tab
```

### `insert`

Changes to the mode in which keys go to the page.

### `mode`

`mode <mode>`

Changes to a mode: `normal`, `insert` or `pass`. See [browser(5)](browser.5.md).

### `prompt`

`prompt [--fixed=<text>] [--label=<text>] [<command>…]`

Opens the line for commands, with this text in it. So `bind o prompt open` begins to open an address. Names
in braces are replaced: `prompt open {url}` is for changing the current address.

- `--fixed`: what the line begins with, for good. It cannot be changed or deleted, and the cursor does not
  go there. Only what follows is the line, so that Backspace leaves the prompt if nothing else is in it. A
  space is added at the end, except after `=`. More than one word needs quotes.
- `--label`: what is shown in front of the line, instead of `:` and the fixed text.

```conf
bind o prompt --fixed=open
bind O prompt --fixed='open --tab'
bind go prompt --fixed=open {url}
bind / prompt --fixed=find --label=/
bind gt prompt --fixed=tab-select --label='tab '
```

### `press`

`press <keys>`

Sends keys to the page, as if they had been typed there: `press <Ctrl-a><Delete>`. They are not looked up in
the bindings.

### `keys`

`keys <keys>`

Does what these keys would do if they were typed in the browser.

### `focus-input`

Puts the cursor into the first text field of the page, but not in frames. With a count, into that one.

### `edit-text`

Opens the contents of the text field with the cursor in `editor`. When the editor ends, the text goes back
into the field. If the page has changed in the meantime, it goes to the clipboard instead.

### `escape`

`escape [--empty] [--unchanged]`

Ends whatever is going on: the prompt, a question, hints, a mode, the marks of a search, full screen.
Answers a question with no. With one of the options, it only leaves the prompt, and fails if it may not, so
that another command can follow after ` || `:

- `--empty`: only if there is nothing in the line, apart from a fixed beginning.
- `--unchanged`: only if the line is as it was when the prompt was opened.

With both, one of them is enough. This makes Backspace leave the prompt also if only the text is there that
it began with, such as `open`:

```conf
alias leave escape --empty --unchanged
bind --mode=prompt <Backspace> leave || line delete-left
```

A key that is held down does not leave the prompt in this way, so that deleting everything ends there.

## In the prompt

These are for keys in the mode `prompt`, which are all bound with `bind --mode=prompt`. Everything that is
possible there is a command, and can have other keys. The defaults are at the end of
[browser(5)](browser.5.md).

### `accept`

Runs the command that was typed, or gives the answer to a question.

### `complete`

`complete <direction>`

Chooses one of the proposals: `next`, `previous`, `page-down` or `page-up`. When a file is asked for, any of
them completes its name.

### `recall`

`recall <direction>`

Brings back what was typed before: `older`, or `newer` to return. Only lines that begin with what was typed
so far. They are remembered until the browser ends.

### `line`

`line [--select] [--spaces] <action>`

Edits the line that is being typed, also when it is the answer to a question. The cursor can be changed
with the settings that begin with `prompt.cursor`. Actions that move the cursor select the text on the way
with `--select`:

- `left`, `right`: by one character.
- `word-left`, `word-right`: to the beginning of a word, or to its end.
- `start`, `end`: of the line.
- `select-all`

Actions that delete something. If text is selected, they delete that instead:

- `delete-left`, `delete-right`: a character.
- `delete-word-left`, `delete-word-right`
- `delete-to-start`, `delete-to-end`
- `delete-all`: everything, whatever is selected.

Others:

- `copy`, `cut`, `paste`: with the clipboard. What can be pasted is limited, see the setting
  `prompt.paste-commands`.
- `paste-primary`: pastes what was selected last in any program.
- `paste-deleted`: puts back what the last action has deleted that deletes more than a character. Only until
  the prompt is closed.
- `undo`, `redo`
- `swap`: exchanges the two characters around the cursor, or the last ones at the end of the line.

Words consist of letters and digits. With `--spaces`, of everything but spaces, so that an address is a
single one. In a password, there are no words, and nothing of it can be copied.

An action fails without a message if there is nothing to do, so that something else can follow after ` || `:

```conf
bind --mode=prompt <Right> line right || complete next
bind --mode=prompt <Ctrl-c> line copy || escape
```

## Text

### `yank`

`yank [-p|--primary] [<what>…]`

Copies the address of the page. Or something else:

- `url`, `title`, `host`
- `selection`: the selected text.
- `link`: the address of the link under the mouse.
- `markdown`: title and address as a link in Markdown.
- Any other text: `yank {host}: {title}`.

With `--primary`, copies it to where selected text goes, for the middle mouse button.

### `text`

`text <action>`

Does something with text in the page: `copy`, `cut`, `paste`, `undo`, `redo`, `select-all` or `unselect`.

## Forms

These need a password manager. See [browser-forms(5)](browser-forms.5.md).

### `fill`

Asks the program in `form.query` for the contents of the form on this page, and fills it.

### `store`

`store [-u|--update] [--info=<text>]`

Gives the contents of the form to the program in `form.store`. With `--update`, as a new version of the
entry that was filled or stored in this tab before. The entry then only has the fields of the current form,
and no description, unless `--info` adds one again. `--info` is a description for yourself.

## Sites

What sites may do is explained in [browser-sites(5)](browser-sites.5.md). The page `browser:site` shows it
for the current one.

### `site`

`site [-k|--keep] [-e|--everywhere] [--host] <switch> [<value>…]`

Changes what this site may do, and loads the page again if necessary. All switches and their values are in
[browser-sites(5)](browser-sites.5.md). The change lasts until the browser ends, or for good with `--keep`.

It applies to all hosts of the site, such as `www.example.org` and `login.example.org`. With `--host`, only
to this one. With `--everywhere`, it is for all sites that have no value of their own. A value for a site
always counts more than that for all, and one for a host more than that for its site, no matter which was set
first. If something else counts for the page because of this, the message says so. The value `default` takes
away what was set for the site, so that the one for all counts again.

With several values, each call goes to the one after the current one, and after the last one to the first. If
the current one is not among them, it begins with the first one:

```conf
# Three states, and the same for all sites that have none of their own
bind sj site javascript off first-party on
bind sa site --everywhere javascript off first-party on
# Between dark and what is set for all sites
bind sd site dark css default
bind sz site zoom 100 150 200
```

Without a value, or with `toggle`, it goes through all values of `javascript`, between `true` and `false`,
`allow` and `session` for `cookies` and `storage`, `css` and `off` for `dark`, and `allow` and `block` for the
others. `zoom` has no such values.

What counts is the current value and not the permanent one. So `site --keep javascript` after
`site javascript` goes one step further. To keep the value that is there, use `keep-changes`.

Instead of a switch that forbids something, its opposite can be used: `site popups off` is the same as
`site no-popups true`.

### `rule`

`rule [-k|--keep] <rule>…`

Adds a rule in the format of uBlock Origin: source, destination, type and action. The action `remove`
removes the rule. It lasts until the browser ends, or for good with `--keep`. Pages that are open only notice
it after `reload`.

### `trust`

`trust [-k|--keep]`

Switches all filtering off for this site, or on again: filter lists, rules, and JavaScript if it was off.
Cookies and stored data are not affected. Until the browser ends, or for good with `--keep`.

### `keep-changes`

Makes all changes of `site`, `rule` and `trust` permanent that were to last until the browser ends. This is
for all sites, and not only for the current one.

### `forget-changes`

Takes all of them back. Pages that are open only notice it after `reload`.

### `list`

`list <name> <state>`

Switches a filter list `on` or `off`, or back to the `default`. `browser:lists` shows all names. The address
of any other list adds it, if it begins with `https:`. A list that is missing is loaded at once.

### `lists-update`

`lists-update [-f|--force]`

Updates the filter lists that are old enough, which also happens by itself. With `--force`, all of them.

### `clear-data`

`clear-data <what>`

Deletes what was stored:

- `site`: everything that this site has stored, also what it may keep.
- `all`: the same for all sites.
- `cache`: copies of pages and images. They are in `$XDG_RUNTIME_DIR`, which normally is only in memory.
- `history`: visited pages, closed tabs, what was typed into the prompt, and what pages have loaded. Messages,
  the list of downloads, and the way back in tabs that are open remain until the end.

`site` and `all` are for normal windows. What is stored in private ones is deleted when the last private tab
is closed.

## Files

### `edit`

`edit <what>`

Opens one of the files of the browser in `editor`: `config`, `rules`, `filters`, `bookmarks` or `dark`, which
is for the style of dark pages. Changes take effect when the file is saved.

### `import`

`import [--replace] <file>…`

Imports bookmarks, rules and filters from a file. This can be a file with the bookmarks of another browser in
HTML, what `export` has written on a computer or a phone, or the settings of uBlock Origin, converted as
explained in [browser-sites(5)](browser-sites.5.md).

With `--replace`, each kind of data that is in the file replaces everything of this kind, instead of adding to
it. With a single bookmark in the file, all others are gone then. A file in HTML is always added.

### `export`

`export <file>…`

Writes all rules, filters, lists and bookmarks to a file. If they are synchronised, the names of the devices
and the settings of phones are in it, too, but never passwords and the configuration. The file is not
encrypted.

## Bookmarks

They are also a text file. See [browser-bookmarks(1)](browser-bookmarks.1.md).

### `bookmark-add`

`bookmark-add [--folder=<path>] [--url=<address>] [<title>…]`

Adds the page to the bookmarks, or another address with `--url`. Without a title, that of the page is used, and
none for another address. Folders are written as `--folder=News/Science`, and made if they do not exist. If
the address is already in the folder, nothing is changed. To change a title or folder, use `edit bookmarks`.

### `bookmark-remove`

`bookmark-remove [<address>…]`

Removes the page, or an address, from the bookmarks, in all folders. The address has to be complete.

## Synchronisation

See [browser-sync(7)](browser-sync.7.md).

### `sync`

Synchronises now, as set in `sync.*`.

### `sync-connect`

Connects with other devices, and asks for the password that encrypts the data. Needed once, and again if one
of `sync.kind`, `sync.url` and `sync.user` has changed.

### `sync-disconnect`

Forgets the key for the synchronised data. The data stay where they are.

### `sync-share`

`sync-share <group> <with>`

Chooses for which devices a group of data is meant: `all`, `kind` (only other computers) or `none`. What they
have received before stays there. `browser:sync` shows the groups.

## Configuration

These can be in the configuration file, except for `config-reload`. With `--save`, they also change that
file: a line for the same setting, keys or name is replaced, or a new one added. Everything else in the file
stays as it is. `bar` and `source` have no `--save`.

### `set`

`set [--save] [-o|--output] <setting> [<value>…]`

Changes a setting. Without a value, shows it. All of them are explained in
[browser-settings(5)](browser-settings.5.md). An empty value is written as `''`. With `--output`, the value is
a program, and the first line that it writes becomes the setting:

```conf
set --output start-page sh -c 'cat ~/.start-page'
```

With `--save` as well, the program is written into the file, and not what it says now. More about this is in
[browser(5)](browser.5.md).

### `toggle`

`toggle [--save] <setting>`

Switches a setting on or off that is true or false. With `--save`, the new value is written into the file.

### `cycle`

`cycle [--save] <setting> <values>…`

Changes a setting to the next one of several values. Those with spaces need quotes:
`cycle font 'monospace 10' 'monospace 14'`. With `--save`, the new value is written into the file.

### `reset`

`reset [--save] <setting>`

Gives a setting its default value.

### `bind`

`bind [--mode=<mode>] [--save] <keys> <command>…`

Binds keys to a command, or several: everything until the end of the line. An older binding of the same keys
is replaced. `--mode` is `normal`, `insert`, `pass`, `prompt` or `hint`; without it, the binding is for
`normal`. How keys are written is explained in [browser(5)](browser.5.md).

### `unbind`

`unbind [--mode=<mode>] [--save] [--all] [<keys>]`

Removes a binding of the mode `--mode`, or else of `normal`. With `--all`, all of them, or all of the mode,
to begin from nothing.

### `alias`

`alias [--save] <name> <command>…`

Gives a name to a command or its beginning: after `alias t open --tab`, `t example.org` opens a tab. An
alias can contain several commands, and replace the name of a command.

### `bar`

`bar [--tabs=<number>] [--none] [<edge>] [<elements>…]`

Adds a bar at the `top` or `bottom` of all windows. The first one in the configuration replaces the default
ones, and `bar --none` there means that there are none. Typed by hand, it adds to those that are there, and
`bar --none` removes all. With `--tabs`, the bar is only shown if the window has at least so many tabs. Bars
and their elements are explained in [browser(5)](browser.5.md).

### `source`

`source [-o|--output] <file>…`

Runs the commands in another file. In the configuration, its name is relative to the file it is written in.
The browser does not notice when that file is changed; `config-reload` reads it again. With `--output`, runs
the commands that a program writes: `source --output my-colours --dark`.

### `config-reload`

Reads the configuration file again, which also happens by itself when it changes. What was only set for now
is forgotten.

## Other programs and commands

### `spawn`

`spawn [-s|--shell] [-m|--message] [-c|--commands] <program>…`

Runs a program, and everything until the end of the line belongs to it. `{url}` and the like become
arguments of it, each of them always a single one. What is allowed there is explained in
[browser(5)](browser.5.md).

- `--shell`: the line is run by `sh`. Names in braces are not replaced there, but there are variables such
  as `$BROWSER_URL`.
- `--message`: shows what the program has written.
- `--commands`: runs each line that it has written as a command. This cannot be used together with `--message`.

Both happen after the program has ended, and only if its status is 0. Otherwise, this is shown as an error.
For commands while it is running, the program can call `browser ':…'`.

```conf
bind <Ctrl-m> spawn mpv {url}
bind yp spawn --shell printf %s "$BROWSER_TITLE" | wl-copy
```

### `repeat`

`repeat <times> <command>…`

Runs a command several times, at most 1000.

### `again`

Runs the last command again that was bound to keys. With a count, with that one.

### `later`

`later <seconds> <command>…`

Runs a command after a time. Fractions are possible: `later 0.5 scroll top`.

### `message`

`message [-e|--error] <text>…`

Shows a text. With `--error`, as an error. If the command comes from a shell, it is also printed there.

### `get`

`get <text>…`

Prints a text in which names in braces are replaced, for calls from a shell: `browser ':get {url}'`. The
browser has to be running for this. Otherwise, shows it as a message.

### `help`

`help [<about>]`

Explains a command, a setting or a switch of sites: `help scroll.step`. Or opens a page of this manual by its
name, such as `browser-sites`, or `config` for that about the configuration file. Without anything, opens
`browser:help`, from where everything can be found.

## See also

[browser(1)](browser.1.md), [browser(5)](browser.5.md), [browser-settings(5)](browser-settings.5.md)
