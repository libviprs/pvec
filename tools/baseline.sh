#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
USAGE="usage: tools/baseline.sh baseline|aa OUTDIR | tools/baseline.sh profile CELL OUTDIR (CELL: default fat fat-cgu1 fat-cgu1-opts wasm wasm-simd128)"
MODE=${1:?$USAGE}
case $MODE in
  baseline) export BH_REPEAT=1 ;;
  aa) export BH_REPEAT=2 ;;
  profile) ;;
  *) echo "$USAGE" >&2; exit 2 ;;
esac

if [ "$MODE" = profile ]; then
  CELL=${2:?$USAGE}; OUT=${3:?$USAGE}
  LTO=; CGU=; OPT=; TARGET=; RF=
  case $CELL in
    default) ;;
    fat) LTO=fat ;;
    fat-cgu1) LTO=fat; CGU=1 ;;
    fat-cgu1-opts) LTO=fat; CGU=1; OPT=s ;;
    wasm) TARGET=wasm32-wasip1; LTO=fat; CGU=1; OPT=s ;;
    wasm-simd128) TARGET=wasm32-wasip1; LTO=fat; CGU=1; OPT=s; RF="-C target-feature=+simd128" ;;
    *) echo "$USAGE" >&2; exit 2 ;;
  esac
  PENV=":"
  for P in RELEASE BENCH; do
    [ -z "$LTO" ] || PENV="$PENV; export CARGO_PROFILE_${P}_LTO=$LTO"
    [ -z "$CGU" ] || PENV="$PENV; export CARGO_PROFILE_${P}_CODEGEN_UNITS=$CGU"
    [ -z "$OPT" ] || PENV="$PENV; export CARGO_PROFILE_${P}_OPT_LEVEL=$OPT"
  done
  [ -z "$RF" ] || PENV="$PENV; export RUSTFLAGS='$RF'"
  TARGET_ARG=${TARGET:+--target $TARGET}
  NODE_IMAGE=${NODE_IMAGE:-node:22-bookworm-slim}
  . "$ROOT/tools/bench-host.sh" "pvec-e26-$CELL"
  mkdir -p "$OUT/$CELL"
  trap host_cleanup EXIT
  host_push "$ROOT"
  echo "== mercury ($PLAT): $(bh_ssh uptime)"
  rust "uname -m; rustc --version
        $PENV
        [ -z '$TARGET' ] || rustup target add $TARGET >/dev/null 2>&1
        { echo cell=$CELL; echo target=${TARGET:-native}; echo rustflags='$RF'; echo lto=${LTO:-default}; echo codegen_units=${CGU:-default}; echo opt_level=${OPT:-default}
          echo rustc=\$(rustc --version | tr ' ,' '_;'); echo cfg_target_features=\$(rustc --print cfg $TARGET_ARG $RF | grep '^target_feature' | tr '\n' ' ')
        } > /work/out/cell.kv
        cargo tree --locked -p pvec-container -e features $TARGET_ARG | grep -i -E 'simd|xxhash|xxh3|miniz|zstd|flate|sha2' > /work/out/deps.txt || true
        cargo test --release --locked -q -p pvec-testkit --test p4_6_codec_measurement $TARGET_ARG --no-run 2>&1 | tail -3
        cargo bench -q -p pvec-bench --bench tess_spline $TARGET_ARG --no-run 2>&1 | tail -3
        if [ -n '$TARGET' ]; then
          D=/work/.target/$TARGET/release/deps
          cp \$(ls -t \$D/p4_6_codec_measurement-*.wasm | head -1) /work/out/codec.wasm
          cp \$(ls -t \$D/tess_spline-*.wasm | head -1) /work/out/tess.wasm
        fi"
  if [ -z "$TARGET" ]; then
    bench "$PENV
           cargo test --release --locked -q -p pvec-testkit --test p4_6_codec_measurement -- --ignored --nocapture print_the_codec_measurement > /work/out/codec.md
           cargo bench -q -p pvec-bench --bench tess_spline > /work/out/tessellate.csv
           cat /proc/loadavg >&2"
  else
    bh_ssh "$D pull --platform $PLATFORM $NODE_IMAGE" >/dev/null
    bench_raw "$D run --rm --platform $PLATFORM -v ${MOUNT}/work -w /work -e PVEC_ROOT=/work $NODE_IMAGE sh -c 'node tools/wasi-run.mjs out/codec.wasm --ignored --nocapture print_the_codec_measurement > out/codec.md; node tools/wasi-run.mjs out/tess.wasm > out/tessellate.csv; cat /proc/loadavg >&2'"
  fi
  for F in cell.kv deps.txt codec.md tessellate.csv; do fetch "out/$F" > "$OUT/$CELL/$F"; done
  echo "done: profile $CELL in $OUT/$CELL"
  exit 0
fi

OUT=${2:?output directory}
JOB=pvec-e14-$MODE
ENTRIES=(pathological-1e3 architectural-1e3 architectural-1e5 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 architectural-1e6 spline-heavy-1e6)
STEP_ENTRIES=(${STEP_ENTRIES:-arc-seam-001 bezier-d3-001 architectural-1e3 architectural-1e5})
"$ROOT/tools/layout-bench.sh" "$JOB-layout" "$OUT" "${ENTRIES[@]}"
"$ROOT/tools/geometry-bench.sh" "$JOB-geometry" "$OUT"
"$ROOT/tools/progressive-bench.sh" "$JOB-progressive" "$OUT" "${ENTRIES[@]}" architectural-1e6+r10
"$ROOT/tools/step-compare.sh" "$JOB-step" "$OUT/step" "${STEP_ENTRIES[@]}"
[ "$MODE" = aa ] && "$ROOT/tools/aa-rules.sh" "$JOB-rules" "$OUT"
echo "done: $MODE in $OUT"
