#!/usr/bin/env bash
# Runs the progressive coverage benchmark (pvec#64, P8.5) on MERCURY, in containers only, through the bench queue. Per
# entry: `prepare` writes the corpus entry with a Tier 0 block per leaf, `run` measures the four stages on every
# link (the local file, the two of P8.5, 5 Mbit/s at 100 ms, 25 at 50, 100 at 20, and those three with short reads),
# cold and warm, 5 sessions, plus the interaction arm. Pinned rows land in OUT/<platform>/progressive.rows.csv
# (run2/ and up too when BH_REPEAT=2, the A/A).
#
#   tools/progressive-bench.sh JOB OUTDIR [ENTRY...]   JOB starts with pvec-e, for example pvec-e14-baseline-progressive
#   an ENTRY such as architectural-1e6+r10 is the entry with ten scanned sheets over it (pvec#220)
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
         # an entry named ENTRY+rN has N scanned sheets over it (pvec#220); the layout comparison runs once with them
         if printf '%s\n' ${ENTRIES[*]} | grep -q '+r'; then cargo bench -q -p pvec-bench --bench progressive -- raster-layout $PLAT >> \$R; fi
       done"
rust "for K in \$(seq 1 $REPEAT); do cargo bench -q -p pvec-bench --bench harness -- pin /work/out/run\$K/progressive.rows.csv > /work/out/run\$K/progressive.pinned.csv; done"
for K in $(seq 1 "$REPEAT"); do
  D2=$OUT/$PLAT; [ "$K" = 1 ] || D2=$OUT/$PLAT/run$K
  mkdir -p "$D2"; fetch "out/run$K/progressive.pinned.csv" > "$D2/progressive.rows.csv"; fetch "out/load.samples" > "$D2/progressive.load.samples"
  echo "rows: $(wc -l < "$D2/progressive.rows.csv") in $D2"
done
