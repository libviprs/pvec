#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DH=${DH:?set DH to the dh.sh path}
H=${1:?host}; OUT=${2:?outdir}
JOB=pvec-e351c-$H-$$
case $H in mars|nas) ARCH=amd64; IMAGE=pvec-rust:1.99.1 ;; *) ARCH=arm64; IMAGE=rust:1.99.1-bookworm ;; esac
mkdir -p "$OUT"
trap '"$DH" clean "$H" "$JOB" >/dev/null 2>&1 || true' EXIT
"$DH" push "$H" "$JOB" "$ROOT" --exclude=.git --exclude=target >/dev/null
T=issue_e23_golden_corpus
RUST="set -e; export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo; rustup target add wasm32-wasip1 >/dev/null 2>&1; uname -m
PVEC_PRINT_GOLDEN=1 timeout 1800 cargo test --release --locked -p pvec-bench --test $T -- --nocapture | grep -o '(\"[^)]*)' > /work/.native.txt
timeout 1800 cargo test --release --locked -p pvec-bench --test $T --target wasm32-wasip1 --no-run
mkdir -p /work/.out && cp \$(ls -t /tmp/target/wasm32-wasip1/release/deps/$T-*.wasm | head -1) /work/.out/corpus.wasm"
"$DH" run "$H" "$JOB" "$IMAGE" sh -c "$RUST"
"$DH" run "$H" "$JOB" node:22-bookworm-slim sh -c "PVEC_ROOT=/work PVEC_PRINT_GOLDEN=1 timeout 1800 node tools/wasi-run.mjs /work/.out/corpus.wasm --nocapture | grep -o '(\"[^)]*)' > /work/.wasm.txt; cat /work/.native.txt; echo ==; cat /work/.wasm.txt" | awk -v n="$OUT/corpus-$ARCH.txt" -v w="$OUT/corpus-wasm32-$ARCH.txt" '/^==$/{f=1;next}{print > (f ? w : n)}'
echo "wrote $OUT/corpus-$ARCH.txt and $OUT/corpus-wasm32-$ARCH.txt"
