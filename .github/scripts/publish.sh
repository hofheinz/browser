#!/bin/bash
# Attaches a package to a release, which is created if it does not exist.
#   publish.sh <tag> <package>
set -euo pipefail
tag=$1 apk=$2
export GH_REPO=$GITHUB_REPOSITORY

if gh release view "$tag" >/dev/null 2>&1; then
  gh release upload "$tag" "$apk" --clobber
  exit
fi

options=()
notes=$(mktemp)
{
  echo "Needs Android 13 or later, and an up-to-date Android System WebView."
  case $apk in *-temporary-key.apk)
    options+=(--prerelease)
    echo
    echo "**Signed with a temporary key.** The next version cannot be installed over this one. Export the settings before uninstalling it, or synchronise them." ;;
  esac
  # The commit itself may have the tag already.
  if last=$(git describe --tags --abbrev=0 --match 'v[0-9]*' --exclude "$tag" 2>/dev/null); then
    printf '\nChanges since %s:\n\n' "$last"
    # Without those that are only about the browser for Linux.
    git log --no-merges --format='- %s' --invert-grep --grep='^Desktop:' "$last..HEAD" -- android core
  fi
  printf '\nSHA-256: `%s`\n' "$(sha256sum "$apk" | cut -d' ' -f1)"
} >"$notes"
gh release create "$tag" "$apk" --target "$GITHUB_SHA" --title "$tag" --notes-file "$notes" "${options[@]}"
