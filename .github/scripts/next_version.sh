#!/bin/bash
# Prints the tag for the next release.
#   next_version.sh [patch|minor|major]
set -euo pipefail
last=$(git describe --tags --abbrev=0 --match 'v[0-9]*.[0-9]*.[0-9]*' 2>/dev/null) || { echo v0.1.0; exit; }
IFS=. read -r major minor patch <<<"${last#v}"
case ${1:-patch} in
  patch) echo "v$major.$minor.$((patch + 1))" ;;
  minor) echo "v$major.$((minor + 1)).0" ;;
  major) echo "v$((major + 1)).0.0" ;;
  *) echo "unknown part: $1" >&2; exit 1 ;;
esac
