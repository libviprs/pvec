#!/usr/bin/env bash
# Writes docs/bench/rules.toml from the two runs of an A/A (tools/baseline.sh aa): per metric, the widest relative
# difference of the two runs over every case of every report. Nothing is timed here, so it takes a build slot on
# MERCURY, not a queue turn. #335 (E1.5) reads the file.
#
#   tools/aa-rules.sh JOB OUTDIR
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?the A/A output directory}
trap host_cleanup EXIT
host_push "$ROOT"
PAIRS=()
for r in layout geometry progressive; do PAIRS+=("$OUT/$PLAT/$r.rows.csv" "$OUT/$PLAT/run2/$r.rows.csv"); done
PAIRS+=("$OUT/step/$PLAT/rows.csv" "$OUT/step/$PLAT/run2/rows.csv")
for p in "${PAIRS[@]}"; do [ -f "$p" ] || { echo "missing $p" >&2; exit 1; }; done
(cd / && tar cf - "${PAIRS[@]#/}") | bh_ssh "$D run --rm -i --platform $PLATFORM -v $BH_NAME:/work alpine:3.20 sh -c 'mkdir -p /work/aa && tar xf - -C /work/aa'"
ARGS=""
for p in "${PAIRS[@]}"; do ARGS="$ARGS /work/aa/${p#/}"; done
rust "cargo build --release -q -p pvec-bench --benches 2>&1 | tail -3
      cargo bench -q -p pvec-bench --bench harness -- aa-rules $ARGS > /work/out/rules.toml"
# [adopt] is hand-written (#335): rules-keep.sh keeps everything above the generated marker, replaces the rest
RULES="$ROOT/docs/bench/rules.toml"
fetch out/rules.toml > "$RULES.gen"
bash "$ROOT/tools/rules-keep.sh" "$RULES" "$RULES.gen" > "$RULES.new" && mv "$RULES.new" "$RULES" && rm "$RULES.gen"
echo "wrote $RULES: $(sed -n '/^\[spread\]/,$p' "$RULES" | grep -c ' = ') spread metrics"
