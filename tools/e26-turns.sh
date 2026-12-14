#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-$ROOT/docs/bench/e26}
LOGS=${E26_LOGS:-$OUT/logs}
mkdir -p "$OUT" "$LOGS"
for CELL in default fat fat-cgu1 fat-cgu1-opts wasm wasm-simd128; do
  echo "== pvec-e26-$CELL: queued $(date -u +%FT%TZ)"
  "$ROOT/tools/baseline.sh" profile "$CELL" "$OUT" > "$LOGS/$CELL.log" 2>&1 || { echo "pvec-e26-$CELL failed, see $LOGS/$CELL.log" >&2; exit 1; }
  echo "== pvec-e26-$CELL: done $(date -u +%FT%TZ)"
done
echo "all six cells are in $OUT, fill the matrix in docs/bench/PROFILES.md"
