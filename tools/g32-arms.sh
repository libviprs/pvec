#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DH=${DH:-/Users/rom/workspace/dh.sh}
QUEUE=${BENCH_QUEUE:-/Users/rom/workspace/bench-queue.sh}
STAGE=${G32_STAGE:?G32_STAGE names an empty scratch directory}
IMAGE=${RUST_IMAGE:-rust:1.99.1-bookworm}
P8_COMMIT=2439e1c
E14_COMMIT=c7650a9
MAIN_COMMIT=${G32_MAIN:-fc956d7}
ARMS="$P8_COMMIT $E14_COMMIT main-old-geometry"
USAGE="usage: G32_STAGE=dir tools/g32-arms.sh stage | build | ship | run | collect OUTDIR"
cmd=${1:?$USAGE}

commit_of() {
  case $1 in
    main-old-geometry) git -C "$ROOT" rev-parse "$MAIN_COMMIT" ;;
    *) git -C "$ROOT" rev-parse "$1" ;;
  esac
}

case $cmd in
  stage)
    for A in $ARMS; do
      mkdir -p "$STAGE/src/$A"
      git -C "$ROOT" archive "$(commit_of "$A")" | tar x -C "$STAGE/src/$A"
    done
    git -C "$ROOT" show "$P8_COMMIT:crates/pvec-bench/benches/geometry.rs" > "$STAGE/src/main-old-geometry/crates/pvec-bench/benches/geometry.rs"
    ;;
  build)
    "$DH" push local pvec-g32-build "$STAGE/src"
    DH_CPUS=${DH_CPUS:-2} DH_MEMORY=${DH_MEMORY:-3g} DH_CACHE_VOLUMES="pvec-g32-cargo:/usr/local/cargo/registry" \
      "$DH" run local pvec-g32-build "$IMAGE" sh -c '
        set -e
        for A in '"$ARMS"'; do
          (cd /work/$A && CARGO_TARGET_DIR=/work/.t/$A cargo bench --locked -q --no-run -p pvec-bench --bench geometry 2>&1 | tail -5
           cp "$(ls -t /work/.t/$A/release/deps/geometry-* | grep -v "\.d$" | head -1)" /work/$A/geometry-bin)
        done
        rm -rf /work/.t'
    ;;
  ship)
    mkdir -p "$STAGE/ship"
    "$DH" d local run --rm -v j-pvec-g32-build:/v alpine:3.20 sh -c 'cd /v && tar c */geometry-bin */crates/pvec-bench/benches/corpus/corpus.lock.json' | tar x -C "$STAGE/ship"
    "$DH" push mercury pvec-g32-arms "$STAGE/ship"
    ;;
  run)
    "$QUEUE" dh pvec-g32-arms "$IMAGE" sh -c '
      mkdir -p /work/out
      uname -m | tee /work/out/arch.txt; uname -r > /work/out/kernel.txt; rustc --version | tee /work/out/rustc.txt
      for A in '"$ARMS"'; do
        F=/work/out/$A.load
        S=0; while [ $(cut -d" " -f1 /proc/loadavg | cut -d. -f1) -ge 2 ] && [ $S -lt 90 ]; do sleep 10; S=$((S+1)); done
        echo "start $(date +%s)" > $F
        ( while :; do echo "sample $(date +%s) $(cut -d" " -f1 /proc/loadavg)" >> $F; sleep 10; done ) &
        LS=$!
        (cd /work/$A/crates/pvec-bench && /work/$A/geometry-bin run linux-aarch64 mercury > /work/out/$A.rows.csv)
        kill $LS; echo "end $(date +%s)" >> $F
      done'
    ;;
  collect)
    OUT=${2:?$USAGE}
    RUSTC=$("$DH" d mercury run --rm -v j-pvec-g32-arms:/v alpine:3.20 cat /v/out/rustc.txt | tr ' ,' '_;')
    REMOTE() { "$DH" d mercury run --rm -v j-pvec-g32-arms:/v alpine:3.20 sh -c "cat /v/out/$1 2>/dev/null || echo not_recorded" | tr ' ' '_'; }
    ARCH=$(REMOTE arch.txt)
    KERNEL=$(REMOTE kernel.txt)
    for A in $ARMS; do
      mkdir -p "$OUT/$A"
      "$DH" d mercury run --rm -v j-pvec-g32-arms:/v alpine:3.20 cat "/v/out/$A.rows.csv" > "$OUT/$A/geometry.rows.csv"
      "$DH" d mercury run --rm -v j-pvec-g32-arms:/v alpine:3.20 cat "/v/out/$A.load" > "$OUT/$A/load.samples"
      {
        echo "commit=$(commit_of "$A")"
        echo "host=mercury"
        echo "image=$IMAGE"
        echo "rustc=$RUSTC"
        echo "dirty=false"
        echo "profile=release"
        [ "$A" = main-old-geometry ] && echo "overlay=crates/pvec-bench/benches/geometry.rs from $P8_COMMIT"
        echo "arch=$ARCH"
        echo "cpu=not_recorded"
        echo "kernel=$KERNEL"
        echo "emulated=not_recorded"
      } > "$OUT/$A/run.kv"
    done
    ;;
  *) echo "$USAGE" >&2; exit 2 ;;
esac
