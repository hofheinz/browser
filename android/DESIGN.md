# Browser for Android: design

This is about the app and the shared core. For Linux, see [desktop/DESIGN.md](../desktop/DESIGN.md).

Status: agreed and mostly built; section 9 lists what is missing. Priorities, in order: secure,
configurable, minimal.

## 0. Decisions

| Question | Decision |
|---|---|
| Engine | Android WebView, limitations accepted |
| Android version | 13 (API 33) and newer, phones and tablets |
| Built-in defaults | JavaScript on, filter lists on, third-party cookies blocked, first-party cookies and web storage deleted when the last tab of a site closes. Every default can be changed by the user |
| Sync backends | WebDAV, CalDAV, CardDAV, folder on the device |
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
- The start page warns if the installed WebView lacks something the app needs, has not been updated
  for 100 days, or is older than one seen before.
- A **self-test** opens pages from a small server on the device and checks that the protections
  work. It runs by itself once after every update of WebView, and on demand in Settings ->
  Diagnostics. The engine changes underneath us, so a regression must be visible, not silent.

## 2. How each control is enforced

### 2.1 Two building blocks

**A tab is a chain of WebViews.** Some settings belong to a WebView as a whole and cannot be changed
safely while it loads a page: JavaScript, the profile (cookie jar), third-party cookies, storage,
dark mode, the user agent. So each WebView is created for one combination of these. If a page needs
another combination, the navigation is cancelled before anything is sent, and the page is loaded in
a new WebView behind the current one. Back and forward work across them. Most sites share one
combination, so usually there is only one.

**One script at the start of every document.** Scripts registered while a page is already loading
turned out to be unreliable, so there is a single fixed script, `page.js`. It runs in every frame
before any script of the page, asks the app synchronously what applies to this frame, and removes
all traces of itself. It adds Content-Security-Policies, denies storage, runs scriptlets, and hides
elements.

Ordinary pages never see the object it uses to ask. But this is no barrier: a page can prepare the
window of an empty frame before `page.js` runs there, and use the object itself. Therefore the app
believes nothing it is told this way. Its name is the same everywhere, as sites could otherwise
recognise a tab by it. What the
address bar shows, and which rules apply to requests, depends only on what WebView itself reports.
What a page could find out like this is which rules and filters would apply to another site.

### 2.2 Controls

| Control | Mechanism | Strength |
|---|---|---|
| JavaScript off | Setting of the WebView | Engine |
| External / inline scripts, frames, images, fonts off | Content-Security-Policy added by `page.js`, plus request blocking | Engine |
| Third-party cookies off | Setting of the WebView. Partitioned (CHIPS) cookies remain possible | Engine |
| Third-party storage off | `page.js`, in frames of other sites, together with third-party cookies. Their workers start with a script that removes storage; CSP forbids others | Script |
| All cookies off | Separate profile whose cookie jar refuses everything | Engine |
| Web storage off | `localStorage`: setting of the WebView. `sessionStorage`, IndexedDB, Cache API, OPFS: `page.js`, with workers blocked by CSP | Engine + script |
| Pop-ups off | No new window is created, not even after a tap | Engine |
| Session-only cookies/storage | Deleted when the last tab of the site closes, and at the next start in case the app was killed | App |
| Private tabs | Separate profile, deleted afterwards | Engine |
| Network filters | `shouldInterceptRequest`, for pages and service workers | App, with the gaps below |
| Cosmetic filters, scriptlets | `page.js` | Script |

### 2.3 Measured

Every push runs about 60 tests in real WebViews on Android 13 with WebView 109, as it came with the
system, and on Android 17 with WebView 149. Findings that shaped the design:

| Finding | Consequence |
|---|---|
| A document-start script registered during a navigation may miss that page | One fixed script |
| `shouldOverrideUrlLoading` is called for links, redirects and the first page of popups, but not for POST | See gap 5 |
| Storage in frames of other sites is **not** partitioned | Denied unless third-party cookies are allowed |
| A profile cannot be deleted while one of its WebViews exists | Private profiles are deleted later, or at the next start |
| WebView 109 has no profiles, no deletion per site, and no way to change `X-Requested-With` | The app starts, but refuses pages whose settings it cannot enforce, and asks for an update |
| `X-Requested-With` can be emptied, not removed | It no longer names the app |

