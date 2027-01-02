#!/bin/bash
# Makes the release that the last commit asks for with a line like "Release-Desktop: 0.1.0".
#   release_desktop.sh --check            fails if it is not possible
#   release_desktop.sh <package>…         makes it
set -euo pipefail
export GH_REPO=$GITHUB_REPOSITORY
version=$(git log -1 --format=%b | sed -nE 's/^Release-Desktop: *([0-9]+\.[0-9]+\.[0-9]+) *$/\1/p')
[ -n "$version" ] || { echo "the last commit has no line like \"Release-Desktop: 0.1.0\"" >&2; exit 1; }
here=desktop/packaging/APKBUILD
grep -qx "pkgver=$version" "$here" || { echo "$here has another version than $version" >&2; exit 1; }
tag=desktop-v$version
if gh release view "$tag" >/dev/null 2>&1; then
  echo "$tag exists already" >&2
  exit 1
fi
[ "$1" != --check ] || exit 0

notes=$(mktemp)
{
  echo "For Linux, as a package for Alpine edge. How to install and use it: [desktop/README.md](https://github.com/$GITHUB_REPOSITORY/blob/$tag/desktop/README.md)."
  echo
  echo "The packages are not signed with a key that \`apk\` knows. Compare the checksums, then install them; or build them yourself."
  echo "The manpages are in the one with \`-doc\` in its name, and \`mandoc\` shows them:"
  printf '\n```\ndoas apk add --allow-untrusted'
  for f in "$@"; do printf ' ./%s' "$(basename "$f")"; done
  printf ' mandoc\n```\n'
  if last=$(git describe --tags --abbrev=0 --match 'desktop-v[0-9]*' 2>/dev/null); then
    printf '\nChanges since %s:\n\n' "$last"
    git log --no-merges --format='- %s' "$last..HEAD" -- desktop core
  fi
  printf '\nSHA-256:\n\n```\n'
  for f in "$@"; do (cd "$(dirname "$f")" && sha256sum "$(basename "$f")"); done
  printf '```\n'
} >"$notes"
# The latest release of the repository is the one for Android.
gh release create "$tag" "$@" --target "$GITHUB_SHA" --title "Linux $version" --notes-file "$notes" --latest=false
