#!/usr/bin/env bash
# The baseline of EPIC E (pvec#334, E1.4): the four drivers in a row on MERCURY, each through the bench queue.
#
#   tools/baseline.sh baseline OUTDIR      one run of each: job names pvec-e14-baseline-layout, -geometry, -progressive, -step
#   tools/baseline.sh aa OUTDIR            the A/A: every driver reads the same commit twice back to back (BH_REPEAT=2,
#                                          one queue turn per driver), then the rules are written from the two runs
#
# OUTDIR gets <platform>/{layout,geometry,progressive}.rows.csv and step/rows.csv (with run2/ beside them for the A/A).
# The build and the corpus files are made before each turn. Run it from a clean tree at the pinned commit: the pins
# say whether it was dirty. It is never a step of tools/gate.sh, a hook or a workflow.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
MODE=${1:?baseline|aa}; OUT=${2:?output directory}
case $MODE in
  baseline) export BH_REPEAT=1 ;;
  aa) export BH_REPEAT=2 ;;
  *) echo "baseline|aa" >&2; exit 2 ;;
esac
JOB=pvec-e14-$MODE
ENTRIES=(pathological-1e3 architectural-1e3 architectural-1e5 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 architectural-1e6 spline-heavy-1e6)
STEP_ENTRIES=(${STEP_ENTRIES:-arc-seam-001 bezier-d3-001 architectural-1e3 architectural-1e5})
"$ROOT/tools/layout-bench.sh" "$JOB-layout" "$OUT" "${ENTRIES[@]}"
"$ROOT/tools/geometry-bench.sh" "$JOB-geometry" "$OUT"
"$ROOT/tools/progressive-bench.sh" "$JOB-progressive" "$OUT" "${ENTRIES[@]}" architectural-1e6+r10
"$ROOT/tools/step-compare.sh" "$JOB-step" "$OUT/step" "${STEP_ENTRIES[@]}"
[ "$MODE" = aa ] && "$ROOT/tools/aa-rules.sh" "$JOB-rules" "$OUT"
echo "done: $MODE in $OUT"