### 2.4 Known gaps compared to uBO on Firefox

1. **Redirects.** WebView does not call us again for the target of an HTTP redirect of a
   subresource. A first-party URL that redirects to a tracker gets through. For pages, redirects are
   checked, but cookies set by the redirecting address are stored according to the settings of the
   page it was requested for.
2. **Resource types are not reported.** They are inferred from the `Accept` header and the URL. If
   several types are possible, a rule for only some of them counts if it is for the likely one.
   Rules for scripts, frames, images and fonts do not rely on this, because CSP enforces them. A
   filter counts if it is for any of them, with one exception: `*$ping,third-party`, which is part of
   the default lists. Beacons (`navigator.sendBeacon`) look exactly like other requests with content,
   and blocking all of those would break video players, payments and much else. So beacons to other
   sites are only blocked if a filter knows the address; pings of links are recognised.
3. **WebSockets** are not visible to us. Only CSP can restrict them.
4. **No CNAME uncloaking and no response-body (HTML) filtering.**
5. **Forms (POST)** are not announced. If one leads to a site that needs another combination of
   settings, the page is stopped and an explanation shown, as the data cannot be sent again from
   another WebView. Logins across sites with the same combination, which is the normal case, are
   not affected.
6. **A page in a new WebView** is requested without referrer and as if the user had typed the
   address, so `SameSite=Strict` cookies are sent although the link came from another site.
7. **Empty frames** in the moment of their creation. `page.js` covers access through
   `contentWindow` and `contentDocument`, but `window[0]` may reach a new empty frame before it ran
   there. So a frame made to evade this app can use its storage. `localStorage` is still denied then
   where storage is off, as that is a setting of the WebView.
8. **Without JavaScript**, `page.js` does not run either. So elements are not hidden, and colours
   cannot be inverted (`dark: css`). Requests are filtered as usual.
9. **Data can only be deleted for a whole registrable domain**, not for a single host.
10. **On a WebView as old as 109**, scripts of a page reached through a redirect may run although
    rules block external or inline scripts. JavaScript as a whole is off reliably.
11. **Service workers identify the browser as a WebView.** WebView offers no way to set the user
    agent for their requests. So sites that use service workers can tell this app from Chrome.
12. **No passkeys**, and downloads that are the answer to a form are requested again as GET.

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

A **per-tab request log** shows what was requested and what was blocked, by which rule or by which
filter from which list, and leads to an exception. Without it, broken sites cannot be repaired.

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

There is one difference. If the scripts of a host are blocked on a page, for example by `* * 3p-script block`, a
frame of this host does not run those either that are written inside of it. In uBO, the rule is only about
files, and a frame can do everything a script can if it brings its scripts along. Whoever blocks scripts of
other sites hardly expects that. A rule that allows the host (`news.example player.example * noop`) is for
both. It is done with a policy for the frame, like that for `no-scripting`.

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
| `bookmark` | Bookmarks and folders, one record each | yes |
| `setting` | General settings | yes |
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
to file* and writes a plain file of records, which the Android app opens through the file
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

- **Page of a site** (long press on any policy button): all effective values for the current site,
  each showing where it comes from (default, parent domain, this site), with a reset. The same page
  shows and changes the defaults.
- **List of sites**: every site with its own rules.
- **Text editor**: the same rules as text, with validation. Settings can be exported to a file and
  imported, including those converted from a uBO backup.

**Storage manager**: list of sites with their cookies; delete everything for a site, single cookies,
or everything except for sites whose data is kept. Deletion uses WebView's per-site call, which
covers cookies, cache and all script-visible storage. It works on whole registrable domains, so
`a.example.com` and `b.example.com` are cleared together.

WebView has no API to *enumerate* cookies. The app keeps a local (never synced) index of contacted
hosts and queries the cookie jar for each. A cookie on an unusual path may therefore be missing
from the list, although site deletion still removes it.

