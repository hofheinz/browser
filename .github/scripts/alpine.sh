#!/bin/sh
# Runs as root in a container with Alpine edge: builds and installs the package, and tests it with
# the engine of Alpine.
#   alpine.sh <repository, read-only> <directory for the results>
set -eu
source=$1 out=$2

apk add --no-progress alpine-sdk bash font-dejavu git
apk info -v | grep -E '^(qt6-qtwebengine|qt6-qtbase|rust|musl)-[0-9]' || true
adduser -D tester
adduser tester abuild
su tester -c "git config --global --add safe.directory '*' && git clone -q '$source' ~/browser && abuild-keygen --append --install -n -q" ||
  su tester -c "abuild-keygen --append -n -q"
cp /home/tester/.abuild/*.pub /etc/apk/keys/
mkdir -p "$out"
chown tester "$out"
su tester -c "~/browser/desktop/packaging/build.sh '$out'"

apk add --no-progress "$out"/browser-[0-9]*.apk
apk info -L browser
# Libraries that the distribution keeps up to date, and not copies of them.
ldd /usr/bin/browser | sort >/tmp/libraries
for library in libQt6WebEngineCore libcurl; do
  grep -q "$library" /tmp/libraries || { echo "not linked to $library" >&2; exit 1; }
done
su tester -c "browser --version && browser-bookmarks --help"

apk add --no-progress cargo curl-dev g++ pkgconf qt6-qtwebengine-dev qt6-qtwebengine
apk info -v | grep -E '^(qt6-qtwebengine|qt6-qtbase|rust|curl)-[0-9]'
# With the sandbox of the engine, which only works for normal users.
su tester -c "cd ~/browser/desktop && QT_QPA_PLATFORM=offscreen BROWSER_PROGRAM=/usr/bin/browser cargo test --locked --test engine -- --ignored"
