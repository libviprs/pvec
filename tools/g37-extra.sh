#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?output directory}
KIND=${3:?tier0, identity or migrate}
ENTRY=${ENTRY:-spline-heavy-1e5}
SAMPLE=${SAMPLE:-50}
SIZES=${SIZES:-"1000000 4000000"}
mkdir -p "$OUT/$PLAT"
trap host_cleanup EXIT
host_push "$ROOT"
echo "== mercury ($PLAT): $(bh_ssh uptime)"
case $KIND in
  tier0)
    rust "uname -m; rustc --version
          cargo bench -q -p pvec-bench --bench tier0_cost --no-run 2>&1 | tail -3
          cargo bench -q -p pvec-bench --bench tier0_cost -- header > /work/out/tier0-cost.rows.csv"
    bench "echo \"== $ENTRY\" >&2
           cargo bench -q -p pvec-bench --bench tier0_cost -- run $ENTRY $PLAT $SAMPLE >> /work/out/tier0-cost.rows.csv
           cat /proc/loadavg >&2"
    rust "cargo bench -q -p pvec-bench --bench harness -- pin /work/out/tier0-cost.rows.csv > /work/out/tier0-cost.pinned.csv"
    fetch "out/tier0-cost.pinned.csv" > "$OUT/$PLAT/tier0-cost.rows.csv"
    fetch "out/load.samples" > "$OUT/$PLAT/tier0-cost.load.samples"
    echo "rows: $(wc -l < "$OUT/$PLAT/tier0-cost.rows.csv") in $OUT/$PLAT" ;;
  identity)
    rust "uname -m; rustc --version
          cargo build --release -q -p pvec-facade --features unstable-stream --examples 2>&1 | tail -3"
    bench "R=/work/out/identity-timings.txt; S=/work/scratch; mkdir -p \$S
           echo \"# writer_memory spill streaming N 64 ROOT identity=MODE, job $BH_NAME, commit \$PVEC_PIN_COMMIT, MERCURY $PLAT\" > \$R
           for N in $SIZES; do
             for M in off first second; do
               cargo run --release -q -p pvec-facade --features unstable-stream --example writer_memory -- spill streaming \$N 64 \$S identity=\$M | tail -1 >> \$R
             done
           done
           echo \"# identity_read on the second revision, job $BH_NAME\" >> \$R
           for N in $SIZES; do
             cargo run --release -q -p pvec-facade --features unstable-stream --example identity_read -- \$S/identity-\$N-second.pvec | tail -1 >> \$R
           done
           cat /proc/loadavg >&2"
    fetch "out/identity-timings.txt" > "$OUT/$PLAT/identity-timings.txt"
    fetch "out/load.samples" > "$OUT/$PLAT/identity.load.samples"
    echo "lines: $(wc -l < "$OUT/$PLAT/identity-timings.txt") in $OUT/$PLAT" ;;
  migrate)
    rust "uname -m; rustc --version
          cargo build --release -q --locked -p pvec-conformance 2>&1 | tail -3
          cargo bench -q -p pvec-bench --bench harness -- memory architectural-1e7 /work/out linux-aarch64 > /dev/null"
    bench "R=/work/out/migrate-1e7.txt
           echo \"# pvec migrate --layout old on architectural-1e7, job $BH_NAME, commit \$PVEC_PIN_COMMIT, MERCURY $PLAT\" > \$R
           python3 -I tools/rss-peak.py /work/.target/release/pvec migrate --format json /work/out/architectural-1e7.pvec /work/out/out.pvec --layout old > /work/out/migrate.json 2>> \$R || true
           tail -n 1 /work/out/migrate.json >> \$R
           ls -l /work/out/architectural-1e7.pvec /work/out/out.pvec >> \$R
           /work/.target/release/pvec validate /work/out/out.pvec >> \$R 2>&1
           cat /proc/loadavg >&2"
    fetch "out/migrate-1e7.txt" > "$OUT/$PLAT/migrate-1e7.txt"
    fetch "out/load.samples" > "$OUT/$PLAT/migrate.load.samples"
    echo "lines: $(wc -l < "$OUT/$PLAT/migrate-1e7.txt") in $OUT/$PLAT" ;;
  *) echo "tier0, identity or migrate (got $KIND)" >&2; exit 2 ;;
esac
