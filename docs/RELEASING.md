# Building and signing

All but the last two sections are about the app for Android.

## Building

Needs JDK 21, the Android SDK (`ANDROID_HOME`) with the NDK version given in `android/app/build.gradle.kts`,
and [rustup](https://rustup.rs), which gets the right version of Rust by itself.

```
cd android
./gradlew :app:assembleRelease
```

The result, `android/app/build/outputs/apk/release/app-release-unsigned.apk`, has to be signed before it can
be installed. `-Pabis=arm64-v8a` builds only for the processors of current devices.

## Packages made by GitHub

`.github/workflows/package.yml` builds and signs an installable package

- **for every push** to `main` and `claude/**`. It is under *Actions > Package > (the run) >
  Artifacts*, for 30 days and for people who are logged in.
- **for every release**, where it is attached to the release and can be downloaded by everybody.

There are four ways to make a release. Wait for the tests (*Actions > CI*) before.

- *Actions > Package > Run workflow*, on `main`: takes the next version number. GitHub offers this
  only if the workflow is in the default branch.
- A push to `main` whose last commit has the line `Release: patch` (or `minor`, `major`) in its
  message, below the title. The commit can be empty, so that what is released has been tested already:
  ```
  git commit --allow-empty -m "Next version" -m "Release: patch" && git push origin main
  ```
- On the command line with a tag, also with the next number:
  ```
  tag=$(.github/scripts/next_version.sh) && git tag "$tag" && git push origin "$tag"
  ```
- *Releases > Draft a new release*, with a new tag like `v0.1.0`. The package is attached some
  minutes later.

## Version numbers

They come from the tags, so nothing has to be changed in the source code. The first release is
`v0.1.0`. After that, `next_version.sh` increases the last part, or the one it is told (`minor`,
`major`). What is built from commits after `v0.1.0` is called `0.1.1-dev.N`, after N commits. It can
replace 0.1.0, and can be replaced by 0.1.1.

## The key

Android installs an update only if it is signed with the same key as the installed version. Whoever
has the key can make updates; without it, users have to uninstall the app, and lose their data. So
the key should be created on the maintainer's own computer, and backed up together with its password:

```
keytool -genkeypair -keystore browser.keystore -alias browser -keyalg EC -groupname secp256r1 -validity 20000 -dname CN=browser
```

`keytool` is a part of Java, for example of the packages `default-jre-headless` (Debian) or
`openjdk21-jre-headless` (Alpine). It asks for a new password. The name (`CN`) can be seen by
everybody who has the app.

The SHA-256 fingerprint of the certificate for the releases of this repository is

```
B5:1E:DD:3D:20:6F:49:1C:4A:26:84:92:C2:12:8B:9E:21:03:53:65:4C:3D:4B:6B:6F:49:EA:B6:DF:AC:41:A2
```

`apksigner verify --print-certs` shows the one of a package. Android itself compares it with every
update.

For GitHub, in the settings of the repository:

1. *Environments > New environment*: `release`. (It exists already if the workflow has run on
   `main`.)
2. *Deployment branches and tags > Selected branches and tags*: add the branch `main` and the tag
   `v*`. So what is pushed to other branches cannot use the key.
3. *Environment secrets*: add `KEYSTORE`, the output of `base64 < browser.keystore`, and
   `KEYSTORE_PASSWORD`.

As long as there is no key, and always for other branches than `main`, packages are signed with a
temporary key and have `temporary-key` in their names. They can be installed, but not over another
version, and not be updated.

All this means trusting GitHub with the key. The part of the workflow that runs code of others, such
as plugins for building, has no access to it. The alternative is to build and sign locally:

```
KEYSTORE=$(base64 < browser.keystore) KEYSTORE_PASSWORD=... .github/scripts/sign.sh android/app/build/outputs/apk/release/app-release-unsigned.apk signed
```

## The browser for Linux

Its versions are independent: tags like `desktop-v0.1.0`. To make a release,

1. write the version into `desktop/Cargo.toml` (then `cargo check` updates `Cargo.lock`) and
   `desktop/packaging/APKBUILD`,
2. push to `main` with the line `Release-Desktop: 0.1.0` in the message of the last commit, below its title.

The workflow *Desktop* builds the packages on Alpine edge, installs and tests them there, and only then makes the
release. Every other push to `main` and `claude/**` that changes `desktop/` or `core/` also builds a package,
under *Actions > Desktop > (the run) > Artifacts*.

These packages are signed with a key that exists only during the build, so they cannot prove where they are
from. The release contains their checksum. Building the package on the own computer, which takes some minutes,
avoids having to trust GitHub: see [desktop/README.md](../desktop/README.md#installing).

## Changing the name

The name of both programs is in the file `NAME`: letters, digits and spaces. From `My Browser` follow

| | |
|---|---|
| Android | the name below the icon, and the names of packages and exported settings |
| Linux | `My Browser` in menus; otherwise `my-browser`: the program, `my-browser-bookmarks`, the package, manpages, icon, window class, `~/.config/my-browser`, `~/.local/share/my-browser` |

To try another name without changing the file, set the variable `BROWSER_NAME` for `cargo` or `gradlew`. Packages for
Alpine always take the one from the last commit.

After a change:

- On computers, the directories have to be moved before the new version is started, for example:
  ```
  mv ~/.config/browser ~/.config/my-browser
  mv ~/.local/share/browser ~/.local/share/my-browser
  ```
  `apk` sees the package as another one, so the old one has to be removed. Scripts, desktop settings and key
  bindings of window managers that call `browser` need the new name.
- `README.md` and the other texts can be adapted: `git grep -nw browser -- '*.md'`. For the
  manual this is not necessary, as the name is replaced in code when pages are made. It must stay `browser` in code
  there.
- If the repository is renamed as well, its address is in `desktop/packaging/APKBUILD` (`url`) and the README files.
  GitHub redirects the old one.

What does not change, on purpose:

- **`applicationId = "minimal.browser"`** in `android/app/build.gradle.kts`. Android knows the app by it. With another one, a new
  version would be another app, next to the old one and without its data, which could only get there through
  synchronisation or an export. Users never see it. If it should change nevertheless, this line is enough.
- The signing key, for the same reason. Only Android compares it.
- What synchronised and exported data contain, such as `browser-sync` and `browser-records`
  ([FORMAT.md](FORMAT.md)). Otherwise, old and new versions could not read each other's data.
- Words that are not the name but the thing: the addresses `browser:help` and so on, variables like `BROWSER_URL` for
  programs, and the names of directories and packages in the source code.
