# Data format

Version 1.1. This document is normative: any client (Android, desktop, scripts) can be written from
it without looking at the Android app. The reference implementation is `core`, and
`core/testdata/` holds test vectors. Version 1.1 adds sections 3.12, 5.4 and 5.5.

## 1. Snapshot

A snapshot is a UTF-8 text file with `\n` line ends. The first line is a header, every other
non-empty line is one record, both as a JSON object. The same format is used for

- the store a client keeps on disk,
- exports, backups and imports (suggested file name `*.records.jsonl`),
- the plaintext of an encrypted sync file.

```
{"format":"browser-records","major":1,"minor":1}
{"c":"rule","k":"* * 3p-frame","v":"block","t":"2026-12-31T18:00:00.000Z-0000","d":"9f3a61c2"}
{"c":"switch","k":"cookies: example.com","v":"allow","t":"2026-12-31T18:05:00.000Z-0000","d":"9f3a61c2"}
```

**Versions.** A reader must accept any `minor`. It must refuse a `major` higher than it knows, and
must then not write to the place the file came from either.

## 2. Records

| Field | Type | Meaning |
|---|---|---|
| `c` | string, not empty | Collection |
| `k` | string | Key, unique within the collection |
| `v` | any JSON | Value. `null` means that the record was deleted |
| `t` | string | Time stamp, section 2.1 |
| `d` | string | ID of the device that wrote the record |
| other | any JSON | Reserved for later versions |

Numbers must survive a round trip through IEEE double precision.

**Preserving the unknown.** A client must keep records of collections, keys and values it does not
understand, and fields it does not know, and must write them back unchanged. It must not delete a
record only because it cannot use it.

`docs/records.schema.json` is a JSON schema for the lines of a snapshot.

### 2.0 Import files

Records in a file that a user imports may leave out both `t` and `d`. Either way, importing is a
change made by the user at that moment: the client ignores the file's stamps and writes new ones.

- *Merge*: every record of the file is written. Records the store already has with the same value
  are left alone.
- *Replace*: additionally, records in the collections that occur in the file, but not in the file
  itself, are deleted. Collections that do not occur in the file are not touched.
- In the ordered collection 3.6 the keys of the file only give the order. The client skips
  items it already has and appends the others with new keys.

### 2.1 Time stamps

`YYYY-MM-DDTHH:MM:SS.mmmZ-CCCC`: UTC with milliseconds, then a counter of four lower-case
hexadecimal digits. Stamps compare correctly as text. They form a hybrid logical clock. For every
new record a client uses

- its current time with counter `0000`, if that is later than every stamp it has seen,
- otherwise the latest stamp it has seen with the counter increased by one (on overflow, one
  millisecond later with counter `0000`).

A wrong clock on one device therefore cannot make its later changes lose against earlier ones it
already knew.

### 2.2 Merging

For each pair (`c`, `k`) the record with the greater (`t`, `d`) wins, as a whole. If both are equal
but the content differs, which no correct client produces, the greater canonical JSON text of `v`
(object keys sorted, no white space) wins. The result does not depend on the order of merging.

### 2.3 Deletions

A deletion is a record with `"v":null` and a new stamp. Clients keep it for **400 days** and may
then forget it. So that forgotten deletions do not come back:

- a client ignores and may delete a sync file that was not updated for 365 days;
- a client that did not sync for 365 days first replaces its store with the merged remote state, and
  keeps only those of its own records that are newer than its last sync.

## 3. Collections

### 3.1 `rule`: request rules

Key `<source> <destination> <type>`, value `"block"`, `"allow"` or `"noop"`. Key and value separated
by a space are a line of uBlock Origin's "My rules".

- `source` and `destination` are `*` or a host in lower-case punycode. A host includes its
  subdomains.
- `type` is `*`, `image`, `inline-script`, `1p-script`, `3p-script`, `3p-frame` or `3p`. A rule with
  a specific destination has type `*`.

