#!/usr/bin/env bash
# Fills the decode_s column of docs/bench/leaf-sweep.csv (pvec#344, E3.4 step 1) on MERCURY, in containers only, through the
# bench queue. The sweep of spikes/leaf-sweep is the same as the committed one (bytes and ranges); with `timed` it also
# decodes every block a viewport touches with the pure-Rust decoders (lz4_flex, miniz_oxide, ruzstd), best of 3.
#
#   tools/leaf-sweep-bench.sh JOB OUT.csv [ENTRY...]      JOB starts with pvec-e, for example pvec-e344-sweep
#   BH_SMOKE=1 tools/leaf-sweep-bench.sh pvec-e344-smoke OUT.csv pathological-1e3
#       the same on a build slot instead of the queue: a check that it runs, never a number
#
# The build and the corpus files are made first (a build slot, not the queue). The queue turn covers the measurement.
# Needs tools/bench-host.sh of #334 (the job-named harness).
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?output csv}; shift 2
ENTRIES=("$@")
[ ${#ENTRIES[@]} -gt 0 ] || ENTRIES=(pathological-1e3 architectural-1e3 architectural-1e5 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 architectural-1e6 spline-heavy-1e6)
trap host_cleanup EXIT
host_push "$ROOT"
echo "== mercury ($PLAT): $(bh_ssh uptime)"
rust "uname -m; rustc --version
      cargo build --release -q -p pvec-bench --benches 2>&1 | tail -3
      (cd spikes/leaf-sweep && CARGO_TARGET_DIR=/work/.target-ls cargo build --release -q 2>&1 | tail -3)
      for E in ${ENTRIES[*]}; do
        cargo bench -q -p pvec-bench --bench layout -- prepare \$E /work/out
        grep \"^\$E,\" crates/pvec-bench/benches/corpus/viewports.csv | cut -d, -f3-6 > /work/out/\$E.vp
      done"
sweep="M=/work/.target-ls/release/measure; O=/work/out
       \$M header > \$O/leaf-sweep.csv
       for E in ${ENTRIES[*]}; do
         echo \"== \$E\" >&2
         \$M arms \$E \$O/\$E.shapes \$O/\$E.vp $PLAT timed >> \$O/leaf-sweep.csv
         cat /proc/loadavg >&2
       done"
if [ "${BH_SMOKE:-}" = 1 ]; then rust "$sweep"; else bench "$sweep"; fi
fetch out/leaf-sweep.csv > "$OUT"
echo "rows: $(wc -l < "$OUT") in $OUT"
