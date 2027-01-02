# browser-forms(5): filling in and storing forms with a password manager

The browser stores no passwords. Instead, it runs two programs, which can be small scripts around any
password manager:

```conf
set form.query form-query
set form.store form-store
```

The command `fill` (by default the keys `gf`) asks the first one for an entry and fills in the form on the
page. The command `store` (`gS`) gives the contents of the form to the second one. Both settings are
programs with arguments, as explained in [browser(5)](browser.5.md).

## The query program

It gets the address of the page in several ways, and can use whichever suits it:

| Where | |
|---|---|
| `{url}` | The address, in an argument: `set form.query form-query {url}` |
| `{origin}` | Only scheme, host and port, such as `https://www.example.org` |
| `BROWSER_URL` | The address, as an environment variable |
| `BROWSER_ORIGIN` | Scheme, host and port, as an environment variable |
| Standard input | The address, as a line |

It writes one entry to its standard output: a JSON object in UTF-8, as described below. It can take its
time, for example to show a menu or to ask for a password. If it writes nothing, nothing is filled in. If
its status is not 0, this is shown as an error.

If the form is in a frame of another site, as with some logins, the address is that of the frame.

## The store program

It gets an entry in the same format on its standard input, and never as an argument, which other programs
could see. The address is there as for the other program. It should end with the status 0 only if the entry
was really stored.

What is stored is the form with the cursor, or the one with a password if the cursor is in none, or else the
first form. Empty fields are left out, and fields with neither a name nor a type. Buttons, files, searches
and hidden fields are not stored either, as the last ones often contain values that are only valid once.

## Entries

```json
{
  "eid": "form.52077216350916480271",
  "type": "form",
  "url": "https://www.example.org",
  "info": "second account",
  "field.user:text": "name",
  "field.pass:password": "secret"
}
```

| Key | Value |
|---|---|
| `eid` | Name of the entry: `form.` and a random number. The browser makes one with 20 digits |
| `type` | Always `form` |
| `url` | Origin of the page: scheme, host, and port if it is not the usual one |
| `info` | A text for yourself, from `store --info=…`. Can be missing |
| `field.<name>:<type>` | Content of the field with this `name` and `type` in the page |

All other keys are ignored. In the names of fields:

- If a field has no name, its key is only `field.:password`. In entries that are filled in, `:password` is
  enough.
- If an input field has no type, `:<type>` is missing.
- The type is what follows the last colon, if that is one that HTML knows. So a name can contain colons.
- If there are several fields with the same name and type, `#2` follows after the second one, `#3` after the
  third one, and so on: `field.:password#2`.
- Lists to choose from and larger text fields have the types `select` and `textarea`.
- Checkboxes and radio buttons are only stored if they are chosen, with the value they have in the page.

If the key of the password does not fit to the page, but there is exactly one password in the entry and one
visible field for it in the page, it is filled in nevertheless, and so is the field before it. This helps if
a site has renamed them.

If there is no field with this name, but one with this name as its `id`, that one is filled in.

## How fields are filled in

Many pages do not accept a field that suddenly has a value. They wait for keys, or only look at the last
letter each time something changes. So the browser does what a person would do, and the scripts of the page
can hardly tell the difference:

- Checkboxes, radio buttons and lists come first, then the text, from top to bottom. The cursor ends up in
  the last text field, mostly the one for the password, so that `<Return>` sends the form.
- Each field gets the cursor and is clicked. If it cannot be changed yet, the browser waits for up to a
  second. Then the text is typed letter by letter, each with all events of a real key.
- If a page still does not take the text, the whole field is replaced.

Texts of more than 500 letters are always filled in at once, and `set form.typing false` does this for all
fields. For pages that cannot keep up, there can be a pause after each letter, in milliseconds:

```conf
set form.delay 30
```

Some pages show stars of their own instead of a password, and keep what was typed somewhere else in the
form. `store` finds it there. If it does not, nothing is stored, and there is a message.

## Protection against imitated sites

If `url` in the entry is not the origin of the form, there is a question before anything is filled in. A
page that only looks like the right one cannot get a password without this warning. Therefore, a query
program should not look for similar names itself and then change `url`, but always write what was stored.

There is no question if the entry was stored for `http:` and the page now uses `https:`. With
`set form.check site`, there is also none for other hosts of the same site, unless the page uses `http:`.

## Changed passwords

Each `store` makes a new entry. `store --update` keeps the `eid` of the entry that was filled in or stored
before in this tab, so that the program can replace it:

```conf
bind gU store --update
```

The new entry only contains the fields of the form that is visible now. A form for changing a password mostly
has no field for the name, and other names for its fields. So after a change, log in once more: fill in the
old entry with `fill`, type the new password over it, and use `store --update` before you send the form. A
description has to be given again with `--info`.

## Example

These scripts use `pass` with one entry per login, in a directory for each host. They need `jq`, and a menu
such as `fuzzel --dmenu`, `wmenu` or `dmenu`. This one is `form-store`:

```sh
#!/bin/sh
entry=$(cat)
id=$(printf %s "$entry" | jq -r .eid)
host=$(printf %s "${BROWSER_ORIGIN#*://}" | tr -c 'A-Za-z0-9.-' _)
case ${id#form.} in '' | *[!0-9]*) exit 1 ;; esac
case $host in '' | .*) exit 1 ;; esac
printf '%s\n' "$entry" |
  pass insert --multiline --force "web/$host/$id"
```

And this one is `form-query`, which shows a menu if there are several entries:

```sh
#!/bin/sh
host=$(printf %s "${BROWSER_ORIGIN#*://}" | tr -c 'A-Za-z0-9.-' _)
case $host in '' | .*) exit 1 ;; esac
store=${PASSWORD_STORE_DIR:-$HOME/.password-store}
cd "$store/web/$host" 2>/dev/null || exit 0
set -- form.*.gpg
if [ $# -gt 1 ]; then
  choice=$(for file; do
    id=${file%.gpg}
    pass show "web/$host/$id" | jq -r '[
      .info,
      (to_entries[] | select(.key | test(":(text|email)$")) | .value),
      .eid
    ] | map(strings) | join("  ")'
  done | fuzzel --dmenu) || exit 0
  set -- "${choice##* }.gpg"
fi
pass show "web/$host/${1%.gpg}"
```

Both can be tried without the browser:

```sh
BROWSER_ORIGIN=https://www.example.org form-query
```

## See also

[browser(1)](browser.1.md), [browser-settings(5)](browser-settings.5.md),
[browser-commands(5)](browser-commands.5.md)
