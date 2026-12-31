# Data format

Version 1.0. This document is normative: any client (Android, desktop, scripts) can be written from
it without looking at the Android app. The reference implementation is `core/browser-core`, and
`core/testdata/` holds test vectors.

## 1. Snapshot

A snapshot is a UTF-8 text file with `\n` line ends. The first line is a header, every other
non-empty line is one record, both as a JSON object. The same format is used for

- the store a client keeps on disk,
- exports, backups and imports (suggested file name `*.records.jsonl`),
- the plaintext of an encrypted sync file.

```
{"format":"browser-records","major":1,"minor":0}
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
- In ordered collections (3.6, 3.8) the keys of the file only give the order. The client skips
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

### 3.8 `bookmark`

Key: a position as in 3.6. Value `{"url": ..., "title": ..., "folder": ...}`, `folder` optional.

### 3.9 `toolbar/<form factor>`

One collection per form factor: `toolbar/android-phone`, `toolbar/android-tablet`, `toolbar/desktop`.
Clients only interpret their own.

### 3.10 `ext/<client>/<name>`

For data only one client understands, for example `ext/ubo/settings` from the uBO importer.

## 4. Text form of rules

`rule`, `url-rule` and `switch` records can be written as lines of text (`key`, space, `value`), in
any order. A first word ending in `:` marks a switch; `://` in the second word marks a URL rule. The
contents of uBO's "My rules" are valid in this form.
