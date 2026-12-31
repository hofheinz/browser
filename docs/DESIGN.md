# Design

Status: agreed. Priorities, in order: secure, configurable, minimal.

## 0. Decisions

| Question | Decision |
|---|---|
| Engine | Android WebView, limitations accepted |
| Android version | 13 (API 33) and newer, phones and tablets |
| Built-in defaults | JavaScript on, filter lists on, third-party cookies blocked, first-party cookies and web storage deleted when the last tab of a site closes. Every default can be changed by the user |
| First sync backend | WebDAV |
| License | GPL-3.0 (uBO's scriptlets are GPL-3.0) |
| Distribution | Signed APK. To be revisited once the rules for apps from outside the Play Store are final |

WebView is updated through the Play Store independently of the Android version. On a device *without*
the Play Store, WebView usually only changes with updates of the ROM itself, so there the promise of
automatic engine updates is only as good as the ROM.

## 1. Engine

| Option | Who updates it | Can enforce (b) | Main problem |
|---|---|---|---|
| **Android WebView** | Play Store / OS, independent of our app | Mostly, see section 2 | One renderer process per profile, no site isolation, no storage partitioning |
| GeckoView | **Us**: it ships inside the APK, so every Firefox security release needs a new build from us | Best: can run the real uBlock Origin extension | Fails (a), large APK |
| Custom Tabs | The user's default browser | No: no access to requests, cookies or scripts | Fails (b), (d), (e) |
| Chromium fork | Us | Yes | Fails (a), far from minimal |

**Proposal: WebView.** It is the only option that satisfies (a) literally. GeckoView is the
serious alternative: it would trade "security updates arrive without us" for "real uBO". An
abandoned or late GeckoView app is an unpatched browser; an abandoned WebView app still has a
patched engine.

What we give up, stated plainly: Chromium's own WebView security notes say there is generally one
renderer per profile, little process-level site isolation, and no third-party storage or network
partitioning. A renderer exploit on one site could therefore reach other sites in the same profile.
Mitigations:

- **Containers.** Any site can be assigned to a named container, which is a separate WebView
  *profile*: its own cookie jar, its own storage, its own renderer process. Intended for banking,
  mail, and similar.
- JavaScript and third-party script blocking reduce exposure in the first place.
- The app checks the installed WebView version at startup and warns if it is outdated or was
  downgraded.
- A **self-test page** (Settings -> Diagnostics) runs every enforcement mechanism against a local
  test page. The engine changes underneath us, so a regression must be visible, not silent.

## 2. How each control is enforced

| Control | Mechanism | Strength |
|---|---|---|
| JavaScript off | `setJavaScriptEnabled(false)`, applied before the navigation leaves | Engine |
| External / inline scripts off | Content-Security-Policy added at document start, plus request blocking | Engine |
| Third-party cookies off | `setAcceptThirdPartyCookies(false)` per tab. Partitioned (CHIPS) cookies remain possible | Engine |
| All cookies off | Tab runs in a separate profile whose cookie jar refuses everything | Engine |
| Web storage off | `localStorage`: engine setting. `sessionStorage`, IndexedDB, Cache API, OPFS: script shim at document start, with workers blocked by CSP | Engine + script |
| Session-only cookies/storage | Deleted when the last tab of that site closes | App |
| Network filters | `shouldInterceptRequest`, in WebView and service workers | App, with the gaps below |
| Cosmetic filters, scriptlets | Injected style sheet and document-start scripts | Script |

### What has been checked so far

| Claim | How | Result |
|---|---|---|
| CSP added at document start blocks external, inline and event-handler scripts | Run in desktop Chromium 159 | Works. The browser still *downloads* blocked files, so request blocking is needed too |
| The storage shim cannot be bypassed through iframes, `srcdoc` or borrowed prototypes | Same | Held for all five routes tried in the page itself. Workers do bypass it, until CSP blocks them |
| Redirect targets are not reported; WebSockets are not reported; one renderer per profile; no storage partitioning | Read in Chromium's WebView source (main branch) | Confirmed |
| Per-site deletion, profiles, isolated script worlds, cookie attributes | Read in androidx.webkit 1.18 source | APIs exist |
| All of the above **on a real Android WebView** | Emulator in the cloud container | **Not done.** WebView aborts at startup there, because the container has no hardware virtualisation |

The last row is why step 1 in section 8 comes first.

### Known gaps compared to uBO on Firefox

1. **Redirects.** WebView does not call us again for the target of an HTTP redirect of a
   subresource. A first-party URL that redirects to a tracker gets through.
2. **Resource types are not reported.** We infer them from the `Accept` header and the URL. Images,
   style sheets and documents are recognisable; script, XHR, font and media are ambiguous and need
   heuristics. Script blocking does not rely on this, because CSP enforces it.
3. **WebSockets** are not visible to us. Only CSP can restrict them.
4. **No CNAME uncloaking and no response-body (HTML) filtering.**
5. **POST navigations** do not trigger the usual navigation callback. If a POST crosses into a site
   that needs a different profile (cookies off, or a container), we stop and ask instead of
   silently continuing under the wrong policy. Sites sharing a profile are unaffected, so ordinary
   SAML logins keep working.

### Filter engine

[`adblock-rust`](https://github.com/brave/adblock-rust), Brave's engine (MPL-2.0): understands uBO
and EasyList syntax, cosmetic filters, scriptlets and redirects, and is memory-safe. Called through
a small JNI layer.

Default lists are uBO's own defaults: uBlock filters (Ads, Badware risks, Privacy, Unbreak, Quick
fixes), EasyList, EasyPrivacy, the Online Malicious URL Blocklist, and Peter Lowe's list. Regional,
annoyance and custom-URL lists are optional.

Updates run in the background at each list's stated interval, over HTTPS with conditional requests.
A new list is compiled off to the side and swapped in only if it parses and has a plausible size;
otherwise the last good one stays. Powerful "trusted" scriptlets are accepted only from uBO's own
lists.

A **per-tab request log** shows what was blocked, by which rule from which list, with one tap to
create an exception. Without it, broken sites cannot be repaired.

## 3. Data model

This is the part that must outlive the Android app, so it is platform-neutral by construction.

### 3.1 Rules: a strict superset of uBO's rule text

uBO has two kinds of site rules. We adopt both, with identical syntax and identical precedence:

```
# request rules:  <source> <destination> <type> <action>
*            *              3p-frame       block
news.example cdn.example    *              noop
bank.example *              3p-script      block

# site switches:  <name>: <host> <value>
no-scripting:  tracker.example  true
no-popups:     *                true
```

Our additions use the switch form, with names uBO does not use:

```
cookies:      *             session     # allow | session | block
cookies:      wiki.example  allow
3p-cookies:   *             block
storage:      *             session     # allow | session | block
container:    bank.example  banking
dark:         *             auto        # off | auto | force | css
desktop-site: wiki.example  true
zoom:         docs.example  120
```

Consequences:

- The contents of uBO's "My rules" pane are valid input for our editor, unchanged.
- Toolbar toggles, the per-site sheet and the text editor are three views of the same rules.
- A desktop browser can evaluate the same rules. If it bundles real uBO, our rules can be exported
  back to it.
- A rule a client cannot enforce is **kept and marked "not enforced on this device"**, never
  dropped. (Example: `no-large-media` on Android.)

Host rules apply to subdomains, and the most specific host wins, as in uBO.

### 3.2 Records

Everything that syncs is a flat set of records:

```json
{"c": "rule", "k": "bank.example * 3p-script", "v": "block",
 "t": "2026-12-31T18:00:00.000Z-0003", "d": "device-id"}
```

`c` collection, `k` key, `v` value (any JSON; `null` means deleted), `t` hybrid logical clock,
`d` the device that wrote it. Merge rule: for each `(c, k)`, the highest `(t, d)` wins.

| Collection | Content | Shared with desktop |
|---|---|---|
| `rule`, `switch`, `url-rule` | Section 3.1, and uBO's URL rules | yes |
| `trusted` | Sites with filtering switched off (uBO "trusted sites") | yes |
| `list` | Filter list selection, by uBO list ID or URL | yes |
| `userfilter` | Own static filters | yes |
| `bookmark`, `setting` | Bookmarks, general settings | yes |
| `toolbar/android-phone`, `toolbar/android-tablet`, `toolbar/desktop`, ... | Layouts, one per form factor | separate per form factor |
| `cookie` | Opt-in per site, all attributes including partition key | yes |
| `ext/<client>/...` | Anything only one client understands | preserved |

Extensibility rules every client must follow:

1. Unknown collections, keys and fields are preserved and written back unchanged.
2. A higher minor version is read normally. A higher **major** version makes older clients
   read-only, so they cannot damage newer data.
3. The format is specified in `docs/FORMAT.md` with a JSON schema and test vectors, not defined by
   the Android code.

Rule evaluation, merging, encryption and filtering live in one Rust library (`core/`) without
Android dependencies. The Android app is a client of it; a desktop browser would be another.

### 3.3 Importing uBO backups

`tools/ubo_import.py` (desktop, Python 3, standard library only) reads the file from uBO's *Back up
to file* and writes a plain `import.json` of records, which the Android app opens through the file
picker with a preview and a choice of merge or replace.

| uBO backup field | Becomes |
|---|---|
| `dynamicFilteringString` | `rule`, unchanged |
| `hostnameSwitchesString` | `switch`, unchanged |
| `urlFilteringString` | `url-rule`, unchanged |
| `whitelist` | `trusted` |
| `userFilters` | `userfilter`, one record per line, order preserved |
| `selectedFilterLists` | `list`. uBO's list IDs are kept; URLs are kept as they are |
| `userSettings`, `hiddenSettings` | Mapped where an equivalent exists, otherwise kept under `ext/ubo/` |

The script reports what it mapped, what it only preserved, and what it could not read. Once sync
exists it can also write into the encrypted store directly, which doubles as an independent second
implementation of the format.

uBO does not manage cookies or web storage, so its backups contain **no per-site cookie or storage
choices**. Those would come from the desktop browser's own permission database, as a separate,
later importer.

## 4. Settings editor (c) and storage manager (d)

- **Per-site sheet** (long-press any policy button): all effective values for the current site,
  each showing where it comes from (default, parent domain, this site), with a reset.
- **Site list**: searchable table of every site with its own rules.
- **Text editor**: the same rules as text, with validation, import and export.

**Storage manager**: list of sites with cookie count and storage presence; delete everything for a
site, delete single cookies, "delete all except protected sites". Deletion uses WebView's per-site
call, which covers cookies, cache and all script-visible storage. It works on whole registrable
domains, so `a.example.com` and `b.example.com` are cleared together.

WebView has no API to *enumerate* cookies. The app keeps a local (never synced) index of contacted
hosts and queries the cookie jar for each. A cookie on an unusual path may therefore be missing
from the list, although site deletion still removes it.

## 5. Toolbars (e)

Any number of bars, each at the top or bottom edge, each an ordered row of elements. Alignment uses
one rule instead of left/center/right zones:

- Every element is either **fixed** (natural or set width) or **flexible** (a weight and a minimum).
- Flexible elements share what remains, in proportion to their weights.
- **Spacers** are ordinary elements, fixed or flexible. One flexible spacer pushes everything after
  it to the right edge; one on each side centers a group.
- If the minimums do not fit, elements move to the overflow menu, lowest priority first.

```
bottom:  back forward  url*1(min=120)  tabs  js cookies  menu
top:     js 3p-scripts cookies 3p-cookies storage  spacer*1  dark blocked-count

+--------------------------------------------------+
| [JS][3S][Ck][3C][St]                  [Dk][ 12 ] |
|                                                  |
|                    web page                      |
|                                                  |
| [<][>][ example.com                 ][2/4][JS][:]|
+--------------------------------------------------+
```

Per bar: edge, height, and visibility (always, hide on scroll, only on swipe from the edge).
Per element: width rule, priority, and actions for tap, long-press and swipe. Separate layouts for
portrait and landscape are optional.

**Editing** happens on the real bars: drag to reorder, drag from a palette to add, tap for width and
actions. The same layout is editable as text, as above.

Policy buttons show the effective state (allowed, partial, blocked) and a dot if it differs from the
default. Tap toggles for this site, saves and reloads. Long-press offers: this tab only, always for
this site, reset, open the per-site sheet.

**Elements**

- Navigation: back, forward, reload/stop, home, page top, page bottom
- Tabs: previous, next, close, new, new private, "2/4" (tap for the tab list), reopen closed
- URL bar, page title, loading progress
- Site policy: JavaScript, external scripts, inline scripts, cookies, third-party cookies, web
  storage, filtering on/off with blocked count, third-party frames, images, web fonts, pop-ups,
  autoplay, container
- View: dark mode, text zoom, desktop site, reader view, full screen
- Tools: find in page, share, copy URL, open in another app, bookmarks, downloads, request log,
  element picker ("block this"), clear this site's data, sync now, settings, overflow menu
- Spacer, separator

One security rule overrides the configuration: if no visible bar shows the address, a small label
with the site's domain appears whenever the domain changes. Otherwise a layout without URL bar
would make phishing trivial.

**Dark mode** is a four-way setting, global and per site: off; auto (tell sites we prefer dark);
force (the engine's algorithmic darkening); CSS inversion as a fallback.

## 6. Sync (f)

### 6.1 Layout and merging

Each device writes exactly **one file of its own**, containing its merged view of all records, and
only reads the others. There are no write conflicts and no locks, so any storage that can list, get,
put and delete works as a backend:

```
vault.json          format version, KDF parameters, wrapped master key
dev-<id>.bin        encrypted records of one device
```

A change is uploaded about 30 seconds after it is made, or when the app goes to the background.
Checking for changes happens at startup, but at most once per interval (default 15 minutes), and on
demand. Starting and quitting often therefore costs nothing extra.

### 6.2 Encryption

- Password -> Argon2id -> key-encryption key, which wraps a random 256-bit master key. Changing the
  password does not re-encrypt data.
- Records: XChaCha20-Poly1305 with random nonces, separate keys per purpose via HKDF, and an
  explicit key commitment. Associated data: format version, vault ID, device ID, counter.
- File sizes are padded. Devices remember the highest counter seen per device, so replay of an old
  file is detected and reported.
- A new device joins by password or by scanning a QR code from an existing one. In QR-only mode no
  password-derived key exists, so there is nothing for the server to guess offline.
- Removing a device rotates the master key.

The server still learns the number of devices, update times and approximate sizes, and can withhold
updates.

### 6.3 Backends

| Backend | Cost of "anything new?" | Credential stored on the phone | Assessment |
|---|---|---|---|
| **WebDAV** (Nextcloud and similar) | 1 request | Usually a revocable app password | First choice |
| **Local folder** (synced by Syncthing, Nextcloud app, ...) | None | None | Cheap, no network code, second |
| **CalDAV** (mail providers without file storage) | 1 request | **Full mail password** | Third. Reuses the WebDAV code; data sits in calendar entries of a dedicated calendar |
| **IMAP folder** (any mail provider) | 1 login, about 4 commands | **Full mail password** | Possible, last |

On IMAP: load is not the problem. With the interval above it means at most four short logins per
hour, less than an ordinary mail client. IDLE is only useful while the browser is open, and optional.
The disadvantages are different: the folder cannot truly be hidden (only unsubscribed, which most
clients respect), other clients can modify it, and above all the browser must store a credential that
opens the whole mailbox, and with it password resets for other accounts.

CalDAV gives the same reach on such providers with a single stateless request instead of a session.
It has the same credential problem. The clean solution for either is a separate mail account used only for
sync. Not yet verified: size limits for calendar entries at individual providers.

Cookie sync is opt-in per site and off by default: it copies logins between devices, and sites that
rotate session tokens may log one device out. Web storage sync is **not** planned: WebView can only
read it while a page of that site is open, so it could never be complete.

## 7. Further security decisions

- HTTPS first; plain HTTP needs a per-site exception. No mixed content. Certificate errors cannot be
  clicked through casually.
- No JavaScript bridge objects exposed to pages; file and content URLs disabled.
- Camera, microphone, location: ask every time, unless allowed for the site.
- Links into other apps always ask.
- WebView announces the embedding app's package name to every website (`X-Requested-With`). We
  override it if the engine lets us (untested; the source suggests a custom header takes precedence).
- Safe Browsing is configurable. It sends hash prefixes to Google.
- Android backup disabled; sync credentials wrapped by the hardware keystore.
- Few dependencies, all pinned and checksum-verified; reproducible signed release builds.

## 8. Structure and order of work

```
core/     Rust: rules, filter engine, records, merge, encryption (no Android code)
app/      Kotlin: UI, WebView enforcement, sync transports
tools/    ubo_import.py, format checker
docs/     DESIGN.md, FORMAT.md
```

Plain Android views, one activity, no UI framework.

1. **Enforcement test bench.** Every row of section 2 as an automated test on a real WebView. This
   becomes the Diagnostics page.
2. **Usable browser.** Tabs, default toolbar, rules, per-site sheet, text editor, `FORMAT.md` and
   `ubo_import.py`.
3. **Filtering.** Lists, updates, network and cosmetic filters, scriptlets, request log.
4. **Toolbar editor, storage manager, dark mode, containers.**
5. **Sync.** Encryption, WebDAV, local folder, then CalDAV or IMAP.
6. **Releases.** Signing, reproducible builds, update path.
