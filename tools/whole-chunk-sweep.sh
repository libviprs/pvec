#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DH=${DH:-/Users/rom/workspace/dh.sh}
HOST=${1:?host}; JOB=${2:?job}; DATA=${3:?directory with the real-reader scratch files}; OUT=${4:?output directory}
case $HOST in nas|mars) IMAGE=${IMAGE:-pvec-rust:1.99.1} ;; *) IMAGE=${IMAGE:-rust:1.100.0-bookworm} ;; esac
export DH_CPUS=${DH_CPUS:-2} DH_MEMORY=${DH_MEMORY:-3g}
export DH_CACHE_VOLUMES="e518-cargo:/usr/local/cargo/registry e518-target-$HOST:/tmp/target j-$JOB-data:/data"
mkdir -p "$OUT"
trap '"$DH" clean "$HOST" "$JOB" >/dev/null 2>&1 || true; "$DH" clean "$HOST" "$JOB-data" >/dev/null 2>&1 || true' EXIT
"$DH" push "$HOST" "$JOB" "$ROOT" --exclude=target --exclude=.fuzz-out
"$DH" push "$HOST" "$JOB-data" "$DATA"
"$DH" run "$HOST" "$JOB" "$IMAGE" bash -c "
set -euo pipefail
export CARGO_TARGET_DIR=/tmp/target
cd spikes/whole-chunk
cargo test --locked 2>&1 | tail -8
cargo build --release -q --locked
M=/tmp/target/release/measure
mkdir -p /work/out
\$M header > /work/out/whole-chunk-sweep.csv
for E in architectural-1e5 architectural-1e6 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 spline-heavy-1e6; do
  \$M sweep \$E /data/\$E.shapes /data/\$E.vp /data /work/docs/bench >> /work/out/whole-chunk-sweep.csv
done
\$M summary /work/out/whole-chunk-sweep.csv > /work/out/whole-chunk-verdict.csv
"
"$DH" d "$HOST" run --rm --platform "$([ "$HOST" = local ] && echo linux/arm64 || echo linux/amd64)" -v "j-$JOB:/work" -w /work/out alpine:3.20 sh -c 'tar cf - *.csv' | tar xf - -C "$OUT"
echo "fetched into $OUT"