For a request from a page on host *S* to host *D*, check in this order and stop at the first match:

1. rules with a destination matching *D*, most specific destination first, type `*`;
2. destination `*`, by type: for third-party scripts `3p-script`, then `3p`; for third-party frames
   and objects `3p-frame`, then `3p`; for other third-party requests `3p`; for first-party scripts
   `1p-script`; then `image` for images and `inline-script` for inline scripts;
3. destination `*`, type `*`.

Within each step the most specific `source` matching *S* wins. *D* is third-party if it lies outside
the registrable domain (public suffix plus one label) of *S*.

Scripts inside of a document from a third-party host *D* count like a file with scripts from *D*: if that would
be blocked, the document runs no scripts.

`block` blocks and `allow` allows the request without consulting filter lists. `noop` only cancels
broader rules; filter lists still apply.

### 3.2 `url-rule`: URL rules

Key `<source> <url prefix> <request type>`, values as above. The request type is `*` or one of uBO's
names (`script`, `image`, `stylesheet`, `sub_frame`, `xmlhttprequest`, `font`, `media`, ...). They
are evaluated before `rule`: most specific source first; for each source the specific type before
`*`; within these the longest matching prefix.

### 3.3 `switch`: per-site settings

Key `<name>: <host>`, value a string. The most specific host wins, `*` is the user's default, and if
there is no record at all the built-in value applies.

| Name | Values (built-in value first) | Origin |
|---|---|---|
| `no-scripting` | `false`, `true` | uBO |
| `no-popups` | `false`, `true` | uBO |
| `no-cosmetic-filtering` | `false`, `true` | uBO |
| `no-remote-fonts` | `false`, `true` | uBO |
| `no-large-media` | `false`, `true` | uBO |
| `no-csp-reports` | `true`, `false` | uBO |
| `no-strict-blocking` | `false`, `true` | uBO |
| `cookies` | `session`, `allow`, `block` | ours |
| `3p-cookies` | `block`, `allow` | ours |
| `storage` | `session`, `allow`, `block` | ours |
| `container` | `none`, or a name of up to 32 characters `a-z 0-9 - _` | ours |
| `allow-http` | `false`, `true` | ours |
| `no-autoplay` | `true`, `false` | ours |
| `dark` | `auto`, `off`, `force`, `css` | ours |
| `zoom` | `100`, or `30` to `300` | ours |
| `desktop-site` | `false`, `true` | ours |
| `camera`, `microphone`, `location`, `protected-media` | `ask`, `allow`, `block` | ours |

`session` means: delete when the last tab showing the site is closed.

A client that cannot enforce a switch must say so where it shows it, and must not remove it.

### 3.4 `trusted`: sites without filtering

Key: a directive from uBO's "Trusted sites" (a host, a URL with optional `*`, or a
`/regular expression/`), value `true`. On matching pages, filter lists, `rule`, `url-rule` and uBO's
switches have no effect. Our own switches still apply.

### 3.5 `list`: filter lists

Key: uBO's list ID (`easylist`, `ublock-filters`, ...) or the URL of a list. Value
`{"on": true}` or `{"on": false}`, optionally with `"title"`. Without a record, uBO's default
selection applies.

### 3.6 `userfilter`: own filters

One record per line, value the text of the line. Keys give the order: a position of 16 hexadecimal
digits, `-`, and a random suffix. Lines are sorted by key. To insert a line, choose a position
between its neighbours.

### 3.7 `setting`

Key: name of the setting. Values and names are defined by the clients; names used by more than one
client are listed here.

| Key | Value |
|---|---|
| `home` | URL opened in new tabs, or empty |
| `search` | Search URL with `%s` for the query |
| `theme` | `light` or `dark`; without a record, as the system |
| `scope` | `host` if buttons change settings for the host alone; without a record, for the registrable domain |
| `safe-browsing` | `false` if addresses must not be compared with Google's lists |
| `sync-upload` | `false` if changes are not uploaded by themselves |
| `sync-hours` | Number of hours after which clients synchronise by themselves, or 0 for never; without a record, 24 |

