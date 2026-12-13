#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DH=${DH:?set DH to the dh.sh path}
H=${1:?host}; OUT=${2:?outdir}
JOB=pvec-e413c-$H-$$
case $H in mars|nas) A=amd64; IMAGE=pvec-rust:1.99.1 ;; *) A=arm64; IMAGE=rust:1.99.1-bookworm ;; esac
mkdir -p "$OUT"
trap '"$DH" clean "$H" "$JOB" >/dev/null 2>&1 || true' EXIT
"$DH" push "$H" "$JOB" "$ROOT" --exclude=.git --exclude=target >/dev/null
RUST="set -e; export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo; rustup target add wasm32-wasip1 >/dev/null 2>&1; find crates -name '*.rs' -exec touch {} +
PVEC_PRINT_CORPUS=1 timeout 1200 cargo test --release --locked -p pvec-bench --test issue_413_corpus_digests -- --nocapture | grep -o 'PVEC_OBS [a-z0-9-]*/[a-z]* 0x[0-9a-f]*' > /work/.native.txt
timeout 1200 cargo test --release --locked -p pvec-bench --test issue_413_corpus_digests --target wasm32-wasip1 --no-run
mkdir -p /work/.out && cp \$(ls -t /tmp/target/wasm32-wasip1/release/deps/issue_413_corpus_digests-*.wasm | head -1) /work/.out/corpus.wasm"
"$DH" run "$H" "$JOB" "$IMAGE" sh -c "$RUST"
"$DH" run "$H" "$JOB" node:22-bookworm-slim sh -c "PVEC_ROOT=/work PVEC_PRINT_CORPUS=1 timeout 600 node tools/wasi-run.mjs /work/.out/corpus.wasm --nocapture | grep -o 'PVEC_OBS [a-z0-9-]*/[a-z]* 0x[0-9a-f]*' > /work/.wasm.txt; cat /work/.native.txt; echo ==; cat /work/.wasm.txt" | awk -v o="$OUT" -v a="$A" '/^==$/{f=1;next}{print > (f ? o"/wasm-"a".txt" : o"/native-"a".txt")}'
echo "wrote $OUT/native-$A.txt and $OUT/wasm-$A.txt"
