#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DH=${DH:?set DH to the dh.sh path}
H=${1:?host}; OUT=${2:?outdir}
JOB=pvec-e351-$H-$$
case $H in mars|nas) PLAT=linux/amd64; IMAGE=pvec-rust:1.99.1 ;; *) PLAT=linux/arm64; IMAGE=rust:1.99.1-bookworm ;; esac
mkdir -p "$OUT"
trap '"$DH" clean "$H" "$JOB" >/dev/null 2>&1 || true' EXIT
"$DH" push "$H" "$JOB" "$ROOT" --exclude=.git --exclude=target >/dev/null
RUST="set -e; export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo; rustup target add wasm32-wasip1 >/dev/null 2>&1; uname -m
PVEC_PRINT_GOLDEN=1 timeout 1200 cargo test --release --locked -p pvec-facade --test issue_e23_golden -- --nocapture | grep -o '(\"[^)]*)' > /work/.native.txt
timeout 1200 cargo test --release --locked -p pvec-facade --test issue_e23_golden --target wasm32-wasip1 --no-run
mkdir -p /work/.out && cp \$(ls -t /tmp/target/wasm32-wasip1/release/deps/issue_e23_golden-*.wasm | head -1) /work/.out/golden.wasm
timeout 1200 cargo test --release --locked -p pvec-facade --test issue_e44_pages --target wasm32-wasip1 --no-run
cp \$(ls -t /tmp/target/wasm32-wasip1/release/deps/issue_e44_pages-*.wasm | head -1) /work/.out/pages.wasm"
"$DH" run "$H" "$JOB" "$IMAGE" sh -c "$RUST"
"$DH" run "$H" "$JOB" node:22-bookworm-slim sh -c "PVEC_ROOT=/work PVEC_PRINT_GOLDEN=1 timeout 600 node tools/wasi-run.mjs /work/.out/golden.wasm --nocapture | grep -o '(\"[^)]*)' > /work/.wasm.txt; cat /work/.native.txt; echo ==; cat /work/.wasm.txt" | awk -v o="$OUT" '/^==$/{f=1;next}{print > (f ? o"/wasm.txt" : o"/native.txt")}'
"$DH" run "$H" "$JOB" node:22-bookworm-slim sh -c "PVEC_ROOT=/work timeout 600 node tools/wasi-run.mjs /work/.out/pages.wasm --nocapture | grep -o 'PVEC_PAGES [0-9]* [0-9]*' | cut -d' ' -f2,3 > /work/.pages.txt; cat /work/.pages.txt" > "$OUT/pages.txt"
echo "wrote $OUT/native.txt, $OUT/wasm.txt and $OUT/pages.txt"
"$DH" run "$H" "$JOB" "$IMAGE" sh -c "set -e; export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo; mkdir -p /work/.cmp && cp /work/.native.txt /work/.cmp/native.txt && cp /work/.wasm.txt /work/.cmp/wasm.txt && cp /work/.pages.txt /work/.cmp/pages.txt
PVEC_E44_DIR=/work/.cmp timeout 1200 cargo test --locked -p pvec-wasm --test issue_e44_parity -- --ignored issue_351"