### 3.8 `bookmark`

Bookmarks and folders form a tree. Each of them is a record of its own.

Key: a random ID, 16 lower-case hexadecimal digits, which never changes. Value: an object.

| Field | Type | Meaning |
|---|---|---|
| `title` | string | Name |
| `url` | string | Address. A record without it is a folder |
| `parent` | string | ID of the folder it is in. Without it, the entry is at the top level |
| `order` | integer | Position among the entries of the same folder, from -(2^53 - 1) to 2^53 - 1. Equal positions are ordered by ID. Without it, 0 |
| `added` | integer | When it was added, in seconds since 1970. Optional |
| other | any | For clients that can do more, for example tags. To be kept whenever the record is changed |

To move an entry, change `parent` and `order`, not the key. New entries should be 2^20 apart, so that
there is room between them; if there is none left, renumber the folder. Deleting a folder means
deleting everything in it as well.

After merging changes of several devices, the records need not form a tree. All clients read them in
the same way, without correcting them, as the missing part may still arrive:

- An entry whose `parent` does not exist or is not a folder is at the top level. So nothing is lost
  if one device deletes a folder while another one puts something into it.
- If folders contain each other in a circle, the one with the smallest ID in the circle is at the
  top level.

There is no folder with a special meaning. If a client needs one, for example for a bookmarks bar, it
stores the ID of that folder in a `setting`.

For exchange with other browsers, clients read and write the "Netscape Bookmark File Format"
(`bookmarks.html`). When importing, folders of the same name in the same place are joined, and
addresses that are already in the same folder are left out.

### 3.9 `toolbar/<form factor>`

One collection per form factor: `toolbar/android-phone`, `toolbar/android-tablet`, `toolbar/desktop`.
Clients only interpret their own.

The Android app uses a single record with the key `bars`, whose value is a text. Each line is a bar:

```
bar     = edge [ "(" option { "," option } ")" ] ":" { " " element }
edge    = "top" | "bottom" | "menu"
option  = "height=" 24..96 | "hide=scroll" | "hide=never"
element = name [ "*" weight ] [ "(" setting { "," setting } ")" ]
setting = "min=" dp | "width=" dp | "prio=" number | gesture "=" name
gesture = "tap" | "long" | "up" | "down" | "left" | "right"
```

`#` starts a comment. The names of elements are listed in `android/DESIGN.md`, section 5.

### 3.10 `device`

Key: ID of a device (see 5.2). Value `{"name": ..., "client": "android"}`, only for the user.

### 3.11 `ext/<client>/<name>`

For data only one client understands, for example `ext/ubo/settings` from the uBO importer.

### 3.12 `only/<kind>/<collection>`

Records of `<collection>` that only devices of one kind use, see 5.5. This occurs only in
synchronised files.

## 4. Text form of rules

`rule`, `url-rule` and `switch` records can be written as lines of text (`key`, space, `value`), in
any order. A first word ending in `:` marks a switch; `://` in the second word marks a URL rule. The
contents of uBO's "My rules" are valid in this form.

## 5. Synchronised files

Devices exchange snapshots (section 1) through a directory that is trusted neither to keep them
secret nor to leave them unchanged. It can be on a WebDAV server, a folder of the device that
something else copies to the others, or a calendar or address book (5.4). The directory contains

| File | Written by | Content |
|---|---|---|
| `vault.json` | the first device; again if the password or key changes | 5.1 |
| `dev-<device>.bin` | only the device with this ID | 5.2 |

Other files are ignored. All binary values in JSON are base64url without padding. All integers in
`.bin` files are little-endian. `HKDF(key, purpose)` is HKDF-SHA256 with the 16-byte vault ID as
salt, `browser-sync 1 <purpose>` as info, and 32 bytes of output.

### 5.1 `vault.json`

