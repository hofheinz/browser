#!/bin/sh
# Builds the package for Alpine Linux from the last commit of this copy of the repository.
#
#     desktop/packaging/build.sh [directory for the package]
#
# Needs the packages `alpine-sdk`, and a user in the group `abuild` with a key for signing:
# `abuild-keygen --append --install`. The rest is installed as required and removed again.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repository=$(cd "$here/../.." && pwd)
to=${1:-$repository/desktop/target/package}
mkdir -p "$to"
to=$(cd "$to" && pwd)

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/../Cargo.toml" | head -n 1)
grep -qx "pkgver=$version" "$here/APKBUILD" || { echo "APKBUILD and Cargo.toml have different versions" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/browser"
cp "$here/APKBUILD" "$work/browser"
export SRCDEST="$work/source" REPODEST="$work/packages"
mkdir "$SRCDEST"
git -C "$repository" archive --prefix="browser-desktop-v$version/" -o "$SRCDEST/browser-$version.tar.gz" HEAD
cd "$work/browser"
abuild checksum
abuild -r
find "$REPODEST" -name 'browser-*.apk' -exec cp {} "$to" \;
ls "$to"
