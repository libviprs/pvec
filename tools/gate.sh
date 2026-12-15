#!/usr/bin/env bash
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
NAS_SH=${NAS_SH:-$ROOT/../tools/nas.sh}
IMAGE=${1:-pvec-rust:1.99.1}
shift || true
NAME=${GATE_NAME:-pvec-gate-$$}

trap '"$NAS_SH" clean "$NAME" >/dev/null 2>&1 || true' EXIT
"$NAS_SH" push "$ROOT" "$NAME"
"$NAS_SH" run "$NAME" "$IMAGE" "
set -e
export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo
rustc --version; uname -m
tools/exponent-check.sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
tools/compat-old-reader.sh /tmp/old-reader
export PVEC_OLD_READER=/tmp/old-reader/release/compat-old-reader
cargo test --workspace --locked $*
for d in spikes/*/; do
  echo == spike \$d
  (cd \$d && cargo fmt -- --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked)
done
echo '== the geometry crate and the container reader build for wasm32 (pure Rust, no file or network access)'
cargo build -p pvec-geometry -p pvec-container --target wasm32-unknown-unknown --locked
"
