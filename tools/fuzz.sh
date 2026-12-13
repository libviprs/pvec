#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
HOST=mercury
SECONDS_PER_TARGET=300
FEATURES=""
KEEP_CORPUS=0
DROP_TOOLS=0
TARGETS=()
while [ $# -gt 0 ]; do
  case $1 in
    --host) HOST=$2; shift 2 ;;
    --seconds) SECONDS_PER_TARGET=$2; shift 2 ;;
    --no-checksum-gate) FEATURES="--features no-checksum-gate"; shift ;;
    --keep-corpus) KEEP_CORPUS=1; shift ;;
    --drop-tools) DROP_TOOLS=1; shift ;;
    -h|--help)
      cat <<'USAGE'
tools/fuzz.sh [--host mars|nas|mercury|jupiter] [--seconds N] [--no-checksum-gate] [--keep-corpus] [--drop-tools] [TARGET ...]
Runs in rust:1.99.1-bookworm. Nightly and cargo-fuzz are installed at run time into the volume pvec-fuzz-tool.
USAGE
      exit 0 ;;
    -*) echo "fuzz.sh: unknown option $1" >&2; exit 64 ;;
    *) TARGETS+=("$1"); shift ;;
  esac
done
[ ${#TARGETS[@]} -gt 0 ] || TARGETS=(fuzz_header fuzz_directory_traversal fuzz_immediate_blocks fuzz_advanced_blocks fuzz_decompress_boundary fuzz_component_streams fuzz_raster_index fuzz_raster_headers fuzz_raster_plan fuzz_raster_archive fuzz_spill_writer fuzz_calibration fuzz_fill_paint fuzz_scene_plan fuzz_source_revision fuzz_vector_plan fuzz_budget_walk fuzz_identity_blocks fuzz_id_map fuzz_identity_carry fuzz_leaf_subblocks)

case $HOST in
  mars)    SSH=(ssh -o BatchMode=yes -o LogLevel=ERROR devshell@192.168.0.100); DOCKER=docker; PLATFORM=linux/amd64; MEM=6g; DCFG=/work/nas-work/.docker-config-fuzz ;;
  nas)     SSH=(ssh -o BatchMode=yes -o LogLevel=ERROR rom@192.168.0.10);       DOCKER=docker; PLATFORM=linux/amd64; MEM=6g; DCFG='~/workspace/nas-work/.docker-config-fuzz' ;;
  mercury) SSH=(ssh -o BatchMode=yes -o LogLevel=ERROR mercury);                DOCKER=/opt/homebrew/bin/docker; PLATFORM=linux/arm64; MEM=5g ;;
  jupiter) SSH=();                                                              DOCKER=docker; PLATFORM=linux/arm64; MEM=4g ;;
  *) echo "fuzz.sh: unknown host $HOST" >&2; exit 64 ;;
esac

RUN=${RUN_ID:-fz$(date +%m%d%H%M%S)-$$}
SRC_VOL=pvec-fuzz-src-$RUN
OUT_VOL=pvec-fuzz-out-$RUN
CORPUS_VOL=${CORPUS_VOL:-pvec-fuzz-corpus}
IMAGE=rust:1.99.1-bookworm
TOOL_VOL=${TOOL_VOL:-pvec-fuzz-tool}
OUT=$ROOT/.fuzz-out/$RUN/$HOST
mkdir -p "$OUT"

d() {
  if [ ${#SSH[@]} -eq 0 ]; then "$DOCKER" "$@"; else
    local q; q=$(printf '%q ' "$DOCKER" "$@"); "${SSH[@]}" "${DCFG:+DOCKER_CONFIG=$DCFG }$q"
  fi
}

cleanup() {
  d volume rm "$SRC_VOL" "$OUT_VOL" >/dev/null 2>&1 || true
  [ "$KEEP_CORPUS" = 1 ] || d volume rm "$CORPUS_VOL" >/dev/null 2>&1 || true
  [ "$DROP_TOOLS" = 0 ] || d volume rm "$TOOL_VOL" >/dev/null 2>&1 || true
}
trap cleanup EXIT

d volume create "$SRC_VOL" >/dev/null
d volume create "$OUT_VOL" >/dev/null
d volume create "$CORPUS_VOL" >/dev/null
d volume create "$TOOL_VOL" >/dev/null
tar -C "$ROOT" --exclude=target --exclude=.git --exclude=.fuzz-out --exclude=fuzz/target --exclude=fuzz/corpus --exclude=fuzz/artifacts -cf - . |
  d run --rm --pull never -i --platform "$PLATFORM" -v "$SRC_VOL":/src "$IMAGE" tar -xf - -C /src

echo "[$HOST] toolchain in volume $TOOL_VOL ($IMAGE, $PLATFORM)"
d run --rm --pull never --platform "$PLATFORM" -v "$TOOL_VOL":/tool "$IMAGE" sh -c '
  set -e
  export RUSTUP_HOME=/tool/rustup CARGO_HOME=/tool/cargo-home
  [ -d /tool/rustup/toolchains ] || cp -a /usr/local/rustup/. /tool/rustup/
  mkdir -p /tool/cargo-home /tool/bin
  [ -d /tool/cargo-home/bin ] || cp -a /usr/local/cargo/bin /tool/cargo-home/bin
  rustup toolchain list | grep -q nightly || rustup toolchain install nightly --profile minimal --component rust-src
  [ -x /tool/bin/cargo-fuzz ] || cargo install cargo-fuzz --locked --root /tool
' >"$OUT/tool-install.log" 2>&1 || { tail -n 20 "$OUT/tool-install.log" >&2; exit 1; }

for T in "${TARGETS[@]}"; do
  echo "[$HOST] $T for ${SECONDS_PER_TARGET}s ($PLATFORM${FEATURES:+, no-checksum-gate})"
  d run --rm --pull never --platform "$PLATFORM" --memory "$MEM" ${FUZZ_CPUS:+--cpus "$FUZZ_CPUS"} \
    -v "$SRC_VOL":/src -v "$OUT_VOL":/out -v "$CORPUS_VOL":/corpus -v "$TOOL_VOL":/tool "$IMAGE" sh -c "
      set -e
      export RUSTUP_HOME=/tool/rustup PATH=/tool/bin:\$PATH CARGO_TARGET_DIR=/out/target CARGO_HOME=/tool/cargo-home
      cd /src
      cargo run --release -q -p pvec-fuzz --bin seed-corpus -- /out/seed > /out/seed.txt
      mkdir -p /corpus/$T /out/artifacts/$T
      cp -n /out/seed/$T/* /corpus/$T/ 2>/dev/null || true
      echo corpus-before \$(ls /corpus/$T | wc -l)
      cd fuzz
      cargo +nightly fuzz run $FEATURES $T /corpus/$T -- \
        -max_total_time=$SECONDS_PER_TARGET -rss_limit_mb=2560 -timeout=10 -print_final_stats=1 \
        -artifact_prefix=/out/artifacts/$T/ 2>&1 | tail -n 40
      echo corpus-after \$(ls /corpus/$T | wc -l)
    " 2>&1 | tee "$OUT/$T.log" | grep -E "^\[|corpus-|stat::|ERROR|crash|oom|timeout|SUMMARY" || true
done

d run --rm --pull never --platform "$PLATFORM" -v "$OUT_VOL":/out "$IMAGE" sh -c 'cd /out && cat seed.txt; tar -cf - artifacts' | tar -C "$OUT" -xf - 2>/dev/null || true
echo "[$HOST] logs and artifacts in $OUT"
