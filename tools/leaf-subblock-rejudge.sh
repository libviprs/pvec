#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?output directory}; shift 2
ENTRIES=("$@")
[ ${#ENTRIES[@]} -gt 0 ] || ENTRIES=(architectural-1e3 architectural-1e5 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 architectural-1e6 spline-heavy-1e6)
TARGET=${LEAF_SUBBLOCK_BYTES:-65536}
mkdir -p "$OUT/$PLAT"
trap host_cleanup EXIT
host_push "$ROOT"
echo "== mercury ($PLAT): $(bh_ssh uptime)"
rust "uname -m; rustc --version
      cargo build --release -q -p pvec-bench --benches 2>&1 | tail -3
      (cd spikes/spatial-index && CARGO_TARGET_DIR=/work/.target-si cargo build --release -q 2>&1 | tail -3)
      for E in ${ENTRIES[*]}; do
        cargo bench -q -p pvec-bench --bench layout -- prepare \$E /work/out
        PVEC_BENCH_LEAF_SUBBLOCK_BYTES=$TARGET cargo bench -q -p pvec-bench --bench rejudge -- prepare \$E /work/out
        grep \"^\$E,\" crates/pvec-bench/benches/corpus/viewports.csv | cut -d, -f3-6 > /work/out/\$E.vp
      done"
sweep="O=/work/out; R=\$O/rejudge.rows.csv
       cargo bench -q -p pvec-bench --bench rejudge -- header > \$R
       for E in ${ENTRIES[*]}; do
         echo \"== \$E\" >&2
         { cargo bench -q -p pvec-bench --bench rejudge -- shipped \$E \$O $PLAT
           /work/.target-si/release/measure corpus-index \$E \$O/\$E.shapes \$O/\$E.vp $PLAT; } >> \$R
         cat /proc/loadavg >&2
       done"
if [ "${BH_SMOKE:-}" = 1 ]; then rust "$sweep"; else bench "$sweep"; fi
rust "cargo bench -q -p pvec-bench --bench harness -- pin /work/out/rejudge.rows.csv > /work/out/rejudge.pinned.csv"
fetch out/rejudge.pinned.csv > "$OUT/$PLAT/leaf-rejudge.csv"
echo "rows: $(wc -l < "$OUT/$PLAT/leaf-rejudge.csv") in $OUT/$PLAT/leaf-rejudge.csv"
