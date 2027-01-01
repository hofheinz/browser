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

# Like desktop/manual/build.rs.
name=$(git -C "$repository" show HEAD:NAME | tr 'A-Z ' 'a-z-')
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/../Cargo.toml" | head -n 1)
grep -qx "pkgver=$version" "$here/APKBUILD" || { echo "APKBUILD and Cargo.toml have different versions" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
sed "s/^pkgname=.*/pkgname=$name/" "$here/APKBUILD" >"$work/$name/APKBUILD"
export SRCDEST="$work/source" REPODEST="$work/packages"
mkdir "$SRCDEST"
url=$(sed -n 's/^url="\(.*\)"$/\1/p' "$here/APKBUILD")
git -C "$repository" archive --prefix="${url##*/}-desktop-v$version/" -o "$SRCDEST/$name-$version.tar.gz" HEAD
cd "$work/$name"
abuild checksum
abuild -r
find "$REPODEST" -name "$name-*.apk" -exec cp {} "$to" \;
ls "$to"
