#!/bin/bash
# Runs the instrumented tests on a hardware-accelerated emulator.
#   emulator.sh <system image> <output directory>
set -euo pipefail
image=$1 out=$2
sdk=${ANDROID_HOME:?}
tools=$sdk/cmdline-tools/latest/bin
adb=$sdk/platform-tools/adb
mkdir -p "$out"

echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' | sudo tee /etc/udev/rules.d/99-kvm.rules >/dev/null
sudo udevadm control --reload-rules && sudo udevadm trigger --name-match=kvm

(yes || true) | "$tools/sdkmanager" --install "$image" emulator platform-tools >/dev/null
export ANDROID_AVD_HOME=$RUNNER_TEMP/avd
mkdir -p "$ANDROID_AVD_HOME"
echo no | "$tools/avdmanager" create avd -n test -k "$image" -d "${DEVICE:-pixel_6}" --force
nohup "$sdk/emulator/emulator" -avd test -no-window -no-audio -no-boot-anim -no-snapshot \
  -gpu swiftshader_indirect -accel on -memory 4096 >"$out/emulator.log" 2>&1 &

timeout 60 "$adb" wait-for-device
for _ in $(seq 150); do
  [ "$("$adb" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ] && break
  sleep 2
done
"$adb" shell getprop ro.build.fingerprint
for s in window_animation_scale transition_animation_scale animator_duration_scale; do
  "$adb" shell settings put global "$s" 0
done

# On a slow machine, other apps can fail to respond, and a dialog would cover everything.
"$adb" shell settings put global hide_error_dialogs 1

# Images for automated tests do not draw anything otherwise.
"$adb" shell setprop debug.hwui.drawing_enabled 1

"$adb" logcat -G 16M
"$adb" logcat -c
status=0
apk=android/app/build/outputs/apk
name=$(sed -n 's/^ *applicationId = "\(.*\)"$/\1/p' android/app/build.gradle.kts)
"$adb" install -g -r "$apk/debug/app-debug.apk"
"$adb" install -g -r "$apk/androidTest/debug/app-debug-androidTest.apk"
timeout 1200 "$adb" shell am instrument -w ${TEST_ARGS:-} \
  "$name.test/androidx.test.runner.AndroidJUnitRunner" | tee "$out/tests.txt" || status=$?
"$adb" logcat -d >"$out/logcat-full.txt" || true
grep -E ' BENCH ' "$out/logcat-full.txt" | sed -E 's/^.* BENCH *: //' >"$out/bench.txt" || true
grep -E 'AndroidRuntime|chromium|DEBUG  |TestRunner|minimal.browser| E browser|FATAL|Fatal signal|cr_|lowmemorykiller' "$out/logcat-full.txt" | tail -3000 >"$out/logcat.txt" || true
rm "$out/logcat-full.txt"
echo "::group::Report"; cat "$out/bench.txt"; echo "::endgroup::"
echo "::group::Crashes"
grep -E 'AndroidRuntime|DEBUG   ?:|F chromium|FATAL|Fatal signal|cr_.*(crash|gone)|lowmemorykiller' "$out/logcat.txt" | cut -c20- | head -200 || true
echo "::endgroup::"
"$adb" pull "/sdcard/Android/data/$name/files/screenshots" "$out/" 2>/dev/null || true
# Also in the log, for tools that can read logs, but no artifacts.
echo "::group::Screenshots"
for f in "$out"/screenshots/*.jpg; do [ -f "$f" ] && echo "SCREENSHOT $(basename "$f" .jpg) $(base64 -w0 "$f")"; done
echo "::endgroup::"

.github/scripts/release.sh "$out" || status=1
"$adb" emu kill || true
# "am instrument" reports failures only in its output.
grep -q '^OK (' "$out/tests.txt" || status=1
exit "$status"
