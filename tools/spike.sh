#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TOOLCHAIN=${TOOLCHAIN:-1.99.1}
cd "$ROOT"
exec busfactory depot run --profile unit-test --image rust --platform amd64 --project pvec --cache-key pvec-spike --cwd "spikes/$1" --timeout 40m -- bash -ec '
toolchain=$1
rustup toolchain install "$toolchain" --profile minimal -c rustfmt -c clippy -t wasm32-unknown-unknown >/dev/null
export RUSTUP_TOOLCHAIN=$toolchain
uname -m
eval "$2"
' spike "$TOOLCHAIN" "$2"
