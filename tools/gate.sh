#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TOOLCHAIN=${1:-1.99.1}
shift || true
cd "$ROOT"
exec busfactory depot run --profile unit-test --image rust --platform amd64 --project pvec --cache-key pvec-gate --timeout 60m -- bash -ec '
toolchain=$1
shift
rustup toolchain install "$toolchain" --profile minimal -c rustfmt -c clippy -t wasm32-unknown-unknown >/dev/null
export RUSTUP_TOOLCHAIN=$toolchain
rustc --version; uname -m
tools/exponent-check.sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
tools/compat-old-reader.sh /tmp/old-reader
export PVEC_OLD_READER=/tmp/old-reader/release/compat-old-reader
cargo test --workspace --locked "$@"
for d in spikes/*/; do
  echo "== spike $d"
  (cd "$d" && cargo fmt -- --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked)
done
echo "== the geometry crate and the container reader build for wasm32 (pure Rust, no file or network access)"
cargo build -p pvec-geometry -p pvec-container --target wasm32-unknown-unknown --locked
' gate "$TOOLCHAIN" "$@"
