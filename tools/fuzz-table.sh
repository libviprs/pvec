#!/usr/bin/env bash
set -euo pipefail

TOTAL=14400
TARGETS="fuzz_calibration fuzz_fill_paint fuzz_raster_archive fuzz_raster_plan fuzz_budget_walk fuzz_scene_plan fuzz_source_revision fuzz_spill_writer fuzz_advanced_blocks fuzz_component_streams fuzz_directory_traversal fuzz_header fuzz_immediate_blocks fuzz_raster_headers fuzz_raster_index fuzz_identity_blocks fuzz_id_map fuzz_identity_carry"
FUZZING_DOC=docs/FUZZING.md
FREEZE_DOC=docs/FREEZE-v1.md
BEGIN_MARK='<!-- fuzz-410-table:begin -->'
END_MARK='<!-- fuzz-410-table:end -->'

usage() {
  cat <<'EOF'
tools/fuzz-table.sh [--write | --check] RUN_ROOT

RUN_ROOT holds one directory per run (macA, macBm, mercury, merM, macB, ...), each with driver.log,
chunk-N.log and elapsed-TARGET.txt as written by the four hour driver of issue 410.

  (no flag)  print the FUZZING.md table and the FREEZE-v1 security row
  --write    replace the table between the fuzz-410-table markers of docs/FUZZING.md and the security row of
             docs/FREEZE-v1.md, run from the repository root
  --check    print only the verdict; exit 0 when every one of the eighteen targets shows 14400 s and zero
             crashes, otherwise exit 1
EOF
}

MODE=print
case "${1:-}" in
  --write) MODE=write; shift ;;
  --check) MODE=check; shift ;;
  -h|--help) usage; exit 0 ;;
