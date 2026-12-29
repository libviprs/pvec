#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
MSRV=$(sed -n 's/^rust-version *= *"\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)
cd "$ROOT"
exec busfactory depot run --profile unit-test --image rust --platform amd64 --project pvec --cache-key pvec-msrv --timeout 40m -- bash -ec '
toolchain=$1
rustup toolchain install "$toolchain" --profile minimal >/dev/null
export RUSTUP_TOOLCHAIN=$toolchain
rustc --version; uname -m
shift
cargo test --workspace --locked "$@"
' msrv "$MSRV" "$@"
