#!/usr/bin/env bash
# The cost of `tier0_outcome` per curve kind (pvec#376) on MERCURY, in containers only, through the bench queue. Per
# capability of the entry: the curves drawn, a sample, the outcomes of the sample and the nanoseconds a classification of
# one curve takes (median, p95, p99, spread of thirty kept passes). Rows are pinned, like the other drivers', and land in
# OUT/<platform>/tier0-cost.rows.csv.
#
#   tools/tier0-cost-bench.sh JOB OUTDIR [ENTRY [SAMPLE]]    JOB starts with pvec-e, for example pvec-e-tier0-cost
#
# ENTRY defaults to spline-heavy-1e5, SAMPLE to 50 curves per capability. The build is made first (a build slot, not the
# queue). The queue turn covers the measurement only.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?output directory}
ENTRY=${3:-spline-heavy-1e5}
SAMPLE=${4:-50}
mkdir -p "$OUT/$PLAT"
trap host_cleanup EXIT
host_push "$ROOT"
echo "== mercury ($PLAT): $(bh_ssh uptime)"
rust "uname -m; rustc --version
      cargo bench -q -p pvec-bench --bench tier0_cost --no-run 2>&1 | tail -3
      cargo bench -q -p pvec-bench --bench tier0_cost -- header > /work/out/tier0-cost.rows.csv"
bench "echo \"== $ENTRY\" >&2
       cargo bench -q -p pvec-bench --bench tier0_cost -- run $ENTRY $PLAT $SAMPLE >> /work/out/tier0-cost.rows.csv
       cat /proc/loadavg >&2"
rust "cargo bench -q -p pvec-bench --bench harness -- pin /work/out/tier0-cost.rows.csv > /work/out/tier0-cost.pinned.csv"
fetch "out/tier0-cost.pinned.csv" > "$OUT/$PLAT/tier0-cost.rows.csv"
echo "rows: $(wc -l < "$OUT/$PLAT/tier0-cost.rows.csv") in $OUT/$PLAT"
