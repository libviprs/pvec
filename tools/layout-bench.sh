#!/usr/bin/env bash
# Runs the layout, index and compression benchmark (pvec#62, P8.3) on MERCURY, in containers only, through the bench
# queue. Per entry: the shipped half (`benches/layout.rs`: decode throughput, the shipped index and block size),
# the index models and the block size sweep (`spikes/spatial-index corpus-index`) and the codecs
# (`spikes/codec-sweep`), all on the same files, all writing tidy rows with the pin columns to
# OUT/<platform>/layout.rows.csv (OUT/<platform>/run2/ and up too when BH_REPEAT=2, the A/A).
#
#   tools/layout-bench.sh JOB OUTDIR [ENTRY...]       JOB starts with pvec-e, for example pvec-e14-baseline-layout
#
# The build and the corpus files are made first (a build slot, not the queue). The queue turn covers the measurement.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?output directory}; shift 2
ENTRIES=("$@")
[ ${#ENTRIES[@]} -gt 0 ] || ENTRIES=(pathological-1e3 architectural-1e3 architectural-1e5 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 architectural-1e6 spline-heavy-1e6)
REPEAT=${BH_REPEAT:-1}
mkdir -p "$OUT/$PLAT"
trap host_cleanup EXIT
host_push "$ROOT"
echo "== mercury ($PLAT): $(bh_ssh uptime)"
rust "uname -m; rustc --version
      cargo build --release -q -p pvec-bench --benches 2>&1 | tail -3
      (cd spikes/spatial-index && CARGO_TARGET_DIR=/work/.target-si cargo build --release -q 2>&1 | tail -3)
      (cd spikes/codec-sweep && CARGO_TARGET_DIR=/work/.target-cs cargo build --release -q 2>&1 | tail -3)
      for E in ${ENTRIES[*]}; do
        cargo bench -q -p pvec-bench --bench layout -- prepare \$E /work/out
        grep \"^\$E,\" crates/pvec-bench/benches/corpus/viewports.csv | cut -d, -f3-6 > /work/out/\$E.vp
      done"
bench "O=/work/out
       for K in \$(seq 1 $REPEAT); do
         mkdir -p \$O/run\$K; R=\$O/run\$K/layout.rows.csv
         cargo bench -q -p pvec-bench --bench layout -- header > \$R
         for E in ${ENTRIES[*]}; do
           echo \"== \$E run \$K\" >&2
           { cargo bench -q -p pvec-bench --bench layout -- decode \$E \$O $PLAT; cargo bench -q -p pvec-bench --bench layout -- shipped \$E \$O $PLAT
             /work/.target-si/release/measure corpus-index \$E \$O/\$E.shapes \$O/\$E.vp $PLAT
             /work/.target-cs/release/measure \$E \$O/\$E.pvec $PLAT; } >> \$R
         done
         cat /proc/loadavg >&2
       done"
rust "for K in \$(seq 1 $REPEAT); do cargo bench -q -p pvec-bench --bench harness -- pin /work/out/run\$K/layout.rows.csv > /work/out/run\$K/layout.pinned.csv; done"
for K in $(seq 1 "$REPEAT"); do
  D2=$OUT/$PLAT; [ "$K" = 1 ] || D2=$OUT/$PLAT/run$K
  mkdir -p "$D2"; fetch "out/run$K/layout.pinned.csv" > "$D2/layout.rows.csv"; fetch "out/load.samples" > "$D2/layout.load.samples"
  echo "rows: $(wc -l < "$D2/layout.rows.csv") in $D2"
done
