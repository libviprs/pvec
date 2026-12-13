#!/bin/sh
set -eu
CARGO_TARGET_DIR="${1:-/target/old-reader}" cargo build --release --manifest-path tools/compat-old-reader/Cargo.toml