```json
{ "format": "browser-vault", "major": 1, "minor": 0,
  "id": "<16 random bytes>", "epoch": 1,
  "kdf": { "name": "argon2id", "m": 131072, "t": 3, "p": 1, "salt": "<16 random bytes>" },
  "key": "<24-byte nonce, then 48 bytes>" }
```

A random 32-byte **master key** protects all data. `key` is this master key, encrypted with
XChaCha20-Poly1305 under `HKDF(Argon2id(password), "wrap")`.

- The password is normalised to Unicode NFC and encoded as UTF-8. `m` is in KiB; the output has 32
  bytes, and the Argon2 version is 1.3.
- Associated data are the other fields, separated by single spaces:
  `<format> <major> <id> <epoch> <kdf name> <m> <t> <p> <salt>`.
- Readers refuse costs outside of `m` = 19456…1048576, `t` = 1…20, `p` = 1…16.
- Without `kdf` and `key`, the vault has no password. Devices then join only by its **key text**
  `browser-vault-key:1:<id>:<epoch>:<master key>`, for example as a QR code. This text is as secret as
  the data itself.

Changing the password only replaces `kdf` and `key`; a copy of the old `vault.json` can still be
opened with the old password. To lock out a lost device or an exposed password, the master key has to
be replaced: `epoch` grows by one, and every device has to join again.

### 5.2 `dev-<device>.bin`

A device ID consists of 8 random bytes, written as 16 lower-case hexadecimal digits.

| Offset | Size | |
|---|---|---|
| 0 | 8 | `brwsync`, then the byte 1 |
| 8 | 16 | vault ID |
| 24 | 4 | epoch |
| 28 | 8 | device ID |
| 36 | 8 | counter, grows with every version of this file |
| 44 | 24 | random nonce |
| 68 | 32 | `HKDF(master key, "commit <epoch> <device>")` |
| 100 | | XChaCha20-Poly1305 ciphertext under `HKDF(master key, "file <epoch> <device>")`, with bytes 0–99 as associated data |

The plaintext consists of a 4-byte length, a snapshot of this length compressed with raw DEFLATE, and
zeros. To hide the exact size, it is padded to the next multiple of 2^(e−s) (“Padmé”), where
L = max(1024, 4 + compressed length), e = ⌊log₂ L⌋ and s = ⌊log₂ e⌋ + 1. Readers refuse snapshots of
more than 64 MiB.

The header line of the snapshot has the additional field `written`, a time stamp.

### 5.3 Rules for devices

- To join, a device looks for `vault.json` itself, and not only in the listing, which some servers
  update late. It creates a new vault only if there is none, and then reads it again.
- A device writes only its own file. It contains everything the device knows, including what it got
  from others, except for collections that start with `local/` and what it does not share (5.5).
- To find out what has changed, devices compare ETags, or modification times and sizes. Many servers
  derive these from seconds and sizes, and many files have the same size because of the padding. A
  device therefore waits at least 3 seconds between two versions of its file.
- A device that has left the vault and joins again continues with the counter of its old file.
- A file whose counter is lower than one seen before is an old version, and is refused.
- A file that cannot be read is reported and skipped; the others are still merged.
- If the snapshot in any file has a newer major version, the device stops writing.
- A device writes its file at least every 30 days. After 365 days without an update, others delete the
  file, after having written their own, and ignore it if it comes back. This is shorter than the time
  for which deletions are remembered (2.3), so an abandoned device cannot bring back deleted records.

- If `vault.json` has another ID or epoch than before, the device stops and asks the user for the
  password.

A malicious server can withhold files or updates of a device, and it sees when each device writes, from
which address, and roughly how much. It cannot read or change anything, or pass off old data as new to
a device that has seen the newer data.

`core/testdata/vault.json` is a test vector.

### 5.4 Calendars and address books

Servers with CalDAV or CardDAV, but without storage for files, can hold the directory as a calendar
or an address book that is used for nothing else. Clients find it in this order:

