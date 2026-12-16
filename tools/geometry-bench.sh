#!/usr/bin/env bash
# Runs the geometry benchmark (pvec#63, P8.4) on MERCURY, in containers only, through the bench queue: the P1.3
# prototype on the reference cubic first, then `benches/geometry.rs`, whose pinned rows land in
# OUT/<platform>/geometry.rows.csv (run2/ and up too when BH_REPEAT=2, the A/A).
#
#   tools/geometry-bench.sh JOB OUTDIR        JOB starts with pvec-e, for example pvec-e14-baseline-geometry
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?output directory}
REPEAT=${BH_REPEAT:-1}
mkdir -p "$OUT/$PLAT"
trap host_cleanup EXIT
host_push "$ROOT"
echo "== mercury ($PLAT): $(bh_ssh uptime)"
rust "uname -m; rustc --version
      (cd spikes/geometry-api && CARGO_TARGET_DIR=/work/.target-proto cargo build --release -q --bin corpus_eval 2>&1 | tail -3)
      cargo build --release -q -p pvec-bench --benches 2>&1 | tail -3"
bench "for K in \$(seq 1 $REPEAT); do
         mkdir -p /work/out/run\$K; R=/work/out/run\$K/geometry.rows.csv
         /work/.target-proto/release/corpus_eval > /work/out/run\$K/prototype.kv
         cargo bench -q -p pvec-bench --bench geometry -- header > \$R
         cargo bench -q -p pvec-bench --bench geometry -- run $PLAT mercury /work/out/run\$K/prototype.kv >> \$R
         cat /proc/loadavg >&2
       done"
rust "for K in \$(seq 1 $REPEAT); do cargo bench -q -p pvec-bench --bench harness -- pin /work/out/run\$K/geometry.rows.csv > /work/out/run\$K/geometry.pinned.csv; done"
for K in $(seq 1 "$REPEAT"); do
  D2=$OUT/$PLAT; [ "$K" = 1 ] || D2=$OUT/$PLAT/run$K
  mkdir -p "$D2"; fetch "out/run$K/geometry.pinned.csv" > "$D2/geometry.rows.csv"; fetch "out/run$K/prototype.kv" > "$D2/prototype.kv"; fetch "out/load.samples" > "$D2/geometry.load.samples"
  echo "rows: $(wc -l < "$D2/geometry.rows.csv") in $D2"
done