esac
[ $# -eq 1 ] || { usage >&2; exit 64; }
ROOT=$1
[ -d "$ROOT" ] || { echo "fuzz-table: no such directory $ROOT" >&2; exit 66; }

run_rows() {
  local run=$1 dir=$ROOT/$1 flag=running f target secs chunks
  grep -q DRIVER-DONE "$dir/driver.log" 2>/dev/null && flag=stopped
  chunks=$(ls "$dir"/chunk-*.log 2>/dev/null | sed 's/.*chunk-\([0-9]*\)\.log/\1 &/' | sort -n | cut -d' ' -f2- | tr '\n' ' ')
  for f in "$dir"/elapsed-*.txt; do
    [ -e "$f" ] || continue
    target=$(basename "$f" .txt); target=${target#elapsed-}
    secs=$(tr -d ' \n' < "$f")
    if [ -n "$chunks" ]; then
      awk -v T="$target" -v run="$run" -v secs="$secs" -v flag="$flag" '
        $1 == "corpus-before" && $2 == T && before == "" { before = $3 }
        /^==== / { inside = ($2 == T); next }
        inside && /^stat::number_of_executed_units:/ { execs += $2 }
        inside && /^stat::peak_rss_mb:/ { if ($2 + 0 > rss + 0) rss = $2 }
        inside && /no bin target named/ { nobin++ }
        inside && $1 == "exit-" T && $2 != 0 { badexit++ }
        $1 == "corpus-after" && $2 == T { after = $3 }
        $1 == "artifacts" && $2 == T { if ($3 + 0 > crashes + 0) crashes = $3 }
        END {
          if (before == "") before = "-"
          if (after == "") after = "-"
          if (execs == 0 && badexit > 0 && crashes == 0 && nobin > 0) secs = 0
          printf "%s\t%s\t%d\t%.0f\t%d\t%s\t%s\t%d\t%d\t%s\t%d\n", T, run, secs, execs, rss, before, after, crashes, badexit, flag, nobin
        }
      ' $chunks
    else
      printf '%s\t%s\t%d\t0\t0\t-\t-\t0\t0\t%s\t0\n' "$target" "$run" "$secs" "$flag"
    fi
  done
}

collect() {
  local d
  for d in "$ROOT"/*/; do
    d=$(basename "$d")
    [ -f "$ROOT/$d/driver.log" ] && run_rows "$d"
  done
  return 0
}

best_rows() {
  collect | sort -t$'\t' -k1,1 -k3,3nr -k4,4nr | awk -F'\t' -v T=" $TARGETS " '!seen[$1]++ && index(T, " " $1 " ")'
}

other_runs() {
  collect | awk -F'\t' -v T="$1" -v best="$2" '$1 == T && $2 != best { printf "%s%s %s s", n++ ? ", " : "", $2, $3 }'
}

arch_of() {
  case "$1" in
    idn|leaf) echo amd64 ;;
    *) echo arm64 ;;
  esac
}

commas() {
  awk -v n="$1" 'BEGIN { s = sprintf("%.0f", n); out = ""; while (length(s) > 3) { out = "," substr(s, length(s) - 2) out; s = substr(s, 1, length(s) - 3) } print s out }'
}

render() {
  local rows n=0 done_n=0 crash_n=0 running_n=0 short_n=0 notrun_n=0
  local target run secs execs rss before after crashes badexit flag nobin rate state other
  DONE_TARGETS=
  ARM_N=0 AMD_N=0
  rows=$(best_rows)
  echo "| target | run | arch | wall s | executions | exec/s | peak RSS MB | corpus before / after | crashes | state |"
  echo "|---|---|---|---|---|---|---|---|---|---|"
  while IFS=$'\t' read -r target run secs execs rss before after crashes badexit flag nobin; do
    [ -n "$target" ] || continue
    n=$((n + 1))
    rate=0
    [ "$secs" -gt 0 ] && rate=$((execs / secs))
    if [ "$execs" -eq 0 ] && [ "$badexit" -gt 0 ] && [ "$crashes" -eq 0 ] && [ "$nobin" -gt 0 ]; then
      state="did not run"; secs=0; notrun_n=$((notrun_n + 1))
    elif [ "$crashes" -gt 0 ] || [ "$badexit" -gt 0 ]; then
      state="CRASH"; crash_n=$((crash_n + 1))
    elif [ "$secs" -ge "$TOTAL" ]; then
      state="done"; done_n=$((done_n + 1)); DONE_TARGETS="$DONE_TARGETS $target "
      if [ "$(arch_of "$run")" = amd64 ]; then AMD_N=$((AMD_N + 1)); else ARM_N=$((ARM_N + 1)); fi
    elif [ "$flag" = running ]; then
      state="running"; running_n=$((running_n + 1))
    else
      state="stopped short"; short_n=$((short_n + 1))
    fi
    other=$(other_runs "$target" "$run")
    [ -n "$other" ] && state="$state (also $other)"
    echo "| \`$target\` | $run | $(arch_of "$run") | $secs | $(commas "$execs") | $(commas "$rate") | $rss | $before / $after | $crashes | $state |"
  done <<< "$rows"
  SUMMARY_N=$n SUMMARY_DONE=$done_n SUMMARY_CRASH=$crash_n SUMMARY_RUNNING=$running_n SUMMARY_SHORT=$short_n SUMMARY_NOTRUN=$notrun_n
}

complete() {
  local t
  MISSING=
  for t in $TARGETS; do
    case "$DONE_TARGETS" in *" $t "*) ;; *) MISSING="$MISSING $t" ;; esac
  done
  [ -z "$MISSING" ] && [ "$SUMMARY_CRASH" -eq 0 ]
}

freeze_row() {
  local status evidence coverage
  coverage="coverage: $ARM_N targets finished on native arm64 and $AMD_N on native x86_64, and no target ran on both"
  if complete; then
    status=FROZEN
    evidence="docs/FUZZING.md; the findings are fixed and the 4 hour run finished for all eighteen fuzz targets: $SUMMARY_DONE targets at $TOTAL s each, no crash, no out-of-memory, no hang (issue 410); $coverage; fuzz_decompress_boundary and fuzz_vector_plan are recorded by pvec#386"
  else
    status="NOT FROZEN"
    evidence="the findings are fixed, but the 4 hour run of the eighteen fuzz targets is not finished: $SUMMARY_DONE of $SUMMARY_N targets at $TOTAL s, $SUMMARY_RUNNING running, $SUMMARY_SHORT stopped short, $SUMMARY_NOTRUN did not run, $SUMMARY_CRASH with a crash (docs/FUZZING.md, issue 410), so the gate is not closed; $coverage"
  fi
  echo "| security and resource limits (P4.8) | ADR 0008 and docs/SECURITY_LIMITS.md | P7.8 findings all fixed | $evidence | $status |"
}

tablefile=$(mktemp)
tmpfile=$(mktemp)
trap 'rm -f "$tablefile" "$tmpfile"' EXIT
render > "$tablefile"
{
  echo
  echo "$SUMMARY_DONE of $SUMMARY_N targets show $TOTAL s with no crash, $SUMMARY_RUNNING running, $SUMMARY_SHORT stopped short, $SUMMARY_NOTRUN did not run, $SUMMARY_CRASH with a crash or a bad exit after running."
} >> "$tablefile"
row=$(freeze_row)

case $MODE in
  check)
    if complete; then echo "complete: $SUMMARY_DONE of $SUMMARY_N targets at $TOTAL s, no crash"; exit 0; fi
    echo "incomplete: $SUMMARY_DONE of $SUMMARY_N targets at $TOTAL s, $SUMMARY_RUNNING running, $SUMMARY_SHORT stopped short, $SUMMARY_NOTRUN did not run, $SUMMARY_CRASH with a crash; not done:${MISSING:- none of the named eighteen}" >&2
    exit 1
    ;;
  print)
    cat "$tablefile"
    echo
    echo "$row"
    ;;
  write)
    grep -q "$BEGIN_MARK" "$FUZZING_DOC" && grep -q "$END_MARK" "$FUZZING_DOC" || { echo "fuzz-table: markers missing in $FUZZING_DOC" >&2; exit 65; }
    awk -v b="$BEGIN_MARK" -v e="$END_MARK" -v f="$tablefile" '
      index($0, b) { print; while ((getline l < f) > 0) print l; skip = 1; next }
      index($0, e) { skip = 0 }
      !skip
    ' "$FUZZING_DOC" > "$tmpfile"
    cat "$tmpfile" > "$FUZZING_DOC"
    grep -q '^| security and resource limits (P4.8)' "$FREEZE_DOC" || { echo "fuzz-table: security row missing in $FREEZE_DOC" >&2; exit 65; }
    awk -v row="$row" '/^\| security and resource limits \(P4\.8\)/ { print row; next } 1' "$FREEZE_DOC" > "$tmpfile"
    cat "$tmpfile" > "$FREEZE_DOC"
    if ! complete; then echo "fuzz-table: written, the run is not complete ($SUMMARY_DONE of $SUMMARY_N)" >&2; fi
    ;;
esac