1. The address that the user has entered, if it is a calendar or address book itself.
2. One of the user whose last path segment is `browser-sync` (calendar) or `browser-sync-contacts`
   (address book), or whose name is `browser-sync`. The user's calendars and address books are found
   as in RFC 6764, 4791 and 6352: `current-user-principal` at the given address, `/.well-known/caldav`
   or `/.well-known/carddav`, or `/`; then `calendar-home-set` or `addressbook-home-set`.
3. One that contains `vault.json`.
4. A new one with the path segment and name from 2, made with `MKCALENDAR` or extended `MKCOL`.

A file with the name *N* is an entry *N*`.ics` or *N*`.vcf` with *N* as `UID`: an all-day `VEVENT` on
2000-01-01, or a `VTODO` if the calendar refuses events; or a vCard 3.0. Its `DESCRIPTION` or `NOTE`
is

```
browser-sync.1.<number of parts>.<version>.<data>
```

with the content as base64url without padding. As many servers limit the size of entries, each holds
at most 45,000 bytes of the file. `version` consists of 16 random hexadecimal digits, new each time
the file is written. Further parts are entries with the names *N*`-<version>-1`, *N*`-<version>-2` and
so on, and the same number and version in their text. They are written before the entry *N*, which
refers to them, and those of older versions are deleted after it.

Servers may write entries anew. Readers therefore accept folded and unfolded lines, parameters and
groups of the property, other properties in any order, and white space in the text, and writers read
what they have written and report an error if it has changed.

### 5.5 What is shared with whom

For each group of records the user chooses, separately on each device, whether it is shared with
**all** devices, only with those of the same **kind**, or **not** at all. Kinds are names like
`android-phone` and `android-tablet`; a device keeps its kind forever.

| Group | Records | If the user has not chosen |
|---|---|---|
| `bookmarks` | `bookmark` | all |
| `sites` | `rule`, `url-rule`, `trusted`, and `switch` except for those of `view` | all |
| `filters` | `list`, `userfilter` | all |
| `settings` | `setting` | all |
| `view` | the switches `zoom` and `desktop-site` | kind |
| `toolbars` | `toolbar/<form factor>` | kind |

Everything else, such as `device`, is always shared with all.

- In files, records that are shared with the same kind are in `only/<kind>/<collection>` instead of
  `<collection>`. Toolbars keep their name, as they already have a collection for each kind.
- A device uses the records of a file that are in the collection into which it would write them
  itself. All others it keeps without using them, and passes them on unchanged in its own file.
- If the user changes the choice for a group, what was shared so far stays in the files for the
  others, as far as it had been uploaded. What the files contain for the new choice is merged into
  the device's own records (2.2).

The choices are not shared. The reference implementation stores them in `local/sharing`, and what it
keeps for others in `local/others/<collection>`.

## 6. Bookmarks as text

The desktop browser also keeps the bookmarks in a text file, for people and for simple programs:

```
# A comment
https://example.org/ A title

[News]
[News/Science]
https://science.example/ Another one
```

UTF-8, one entry per line. Spaces at the beginning and end of lines do not count, nor do empty lines.

- A line that begins with `#` is a comment.
- `[…]` begins a folder, given by the names from the top down, separated by `/`. In a name, `\/` stands for
  `/` and `\\` for `\`. Folders in between exist even if they have no line of their own. If a folder
  appears twice, its entries are joined.
- Everything else is an address, and after the first white space the title, which can be missing. White
  space in the address is written as `%20`.
- Entries before the first folder are at the top level. The order of the lines is the order of the entries.
  Folders follow after the entries of the folder they are in.

Whoever reads the file reports lines with mistakes and then changes nothing at all. The file contains no
keys of records. A client that has both therefore compares the file with what it has written last, and
assigns every line to the record that fits best: same address, title and folder, then same address, then same
title in the same folder. So moving or renaming an entry changes its record, and does not make a new one.
