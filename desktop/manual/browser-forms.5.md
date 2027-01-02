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

It gets the address of the page in three ways, and can use whichever suits it: as a line on its standard
input, in the environment variable `BROWSER_URL`, and as `{url}` in its arguments:

```conf
set form.query form-query {url}
```

This is the whole address, unless you choose another format with `form.query.url`, which is explained
below. Independent of that, there are always these:

| Argument | For `https://login.example.org:8443/start?x=1` |
|---|---|
| `{page}` | The whole address |
| `{origin}` | `https://login.example.org:8443`, without the port if it is the usual one |
| `{scheme}` | `https` |
| `{host}` | `login.example.org` |
| `{path}` | `/start?x=1`, and nothing if it is only `/` |
| `{site}` | `example.org`, the part that somebody has registered |

They are in the environment as well, as `BROWSER_PAGE`, `BROWSER_ORIGIN` and so on.

It writes one entry to its standard output: a JSON object in UTF-8, as described below. It can take its
time, for example to show a menu or to ask for a password. If it writes nothing, nothing is filled in. If
its status is not 0, this is shown as an error.

If the form is in a frame of another site, as with some logins, the address is that of the frame.

## The store program

It gets an entry in the same format on its standard input, and never as an argument, which other programs
could see. All that the other program knows about the page is there as well, only that `{url}` and
`BROWSER_URL` are the same as `url` in the entry. It should end with the status 0 only if the entry was
really stored.

What is stored is the form with the cursor, or the one with a password if the cursor is in none, or else the
first form. Empty fields are left out. Buttons, files, searches and hidden fields are not stored either, as
the last ones often contain values that are only valid once.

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
| `eid` | Name of the entry: `form.` and a random number with 20 digits |
| `type` | Always `form` |
| `url` | Origin of the page: scheme, host, and port if it is not the usual one |
| `info` | A text for yourself, from `store --info=…`. Can be missing |
| `field.<name>:<type>` | Content of the field with this `name` and `type` in the page |

All other keys are ignored, and not given to the page. How `eid`, `url` and the names of fields look can be
changed, as follows. Checkboxes and radio buttons are only stored if they are chosen, with the value they
have in the page.

## Formats of addresses

The settings `form.query.url` and `form.store.url` say what the first program gets as the address, and what
is stored as `url` in an entry. Both can contain `{url}`, which is the whole address here, and `{origin}`,
`{scheme}`, `{host}`, `{path}` and `{site}`, as above. With the same format for both, a program only has to
look for entries with exactly the address that it gets:

```conf
set form.query.url {scheme}://{host}
set form.store.url {scheme}://{host}
```

What an entry does not say, the browser cannot check before it fills it in. This one does not contain the
port. On pages with an unusual one, there is a question each time, until you allow it:

```conf
set form.check host
```

## Format of the name of an entry

The setting `form.eid` can contain these values:

| Value | |
|---|---|
| `{random}` | A random number with 20 digits, for names that are never there twice |
| `{time}` | The time, in seconds since 1970 |
| `{scheme}`, `{host}`, `{site}` | As in the table above |

Others are not possible, as a page could use them to choose the name of a file. Examples:

```conf
set form.eid {host}.{random}
set form.eid web/{site}/{time}
```

Without `{random}`, think of what your program does if there is already an entry with this name. With
`{host}` alone, there can only be one for each host, and `store` replaces it.

## Formats of the names of fields

The setting `form.fields` is a list of formats, with spaces between them. Each field gets the first one
whose values all exist. A value is an attribute of the field in the page, such as `{name}`, `{id}`,
`{autocomplete}`, `{placeholder}`, `{aria-label}` or `{data-test}`, and counts as missing if it is empty.
`{type}` is `select` for lists to choose from, and `textarea` for larger text fields.

The usual formats are `field.{name}:{type}`, `field.{name}`, `field.#{id}:{type}`, `field.#{id}` and
`field.:{type}`, in this order. So there is always a name, unless there is really nothing to be said:

| In the page | In the entry |
|---|---|
| `<input name="user" id="a" type="text">` | `field.user:text` |
| `<input name="user">` | `field.user` |
| `<input id="pw" type="password">` | `field.#pw:password` |
| `<input name="" type="password">` | `field.:password` |

If you prefer the `id` to the name, or want names without types:

```conf
set form.fields field.#{id}:{type} field.{name}:{type} field.:{type}
set form.fields field.{name} field.#{id} field.{type}
```

Many pages say what a field is for with the attribute `autocomplete`, for example `username` or
`current-password`. Such names stay the same when a site changes everything else. `on` and `off` say nothing
about the field, and count as missing:

```conf
set form.fields {autocomplete} {name} #{id} {type}
```

Some rules are always the same:

- If several fields would get the same name, `#2` follows after the second one, `#3` after the third one,
  and so on: `field.:password#2`.
- A field cannot be called `eid`, `type`, `url` or `info`. It gets the next format instead.
- When a form is filled in, all formats of the setting are understood, and all usual ones. So old entries
  are still good after you have changed the setting. What is stored with `store --update` then has the new
  names.
- `field.pw:password` also finds a field with this `id`, if none has this name. `:password` is enough
  instead of `field.:password`.

If the name of the password does not fit to the page, but there is exactly one password in the entry and one
visible field for it in the page, it is filled in nevertheless, and so is the field before it. This helps if
a site has renamed them, or uses another `id` each time. The name has to contain the type for that.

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

If the entry is for another address than that of the form, there is a question before anything is filled in.
This is decided by `url` in the entry, and there has to be the same scheme, host and port. A page that only looks like the right one cannot get a password without this warning. Therefore, a query
program should not look for similar names itself and then change `url`, but always write what was stored.

There is no question if the entry was stored for `http:` and the page now uses `https:`. If there is no
scheme in the entry, it counts as `https:`. With `set form.check host`, the port does not matter. With
`set form.check site`, there is also no question for other hosts of the same site, unless the page uses
`http:`.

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

These scripts use `pass` with one entry per login, in a directory for each host, and the usual formats. They
need `jq`, and a menu such as `fuzzel --dmenu`, `wmenu` or `dmenu`. This one is `form-store`:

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
