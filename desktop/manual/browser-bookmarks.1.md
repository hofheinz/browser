# browser-bookmarks(1): show and change the bookmarks of the browser

```text
browser-bookmarks [--file=<file>] <command> [<options>] [<arguments>]
```

The bookmarks are a text file, which can be changed with this program or any editor. The browser does not
have to be running. If it is, it notices the change at once, and synchronises it with other devices.

## Commands

Folders are written as `News/Science`. Where a command changes a bookmark, `<address>` can also be its
title, or the beginning of either, if only one fits.

### `list`

`list [--json] [<folder>]`

Shows all bookmarks, or those in a folder, one per line: address and title.

### `find`

`find [--json] <word>…`

Shows those that contain all of the words in their address, title or folder.

### `folders`

Shows all folders.

### `add`

`add [--folder=<folder>] [--first] <address> [<title>…]`

Adds a bookmark at the end of the folder, or with `--first` at its beginning. The folder is made if it does
not exist.

### `remove`

`remove [--folder=<folder>] <address>…`

Removes bookmarks. With `--folder`, only looks there.

### `change`

`change [--folder=<folder>] [--url=<address>] [--title=<title>] [--to=<folder>] <address>`

Changes the address or title of a bookmark, or moves it to another folder.

### `add-folder`

`add-folder <folder>…`

Makes folders.

### `remove-folder`

`remove-folder [--all] <folder>…`

Removes folders. If something is in them, `--all` is needed.

### `rename-folder`

`rename-folder <folder> <new>`

Renames a folder, or moves it: `rename-folder News Old/News`.

### `sort`

`sort [<folder>]`

Sorts the bookmarks of a folder by their titles, or those in all folders.

### `import`

`import [--folder=<folder>] [<file>]`

Adds bookmarks from a file: HTML as other browsers export it, the JSON of `export`, or the text format
below. Leaves out those that are there already. Without a file, reads from the standard input.

### `export`

`export [--format=<html|json|text>] [<file>]`

Writes all bookmarks to a file or the standard output. Without `--format`, writes HTML for other browsers.

### `check`

Looks for mistakes in the file.

### `edit`

Opens the file in an editor, and then looks for mistakes.

### `path`

Shows where the file is.

### `help`

Shows a short help.

## The file

```text
# This is a comment.
https://example.org/ A title

[News]
https://news.example/ News of the day
[News/Science]
https://science.example/ Another one
```

It is in UTF-8, and each line stands for itself:

- An address, a space, and the title, which can be missing. Spaces in an address are written as `%20`.
- `[News/Science]` begins a folder. A `/` in its name is written as `\/`. Folders above it do not need a
  line.
- `#` begins a comment. Comments stay when the program or the browser changes the file.

Spaces at the beginning or end of a line, and empty lines, do not matter. The order is that in which the
browser shows the bookmarks. Those at the top, before the first folder, are in none.

If a line has a mistake, the browser ignores all changes of the file until it is corrected.

## Options

### `--file`

`--file=<file>`

Uses this file.

## Files

### `~/.config/browser/bookmarks`

The bookmarks. The directory `.config` is another one if `XDG_CONFIG_HOME` is set.

## Environment

### `BROWSER_BOOKMARKS`

Path of the file with the bookmarks, unless `--file` is used.

### `VISUAL`

The editor for `edit`. If it is not set, `EDITOR` is used, and then `vi`.

## Exit status

0 if everything went well, otherwise 1.

## Examples

Open a bookmark that was chosen in a menu:

```sh
browser-bookmarks list | fuzzel --dmenu |
  cut -d ' ' -f 1 | xargs browser
```

Move bookmarks from another browser:

```sh
browser-bookmarks import --folder=Old bookmarks.html
```

## See also

[browser(1)](browser.1.md), [browser-sync(7)](browser-sync.7.md)
