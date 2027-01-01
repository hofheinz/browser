#!/bin/bash
# Prints the tag of the release that a run of the workflow should make, or nothing.
# Uses the variables of GitHub, and PART for a run started by hand.
set -euo pipefail
here=$(dirname "$0")
case $GITHUB_EVENT_NAME-$GITHUB_REF in
  workflow_dispatch-*) "$here/next_version.sh" "$PART" ;;
  push-refs/tags/*) echo "$GITHUB_REF_NAME" ;;
  push-refs/heads/main)
    # A line like "Release: patch" in the message of the last commit, below its title.
    part=$(git log -1 --format=%b | sed -nE 's/^Release: *([^ ]+) *$/\1/p')
    # If this runs again, there is a release already.
    if [ -n "$part" ] && [ -z "$(git tag --points-at HEAD --list 'v*')" ]; then
      "$here/next_version.sh" "$part"
    fi ;;
esac
