# browser-sync(7): bookmarks and rules that are the same on all devices

Bookmarks, rules of sites and filters can be the same on several computers and phones with the Android app.
They are encrypted before they leave the computer. Whoever runs the server can only see how many devices
there are, when each of them stores something, and roughly how much.

## Setting it up

First, say where the data should be, in `~/.config/browser/config`:

```conf
set sync.kind webdav
set sync.url https://dav.example.org/files/me/browser
set sync.user me
set --output sync.password pass show dav.example.org
```

Then type `:sync-connect`. It asks for a password that encrypts the data. On the first device, choose one
with at least 10 characters. It is asked for only once there, so type it carefully. On all others, it has to
be the same.

The data are encrypted with a random key. This key is on the server, too, encrypted with the password. So the
password should be long, as nothing else protects the data from whoever can read them there. The browser
does not store the password, but the key, in `~/.local/share/browser/sync`. Nobody can recover the password,
but any device that is connected still has all the data, and can begin again at another place with a new one.

If there are bookmarks on both devices already, all of them are kept, and the same ones appear twice. So it
is best to connect a new device before anything is imported there.

The password of the account is something else. Here, a program says it, as explained in
[browser-settings(5)](browser-settings.5.md). If `sync.password` is empty, the browser asks for it, and
remembers it until it ends or an error occurs. It only synchronises by itself while it knows this password.
After a start or an error, the command `sync` asks for it again.

`browser:sync` shows the state, the last error, and all other devices.

## Where the data can be

### `webdav`

`sync.url` is the address of a directory on a WebDAV server, as many providers of storage have. It is made
if it does not exist.

### `caldav`

`sync.url` is the address of a calendar. The data become appointments in it, without any meaning for people.
Therefore, it should be a calendar that is made only for this, and that other programs do not show. This is
for providers who have calendars but no storage.

### `carddav`

`sync.url` is the address of an address book. The same applies as for a calendar.

### `folder`

`sync.url` is the path of a folder on this computer, which another program keeps the same on all devices. It
has to exist. No account is needed.

On the phone, choose the same place and give the same password.

## When it happens

- A minute after something was changed here, unless `sync.on-change` is `false`.
- After the hours in `sync.hours`, to get changes of others.
- With the command `sync`, at once.

After an error, the browser tries again after half an hour to one and a half. What was changed less than a
minute before the browser ends is sent after its next start.

## What is shared

For each group of data, `sync-share` chooses whether it is meant for all devices, only for those of the same
kind, or stays here:

```
sync-share sites none
sync-share view all
```

### `bookmarks`

All bookmarks and folders. Shared with `all` from the beginning.

### `sites`

Rules, switches of sites, and sites without filtering. Shared with `all`.

### `filters`

Chosen filter lists, and filters of your own. Shared with `all`.

### `settings`

Settings of the Android app. They have no effect on a computer, but it passes them on. Shared with `all`.

### `view`

The size of pages, which is the switch `zoom`. Shared with the same `kind`, as it depends on the screen.

### `toolbars`

Toolbars of the Android app. Shared with the same `kind`.

Each device decides this for itself. What others have received already stays there when a group is not
shared any more. With `kind`, the other devices also get the data, but do not use them. The name of the
computer is always shared, for the list of devices.

Settings, keys and bars of this browser are never shared. Its configuration is a file, so that can be done
with any other program.

If two devices change the same thing before they have synchronised, the later change counts. Changes of
different things are all kept.

## See also

[browser(1)](browser.1.md), [browser-settings(5)](browser-settings.5.md),
[browser-sites(5)](browser-sites.5.md), [browser-bookmarks(1)](browser-bookmarks.1.md)
