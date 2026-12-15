#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DH=${DH:-/Users/rom/workspace/dh.sh}
HOST=${1:?host}; JOB=${2:?job}; OUT=${3:?output directory}; shift 3
ENTRIES=("$@")
[ ${#ENTRIES[@]} -gt 0 ] || ENTRIES=(architectural-1e3 architectural-1e5 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 architectural-1e6 spline-heavy-1e6)
case $HOST in nas|mars) IMAGE=${IMAGE:-pvec-rust:1.99.1} ;; *) IMAGE=${IMAGE:-rust:1.99.1-bookworm} ;; esac
export DH_CPUS=${DH_CPUS:-3} DH_MEMORY=${DH_MEMORY:-10g}
export DH_CACHE_VOLUMES="e488-cargo:/tmp/cargo e488-target-$HOST:/tmp/target"
mkdir -p "$OUT"
trap '"$DH" clean "$HOST" "$JOB" >/dev/null 2>&1 || true' EXIT
"$DH" push "$HOST" "$JOB" "$ROOT" --exclude=.fuzz-out
"$DH" run "$HOST" "$JOB" "$IMAGE" bash -c "
set -euo pipefail
export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo
uname -m; rustc --version
mkdir -p out
cargo bench -q --locked -p pvec-bench --bench leafgate --no-run
cargo bench -q --locked -p pvec-bench --bench leafgate -- header > out/header.txt
for E in ${ENTRIES[*]}; do
  echo \"== \$E\" >&2
  cargo bench -q --locked -p pvec-bench --bench leafgate -- prepare \$E /work/out
  grep \"^\$E,\" crates/pvec-bench/benches/corpus/viewports.csv | cut -d, -f3-6 > out/\$E.vp
  cargo bench -q --locked -p pvec-bench --bench leafgate -- blocks \$E /work/out > out/\$E.blocks.csv
  for K in 16 32 64 128; do
    PVEC_BENCH_LEAF_SUBBLOCK_BYTES=\$((K * 1024)) cargo bench -q --locked -p pvec-bench --bench leafgate -- write \$E /work/out \$K
  done
  cargo bench -q --locked -p pvec-bench --bench leafgate -- blocks \$E /work/out sb64 > out/\$E.sb64blocks.csv
  for L in plain sb16 sb32 sb64 sb128; do
    cargo bench -q --locked -p pvec-bench --bench leafgate -- reads \$E /work/out $HOST-\$(uname -m) \$L > out/\$E.\$L.rows.csv
    cat /proc/loadavg >&2
  done
  rm -f out/\$E.pvec out/\$E.sb16.pvec out/\$E.sb32.pvec out/\$E.sb64.pvec out/\$E.sb128.pvec
done
"
"$DH" d "$HOST" run --rm --platform "$([ "$HOST" = local ] && echo linux/arm64 || echo linux/amd64)" -v "j-$JOB:/work" -w /work/out alpine:3.20 sh -c 'tar cf - *.rows.csv *.other.csv *.blocks.csv *.sb64blocks.csv *.vp *.shapes' | tar xf - -C "$OUT"
echo "fetched into $OUT"