**Bookmarks** are in folders of any depth, in an order of one's own. They can be edited, dragged to
another place or into a folder, sorted, searched, and exchanged with other browsers as an HTML file.
Each entry is a record with an ID that never changes. If one device moves a bookmark while another
one renames a different one, both changes survive; if both change the same one, the later change
wins. The logic that keeps this a tree whatever is merged is in the core, for other clients to use.

## 5. Toolbars (e)

Any number of bars, each at the top or bottom edge, each an ordered row of elements. Alignment uses
one rule instead of left/center/right zones:

- Every element is either **fixed** (natural or set width) or **flexible** (a weight and a minimum).
- Flexible elements share what remains, in proportion to their weights.
- **Spacers** are ordinary elements, fixed or flexible. One flexible spacer pushes everything after
  it to the right edge; one on each side centers a group.
- If the minimums do not fit, elements move to the menu, lowest priority first.

As text, each bar is a line:

```
top(hide=scroll,height=40): js 3p-js cookies 3p-cookies storage spacer*1 dark
bottom: back forward url*1(min=120,left=tab-next,right=tab-prev) tabs menu(prio=9,long=settings)
menu: reload share find settings
```

Bars can disappear while the page is scrolled down. Any element can get the action of any other for
`tap`, `long` (long press), `up`, `down`, `left` and `right` (swipes). Phones and tablets have
separate layouts. In the editor, elements are dragged to their place; it
offers the other choices with buttons, or the text itself.

Policy buttons show the effective state and a dot if it differs from the default. Tap toggles for
this site, saves and reloads. Long press offers all values, whether they apply to the host, the
domain, everywhere, or only until the app ends, and leads to the page of the site.

**Elements**

| | |
|---|---|
| Navigation | `back` `forward` `reload` (also stops) `home` `top` `bottom` |
| Tabs | `tabs` ("2/4", opens the list) `tab-prev` `tab-next` `tab-close` `tab-new` `tab-private` `tab-reopen` |
| Address | `url` |
| Policy | `js` `inline-js` `1p-js` `3p-js` `3p-frames` `3p` `images` `fonts` `cookies` `3p-cookies` `storage` `filters` `cosmetic` `popups` `autoplay` `http` `container` `camera` `microphone` `location` `protected-media` |
| View | `dark` `zoom` `desktop` `fullscreen` |
| Tools | `find` `share` `copy-url` `open-in` `bookmark` `bookmarks` `downloads` `log` `site` `clear-site` `storage-manager` `sync` `settings` `menu` |
| Layout | `spacer` `separator` |

Two security rules override the configuration. If no visible bar shows the address, a label with
the site's host appears whenever it changes; otherwise a layout without address would make phishing
trivial. And if a layout has neither menu nor settings, a menu button is added.

