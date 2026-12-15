#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DH=${DH:-/Users/rom/workspace/dh.sh}
HOST=${1:?host}; JOB=${2:?job}; DATA=${3:?directory of leaf-gate-real.sh output}; OUT=${4:?output directory}; shift 4
ENTRIES=("$@")
[ ${#ENTRIES[@]} -gt 0 ] || ENTRIES=(architectural-1e3 architectural-1e5 mep-1e5 industrial-1e5 huge-coordinate-1e5 spline-heavy-1e5 architectural-1e6 spline-heavy-1e6)
case $HOST in nas|mars) IMAGE=${IMAGE:-pvec-rust:1.99.1} ;; *) IMAGE=${IMAGE:-rust:1.99.1-bookworm} ;; esac
export DH_CPUS=${DH_CPUS:-3} DH_MEMORY=${DH_MEMORY:-10g}
export DH_CACHE_VOLUMES="e488-cargo:/tmp/cargo e488-target-$HOST:/tmp/target j-$JOB-data:/data"
mkdir -p "$OUT"
trap '"$DH" clean "$HOST" "$JOB" >/dev/null 2>&1 || true; "$DH" clean "$HOST" "$JOB-data" >/dev/null 2>&1 || true' EXIT
"$DH" push "$HOST" "$JOB" "$ROOT/spikes" --exclude=target
"$DH" push "$HOST" "$JOB-data" "$DATA"
"$DH" run "$HOST" "$JOB" "$IMAGE" bash -c "
set -euo pipefail
export CARGO_TARGET_DIR=/tmp/target CARGO_HOME=/tmp/cargo
cd leaf-gate && cargo test --locked 2>&1 | tail -30
cargo build --release -q --locked
M=/tmp/target/release/measure
mkdir -p /work/out
\$M header > /work/out/header.txt
A=/work/out/alts.csv; R=/work/out/reconcile.csv; S=/work/out/sweep.csv; G=/work/out/groups.csv
echo 'entry,platform,kind,arm,gap_kib,mid_ranges,mid_bytes,all_ranges,all_bytes' > \$A
echo 'entry,layout,variant,gap_kib,mid_ranges,mid_bytes,all_ranges,all_bytes,real_mid_ranges,real_mid_bytes,real_all_ranges,real_all_bytes' > \$R
\$M header | sed -n 3p > \$S
for E in ${ENTRIES[*]}; do
  echo \"== \$E\" >&2
  \$M alts \$E /data/\$E.shapes /data/\$E.vp $HOST >> \$A
  \$M reconcile \$E /data/\$E.shapes /data/\$E.vp /data >> \$R
  \$M groups \$E /data/\$E.shapes /data >> \$G
  \$M sweep \$E /data/\$E.shapes /data/\$E.vp /data >> \$S
done
\$M summary \$S > /work/out/summary.csv
"
"$DH" d "$HOST" run --rm --platform "$([ "$HOST" = local ] && echo linux/arm64 || echo linux/amd64)" -v "j-$JOB:/work" -w /work/out alpine:3.20 sh -c 'tar cf - *.csv' | tar xf - -C "$OUT"
echo "fetched into $OUT"
