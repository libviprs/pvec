#!/usr/bin/env bash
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
      for E in ${ENTRIES[*]}; do cargo bench -q -p pvec-bench --bench progressive -- prepare \$E /work/out; done"
bench "O=/work/out
       for K in \$(seq 1 $REPEAT); do
         mkdir -p \$O/run\$K; R=\$O/run\$K/progressive.rows.csv
         cargo bench -q -p pvec-bench --bench progressive -- header > \$R
         for E in ${ENTRIES[*]}; do
           echo \"== \$E run \$K\" >&2
           cargo bench -q -p pvec-bench --bench progressive -- run \$E \$O $PLAT 5 >> \$R
           cat /proc/loadavg >&2
         done
         if printf '%s\n' ${ENTRIES[*]} | grep -q '+r'; then cargo bench -q -p pvec-bench --bench progressive -- raster-layout $PLAT >> \$R; fi
       done"
rust "for K in \$(seq 1 $REPEAT); do cargo bench -q -p pvec-bench --bench harness -- pin /work/out/run\$K/progressive.rows.csv > /work/out/run\$K/progressive.pinned.csv; done"
for K in $(seq 1 "$REPEAT"); do
  D2=$OUT/$PLAT; [ "$K" = 1 ] || D2=$OUT/$PLAT/run$K
  mkdir -p "$D2"; fetch "out/run$K/progressive.pinned.csv" > "$D2/progressive.rows.csv"; fetch "out/load.samples" > "$D2/progressive.load.samples"
  echo "rows: $(wc -l < "$D2/progressive.rows.csv") in $D2"
done
