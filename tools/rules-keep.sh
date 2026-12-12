#!/usr/bin/env bash
# The last step of tools/aa-rules.sh: prints the new rules.toml, which is the hand-written head of the old file
# (the [adopt] table of #335) followed by the generated text. Nothing is timed here.
#
#   tools/rules-keep.sh OLD GENERATED
set -euo pipefail
OLD=${1:?the current rules.toml}
GEN=${2:?the generated spread table}
KEEP=$(sed '/^\[spread\]/,$d' "$OLD" 2>/dev/null || true)
{ [ -z "$KEEP" ] || printf '%s\n' "$KEEP"; cat "$GEN"; }