**Dark mode** is a four-way setting, global and per site: off; auto (tell sites whether the app is
dark); force (the engine's algorithmic darkening); inverted colours as a fallback.

## 6. Sync (f)

### 6.1 Layout and merging

Each device writes exactly **one file of its own**, containing its merged view of all records, and
only reads the others. There are no write conflicts and no locks, so any storage that can list, get,
put and delete works as a backend:

```
vault.json          format version, KDF parameters, wrapped master key
dev-<id>.bin        encrypted records of one device
```

Each synchronisation both fetches and uploads, and takes one request if there is nothing new. It
happens

- after changes: when the app is left, or two minutes after the last one. Changes of what is not
  synchronised do not count. Can be turned off.
- if the last time is more than a day ago: when the app is opened, or a few hours later in the
  background. The time can be changed, or this can be turned off.
- with a button or an entry of the menu.

After an error, nothing happens by itself for 15 minutes, because servers may lock accounts after too
many attempts with a wrong password.

Synchronisation is tested with several simulated devices against real servers: WsgiDAV for WebDAV,
Radicale (and by hand SabreDAV) for CalDAV and CardDAV.

### 6.2 Encryption

- Password -> Argon2id -> key-encryption key, which wraps a random 256-bit master key. Changing the
  password does not re-encrypt data.
- Records: XChaCha20-Poly1305 with random nonces, separate keys per purpose via HKDF, and an
  explicit key commitment. Associated data: format version, vault ID, device ID, counter.
- File sizes are padded. Devices remember the highest counter seen per device, so replay of an old
  file is detected and reported.
- A new device joins by password. The format also allows vaults without password, whose key would be
  passed on by QR code, so that there is nothing for the server to guess offline.

The server still learns the number of devices, update times and approximate sizes, and can withhold
updates.

### 6.3 Backends

| Backend | Cost of "anything new?" | Credential stored on the device | |
|---|---|---|---|
| **WebDAV** (Nextcloud and similar) | 1 request | Usually a revocable app password | First choice |
| **Folder on the device** (copied by another app) | None | None | No network at all |
| **CalDAV**, **CardDAV** (mail providers without file storage) | 1 request | **Full mail password** | Entries of a calendar or address book that is made only for this |
| **IMAP folder** (any mail provider) | 1 login, about 4 commands | **Full mail password** | Not built |

All of them are the same few operations on a directory (`storage.rs`); calendars and address books are
WebDAV with other content (`calendar.rs`, format in FORMAT.md, 5.4). Folders are chosen with
Android's own dialog, so the app needs no permission for files, and folders of other apps that offer
documents work as well.

With a mail provider, the browser has to store a credential that opens the whole mailbox, and with it
password resets for other accounts. Therefore use a password for apps if the provider has them, or a
separate account used only for sync. IMAP has the same problem, needs a session instead of single
requests, and its folder could not be hidden from mail programs, so CalDAV and CardDAV were built
instead.

**Setting up.** Servers differ in how they answer, so the app assumes as little as possible: it first
looks whether the folder is there, creates only what is missing (also folders above), looks for the
vault itself and not only in the listing, and falls back to unconditional requests if a server does
not know conditions. An account is saved before it is tried, and can be corrected afterwards. The
password for encryption is entered once and can be shown instead of being entered twice; once
connected, only the key is kept. If something does not work, the app shows all requests with the
status of the answers.

**Choice.** The user chooses for bookmarks, rules of sites, filters, settings, view of sites and
toolbars whether they are shared with all devices, only with phones or tablets, or not at all
(FORMAT.md, 5.5).

Cookie sync is opt-in per site and off by default: it copies logins between devices, and sites that
rotate session tokens may log one device out. Web storage sync is **not** planned: WebView can only
read it while a page of that site is open, so it could never be complete.

## 7. Further security decisions

- HTTPS first: links to `http://` are tried with `https://`. If that fails, the user is asked, and
  can allow HTTP for the site. No mixed content. Certificate errors cannot be ignored.
- The only object exposed to pages is the one described in 2.1; file and content URLs are disabled.
- Camera, microphone, location: ask every time, unless the user chose otherwise for the site.
- Links into other apps always ask.
- Popups open only after a tap, and are closed again if a filter blocks their address.
- WebView announces the embedding app's package name to every website (`X-Requested-With`). It is
  replaced by an empty value. The user agent is that of Chrome with the reduced format, which names
  neither the device nor WebView.
- WebView lets every page ask Google to attest the app and the device (the "Media Integrity API").
  This is switched off, unless `protected-media` is `allow` for the site, and even then without the
  identity of the app.
- Safe Browsing is configurable. It sends hash prefixes to Google. WebView's usage statistics are
  off.
- Private tabs do not appear in screenshots and the overview of apps.
- Android backup is disabled; sync credentials are wrapped by the hardware keystore.
- Few dependencies, all pinned.

## 8. Structure

```
core/          Rust: rules, filter engine, records, merge, encryption, storage (no Android code)
android/app/   Kotlin: WebViews (web/), interface (ui/), everything else
android/jni/   Rust: the library in the app, which consists of the core and its interface to Java
docs/          FORMAT.md, RELEASING.md
tools/         ubo_import.py, tests, development scripts
```

Plain Android views, one activity, no UI framework. The core does no input or output on the network
itself; it is given a function that sends an HTTP request.

Tests: the core on the development machine; `page.js` in desktop Chromium; screens and layouts with
Robolectric; enforcement, the interface and the self-test on emulators.

## 9. Not built yet

- Sync: IMAP, cookies of selected sites, joining by QR code, removing a device by rotating the key
- Element picker ("block this"), reader view
- Layouts for landscape, bars that appear only by a swipe from the edge
- Reproducible builds
