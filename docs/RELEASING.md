# Building and signing

## Building

Needs JDK 21, the Android SDK (`ANDROID_HOME`) with the NDK version given in `app/build.gradle.kts`,
and [rustup](https://rustup.rs), which gets the right version of Rust by itself.

```
./gradlew :app:assembleRelease
```

The result, `app/build/outputs/apk/release/app-release-unsigned.apk`, has to be signed before it can
be installed. `-Pabis=arm64-v8a` builds only for the processors of current devices.

## The key

Android installs an update only if it is signed with the same key as the installed version. Whoever
has the key can make updates; without it, users have to uninstall the app, and lose their data. So
the key should be created on the maintainer's own computer and backed up, for example with the
passwords:

```
keytool -genkeypair -keystore browser.keystore -alias browser -keyalg EC -groupname secp256r1 -validity 20000 -dname CN=browser
```

The name (`CN`) can be seen by everybody who has the app.

## Releases with GitHub

`.github/workflows/release.yml` builds, signs and uploads the app when a tag is pushed. In the
settings of the repository:

1. Under *Environments*, create `release`, and allow only tags that match `v*` to use it.
2. There, add the secrets `KEYSTORE` (output of `base64 -w0 browser.keystore`) and
   `KEYSTORE_PASSWORD`.

This means trusting GitHub with the key. The alternative is to build and sign locally:

```
apksigner sign --ks browser.keystore --out browser.apk app/build/outputs/apk/release/app-release-unsigned.apk
```

For each version:

1. Increase `versionCode` and `versionName` in `app/build.gradle.kts`, and wait for the tests.
2. `git tag v0.1 && git push origin v0.1`
3. The workflow creates a draft of a release. Check it, compare the certificate shown in the log
   with the last one, and publish it.
