#!/usr/bin/env bash
# Issue #351 (E4.4): native against wasm32-wasip1 digests, on one host, in containers only.
#
#   tools/e44-parity.sh <host> <outdir>      host: mars | nas | mercury | local (see `$DH hosts`)
#   DH must name the dh.sh wrapper that runs containers on a host (required, no default)
#
# Runs the issue_e23_golden table natively, then builds it for wasm32-wasip1 (release) and runs it under node 22's
# WASI in a second container, and leaves native.txt and wasm.txt in <outdir> for crates/pvec-wasm/tests/issue_e44_parity.rs
# (PVEC_E44_DIR=<outdir>). The last step runs the parity comparison itself with `--ignored`, because the test is
# ignored in a plain `cargo test` (it needs these files). Every step has a timeout. Nothing here times anything.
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
mkdir -p /work/.out && cp \$(ls -t /tmp/target/wasm32-wasip1/release/deps/issue_e23_golden-*.wasm | head -1) /work/.out/golden.wasm"
"$DH" run "$H" "$JOB" "$IMAGE" sh -c "$RUST"
"$DH" run "$H" "$JOB" node:22-bookworm-slim sh -c "PVEC_ROOT=/work PVEC_PRINT_GOLDEN=1 timeout 600 node tools/wasi-run.mjs /work/.out/golden.wasm --nocapture | grep -o '(\"[^)]*)' > /work/.wasm.txt; cat /work/.native.txt; echo ==; cat /work/.wasm.txt" | awk -v o="$OUT" '/^==$/{f=1;next}{print > (f ? o"/wasm.txt" : o"/native.txt")}'
echo "wrote $OUT/native.txt and $OUT/wasm.txt"
"$DH" run "$H" "$JOB" "$IMAGE" sh -c "set -e; export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo; mkdir -p /work/.cmp && cp /work/.native.txt /work/.cmp/native.txt && cp /work/.wasm.txt /work/.cmp/wasm.txt
PVEC_E44_DIR=/work/.cmp timeout 1200 cargo test --locked -p pvec-wasm --test issue_e44_parity -- --ignored issue_351_native_and_wasm32"
