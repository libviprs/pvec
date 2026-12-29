#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TOOLCHAIN=${1:-1.99.1}
cd "$ROOT"
out=$(mktemp -d "${TMPDIR:-/tmp}/pvec-fmt.XXXXXX")
trap 'rm -rf "$out"' EXIT
passenger=$(busfactory depot run --json --profile lint --image rust --platform amd64 --project pvec --cache-key pvec-fmt --timeout 20m --require-parcel fmt-out/fmt.tar -- bash -ec '
toolchain=$1
rustup toolchain install "$toolchain" --profile minimal -c rustfmt >/dev/null
export RUSTUP_TOOLCHAIN=$toolchain
cargo fmt --all
for d in spikes/*/; do
  if [ -f "$d/Cargo.toml" ]; then (cd "$d" && cargo fmt); fi
done
mkdir -p fmt-out
find crates tests spikes -name "*.rs" -not -path "*/target/*" | tar -cf fmt-out/fmt.tar -T -
' fmt "$TOOLCHAIN" | sed -n 's/.*"passenger":{[^}]*"id":"\([^"]*\)".*/\1/p' | head -n 1)
busfactory depot parcels fetch --output "$out" "$passenger"
tar -xf "$(find "$out" -name fmt.tar | head -n 1)" -C "$ROOT"
