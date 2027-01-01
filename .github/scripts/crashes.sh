#!/bin/bash
# Shows the crashes in the output of logcat, except those of the tool uiautomator. Fails if there are none.
#   crashes.sh <file>
set -euo pipefail
awk '
  NR == FNR { if (/FATAL EXCEPTION: UiAutomation$/) tool[$3] = 1; next }
  / E AndroidRuntime|FATAL EXCEPTION|Fatal signal/ && !($3 in tool) { print; found = 1 }
  END { exit !found }
' "$1" "$1"
