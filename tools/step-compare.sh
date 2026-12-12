#!/usr/bin/env bash
# Runs the PVec against STEP comparison (pvec#61, P8.2) for some corpus entries on MERCURY, in containers only,
# through the bench queue, and collects the raw `key=value` files and the pinned CSV rows.
#
#   tools/step-compare.sh JOB OUTDIR ENTRY...      JOB starts with pvec-e, for example pvec-e14-baseline-step
#   BH_REPEAT=2 reads every entry twice back to back (the A/A): OUT/<platform>/run2/ and up
#
# What runs where, per entry, each step in a process of its own so that a peak resident set is the step's:
#   rust image, a build slot   build, `vs_step prepare`, the STEP-HDF spike's corpus-write, the wasm sizes
#   rust image, the queue      vs_step pvec | part21 and the spike's corpus-read | corpus-merge
#   tools/step-eval image, pinned by digest, --network none, read-only root, the queue
#                              tools/step-eval/time_read.py (OCCT reads the Part 21 file), up to OCCT_MAX_ENTITIES
# Then `vs_step assemble` writes the rows and `harness pin` the pin columns. The volume is removed afterwards.
# Nothing runs on a host but ssh, docker and tar. The x64 columns of the committed report stay as history.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
. "$ROOT/tools/bench-host.sh" "${1:?job name}"
OUT=${2:?output directory}; shift 2
[ $# -gt 0 ] || { echo "no entries" >&2; exit 2; }
EVAL_IMAGE=${EVAL_IMAGE:-ghcr.io/libviprs/pvec-step-eval@sha256:957058fc03489500ae9866b795ba4ece8dc43305042c916731908d256c07c0dc}
OCCT_MAX_ENTITIES=${OCCT_MAX_ENTITIES:-100000}
REPEAT=${BH_REPEAT:-1}
ENTRIES=("$@")
mkdir -p "$OUT/$PLAT"
trap host_cleanup EXIT
host_push "$ROOT"
echo "== mercury ($PLAT): $(bh_ssh uptime)"
rust "uname -m; rustc --version
      cargo build --release -q -p pvec-bench --benches 2>&1 | tail -3
      (cd spikes/step-hdf && CARGO_TARGET_DIR=/work/.target-hdf cargo build --release -q 2>&1 | tail -3)
      for E in ${ENTRIES[*]}; do
        cargo bench -q -p pvec-bench --bench vs_step -- prepare \$E /work/out
        if [ -f /work/out/\$E.shapes ]; then
          grep \"^\$E,\" crates/pvec-bench/benches/corpus/viewports.csv | cut -d, -f3-6 > /work/out/\$E.vp
          /work/.target-hdf/release/measure corpus-write \$E /work/out/\$E.shapes /work/out || echo 'corpus-write failed' >> /work/out/\$E.errors
        fi
      done
      set -e
      export CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=true CARGO_PROFILE_RELEASE_STRIP=true CARGO_PROFILE_RELEASE_PANIC=abort CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
      (cd spikes/pvec-wasm-standin && CARGO_TARGET_DIR=/work/.target-wasm cargo build --release --target wasm32-unknown-unknown -q 2>&1 | tail -3)
      (cd spikes/step-hdf-wasm && CARGO_TARGET_DIR=/work/.target-wasm-hdf cargo build --release --target wasm32-unknown-unknown -q 2>&1 | tail -3)
      P=/work/.target-wasm/wasm32-unknown-unknown/release/pvec_wasm_standin.wasm
      H=/work/.target-wasm-hdf/wasm32-unknown-unknown/release/step_hdf_wasm.wasm
      { echo pvec_wasm_bytes=\$(wc -c < \$P); echo pvec_wasm_gz_bytes=\$(gzip -9 -c \$P | wc -c)
        echo hdf_wasm_bytes=\$(wc -c < \$H); echo hdf_wasm_gz_bytes=\$(gzip -9 -c \$H | wc -c); } > /work/out/artefact.kv
      cat /work/out/artefact.kv"
for K in $(seq 1 "$REPEAT"); do
  O=/work/out/run$K
  bench "mkdir -p $O; for f in /work/out/*; do [ -d \$f ] || ln -sf \$f $O/; done
         B() { cargo bench -q -p pvec-bench --bench vs_step -- \"\$@\"; }
         H=/work/.target-hdf/release/measure
         for E in ${ENTRIES[*]}; do
           echo \"== \$E run $K\" >&2
           B pvec \$E $O
           [ -f /work/out/\$E.stp ] && B part21 \$E $O || true
           if [ -f /work/out/\$E.shapes ]; then
             for c in 'contiguous' 'chunk 65536 + shuffle + deflate 6' 'chunk 4096 + shuffle + deflate 6 + latest'; do
               \$H corpus-read \$E $O /work/out/\$E.vp \"\$c\" || echo \"corpus-read failed: \$c\" >> $O/\$E.errors
             done
             \$H corpus-merge \$E $O || echo 'corpus-merge failed' >> $O/\$E.errors
           fi
         done; cat /proc/loadavg >&2"
  for E in "${ENTRIES[@]}"; do
    N=$(bh_ssh "$D run --rm --platform $PLATFORM -v $BH_NAME:/vol alpine:3.20 sh -c 'sed -n s/^entities=//p /vol/out/$E.prepare.kv; [ -f /vol/out/$E.stp ] && echo has-stp'" | tr '\n' ' ')
    if [ "${N%% *}" -le "$OCCT_MAX_ENTITIES" ] 2>/dev/null && [[ "$N" == *has-stp* ]]; then
      bench_raw "$D run --rm --platform $PLATFORM --network none --read-only --tmpfs /tmp:rw,size=6g -m 8g -v $BH_NAME:/vol $EVAL_IMAGE sh -c 'cd /vol/tools/step-eval && timeout 3000 python3 time_read.py /vol/out/$E.stp > /vol/out/run$K/$E.occt.kv 2> /vol/out/run$K/$E.occt.err; echo occt rc=\$?'" 2>&1 | tail -2 || true
    fi
  done
  rust "B() { cargo bench -q -p pvec-bench --bench vs_step -- \"\$@\"; }
        B header > $O/rows.csv
        B assemble $O $PLAT mercury ${ENTRIES[*]} >> $O/rows.csv
        cargo bench -q -p pvec-bench --bench harness -- pin $O/rows.csv > $O/rows.pinned.csv
        cd $O && { for f in *.kv *.errors *.occt.err; do [ -f \$f ] && { echo \"## \$f\"; cat \$f; }; done; } > raw.txt; true"
  D2=$OUT/$PLAT; [ "$K" = 1 ] || D2=$OUT/$PLAT/run$K
  mkdir -p "$D2"; fetch "out/run$K/rows.pinned.csv" > "$D2/rows.csv"; fetch "out/run$K/raw.txt" > "$D2/raw.txt"
  echo "rows: $(wc -l < "$D2/rows.csv"), raw: $(wc -l < "$D2/raw.txt") lines in $D2"
done
