#!/usr/bin/env bash
# Issue #351 (E4.4): the corpus digests of issue_e23_golden_corpus (it includes the 1e5 spline-heavy entry), native on
# one host and as a release build for wasm32-wasip1 under node 22's WASI, in containers only.
#
#   tools/e44-corpus.sh <host> <outdir>      host: mars | nas | mercury | local (see `$DH hosts`)
#   DH must name the dh.sh wrapper that runs containers on a host (required, no default)
#
# Leaves <outdir>/corpus-<arch>.txt (arm64 or amd64, by the host) and <outdir>/corpus-wasm32-<arch>.txt (the wasm32
# build, run on that host). Run it on an arm64 host and on an amd64 host into the same <outdir>, then check with
#   PVEC_E44_DIR=<outdir> cargo test -p pvec-wasm --test issue_e44_corpus -- --ignored
# Nothing here times anything.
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
