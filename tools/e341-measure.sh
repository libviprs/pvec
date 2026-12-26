#!/usr/bin/env bash
set -euo pipefail
ART=${1:?usage: tools/e341-measure.sh ARTDIR REPS RESDIR [CELL...]}
REPS=${2:?repetitions}
RES=${3:?result directory}
shift 3
ROOT=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$RES/raw"
if [ $# -gt 0 ]; then CELLS=("$@"); else CELLS=($(cd "$ART" && for C in native-* wasm-*; do if [ -d "$C" ]; then echo "$C"; fi; done)); fi
NODE=$ART/node/node
( while :; do echo "$(date +%s) $(cut -d' ' -f1-3 /proc/loadavg)" >> "$RES/load.samples"; sleep 10; done ) & LS=$!
trap 'kill $LS 2>/dev/null || true' EXIT
echo "cell,rep,order,row,metric,value" > "$RES/rows.csv"
N=${#CELLS[@]}
for REP in $(seq 1 "$REPS"); do
  for I in $(seq 0 $((N - 1))); do
    CELL=${CELLS[$(( (I + REP - 1) % N ))]}
    D=$ART/$CELL
    C=$RES/raw/$CELL-r$REP-codec.txt
    T=$RES/raw/$CELL-r$REP-tess.csv
    if [ -x "$D/codec" ]; then
      "$D/codec" --ignored --nocapture --exact print_the_codec_measurement > "$C" 2>&1
      "$D/tess" linux-aarch64 mercury > "$T"
    else
      PVEC_ROOT=$ROOT "$NODE" "$ROOT/tools/wasi-run.mjs" "$D/codec.wasm" --ignored --nocapture --exact print_the_codec_measurement > "$C" 2>&1
      PVEC_ROOT=$ROOT "$NODE" "$ROOT/tools/wasi-run.mjs" "$D/tess.wasm" wasm32-node mercury > "$T"
    fi
    awk -F'|' -v p="$CELL,$REP,$I" '
      NF >= 12 && $9 ~ /^ *[0-9.]+ *$/ { gsub(/^ +| +$/, "", $2); gsub(/^ +| +$/, "", $3); gsub(/^ +| +$/, "", $4); r = "codec/" $2 "/" $3 "/" $4; gsub(/ /, "_", r)
        printf "%s,%s,compress_mbps,%s\n%s,%s,decompress_mbps,%s\n%s,%s,xxh3_share_pct,%s\n", p, r, $9+0, p, r, $10+0, p, r, $11+0 }
      NF == 4 && $2 ~ /XXH3-64/ { printf "%s,hash/xxh3,mbps,%s\n", p, $3+0 }
      NF == 4 && $2 ~ /SHA-256/ { printf "%s,hash/sha256,mbps,%s\n", p, $3+0 }' "$C" >> "$RES/rows.csv"
    awk -F, -v p="$CELL,$REP,$I" 'NR > 1 { printf "%s,tess/%s,tessellate_ms,%s\n%s,tess/%s,tessellate_into_ms,%s\n", p, $1, $6, p, $1, $7 }' "$T" >> "$RES/rows.csv"
    grep -q 'test result: ok' "$C" || { echo "$CELL rep $REP: the codec measurement did not pass, see $C" >&2; exit 1; }
    echo "$(date -u +%FT%TZ) $CELL rep $REP done"
  done
done
echo "$(date +%s) $(cut -d' ' -f1-3 /proc/loadavg)" >> "$RES/load.samples"
