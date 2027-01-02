#!/bin/bash
# Tests the release build from the outside. It is optimised and its classes are renamed, which could
# break things that work in the debug build.
#   release.sh <output directory>
set -euo pipefail
out=$1
sdk=${ANDROID_HOME:?}
adb=$sdk/platform-tools/adb
name=$(sed -n 's/^ *applicationId = "\(.*\)"$/\1/p' android/app/build.gradle.kts)
port=8123

key=$RUNNER_TEMP/test.keystore
keytool -genkeypair -keystore "$key" -storepass android -alias test -keyalg EC -validity 10 -dname CN=test 2>/dev/null
signer=$(ls "$sdk"/build-tools/*/apksigner | sort -V | tail -1)
"$signer" sign --ks "$key" --ks-pass pass:android --out "$out/release.apk" android/app/build/outputs/apk/release/app-release-unsigned.apk

mkdir -p "$RUNNER_TEMP/www"
cat >"$RUNNER_TEMP/www/page.html" <<'PAGE'
<!DOCTYPE html><title>release</title><p id=p>no scripts</p><script>p.textContent='scripts work'</script>
PAGE
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$RUNNER_TEMP/www" >"$out/www.log" 2>&1 &
server=$!
trap 'kill "$server"' EXIT

"$adb" uninstall "$name" >/dev/null || true
"$adb" uninstall "$name.test" >/dev/null || true
"$adb" install "$out/release.apk"
"$adb" reverse "tcp:$port" "tcp:$port"
"$adb" logcat -c
"$adb" shell am start -W -a android.intent.action.VIEW -d "http://localhost:$port/page.html" "$name/minimal.browser.ui.MainActivity"

# Waits until the screen shows a text.
see() {
  for _ in $(seq 20); do
    "$adb" shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1 || true
    if "$adb" shell cat /sdcard/ui.xml 2>/dev/null | grep -qF "$1"; then echo "release: found '$1'"; return; fi
    sleep 1
  done
  echo "release: did not find '$1' in:"
  "$adb" shell cat /sdcard/ui.xml | grep -oE '(text|content-desc)="[^"]+"' || true
  return 1
}
see "scripts work"
see "JavaScript: allowed"

# The app runs its self-test ten seconds after it was started.
line=
for _ in $(seq 120); do
  line=$("$adb" logcat -d -s browser:I | grep -o 'self-test: .*' || true)
  [ -n "$line" ] && break
  sleep 1
done
echo "release: ${line:-no self-test}"
# Tools like uiautomator write other messages under this name. It can also crash itself, which says
# nothing about the app: those are the processes with an exception in the thread UiAutomation.
"$adb" logcat -d >"$RUNNER_TEMP/release.log"
"$(dirname "$0")/crashes.sh" "$RUNNER_TEMP/release.log" && exit 1
[ -n "$line" ] || exit 1
# Old versions of WebView cannot pass.
if [ "${COMPLETE:-1}" = 1 ]; then
  [[ $line =~ ([0-9]+)\ of\ ([0-9]+) ]] && [ "${BASH_REMATCH[1]}" = "${BASH_REMATCH[2]}" ]
fi
