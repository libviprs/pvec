#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TOOLCHAIN=${1:-1.99.1}
shift || true
cd "$ROOT"
exec busfactory depot run --profile unit-test --image rust --platform amd64 --project pvec --cache-key pvec-gate --timeout 60m --env PVEC_GATE_REQUIRE_HDF5="${PVEC_GATE_REQUIRE_HDF5:-0}" -- bash -ec '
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
failed=
notrun=
have_hdf5=0
if [ -f "${HDF5_DIR:-/nonexistent}/include/hdf5.h" ] || [ -f /usr/include/hdf5.h ] || [ -f /usr/include/hdf5/serial/hdf5.h ] || pkg-config --exists hdf5 2>/dev/null; then have_hdf5=1; fi
for d in spikes/*/; do
  echo "== spike $d"
  if [ "$d" = spikes/step-hdf/ ] && [ "$have_hdf5" = 0 ]; then
    echo "needs busfactory#874: $d not run, no libhdf5 headers in this image"
    notrun="$notrun $d"
    continue
  fi
  if ! (cd "$d" && cargo fmt -- --check && cargo clippy --all-targets --locked -- -D warnings && cargo test --locked); then
    echo "FAILED $d"
    failed="$failed $d"
  fi
done
echo "== the geometry crate and the container reader build for wasm32 (pure Rust, no file or network access)"
if ! cargo build -p pvec-geometry -p pvec-container --target wasm32-unknown-unknown --locked; then
  echo "FAILED the wasm32 build"
  failed="$failed wasm32-build"
fi
echo "== gate summary"
for d in $notrun; do echo "needs busfactory#874: $d not run, no libhdf5 headers in this image"; done
for d in $failed; do echo "FAILED $d"; done
if [ -n "$notrun" ] && [ "${PVEC_GATE_REQUIRE_HDF5:-0}" = 1 ]; then
  echo "FAILED PVEC_GATE_REQUIRE_HDF5=1 and the hdf5 spike did not run"
  failed="$failed require-hdf5"
fi
if [ -n "$failed" ]; then exit 1; fi
if [ -n "$notrun" ]; then echo "gate passed, but NOT RUN:$notrun (needs busfactory#874)"; else echo "gate passed, every step ran"; fi
' gate "$TOOLCHAIN" "$@"
