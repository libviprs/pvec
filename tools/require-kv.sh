#!/bin/sh
set -eu
F=${1:?key=value file}
shift
[ -f "$F" ] || { echo "require-kv: $F is missing" >&2; exit 1; }
for K in "$@"; do
  V=$(sed -n "s/^$K=//p" "$F" | tail -1)
  case "$V" in
    ''|*[!0-9]*|0) echo "require-kv: $K is '$V' in $F" >&2; exit 1 ;;
  esac
done
