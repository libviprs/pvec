#!/usr/bin/env bash
set -euo pipefail
JOB=${1:?usage: tools/e341-turn.sh JOB ARTIFACTS.tar.gz REPS OUTDIR [CELL...]}
TARBALL=${2:?artifact tarball from tools/e341-build.sh}
REPS=${3:?repetitions}
OUT=${4:?output directory}
shift 4
case $JOB in pvec-e341-*) ;; *) echo "job names start with pvec-e341- (got $JOB)" >&2; exit 2 ;; esac
ROOT=$(cd "$(dirname "$0")/.." && pwd)
WS=$(cd "$ROOT/.." && pwd)
while [ ! -x "$WS/bench-queue.sh" ] && [ "$WS" != / ]; do WS=$(dirname "$WS"); done
DH=$WS/dh.sh
BQ=$WS/bench-queue.sh
IMAGE=${E341_IMAGE:-192.168.0.10:5000/depot-rust-arm64@sha256:eb5e1d6e54b0a20d322831578fd27cfcec4452b2f33766650ddbcbbbd228707f}
VOL=$JOB
mkdir -p "$OUT"
quiet() { echo "== $1 $(date -u +%FT%TZ)"; busfactory depot buses 2>&1 | grep -E '^mercury ' || true; "$BQ" status 2>&1 || true; "$DH" d mercury ps --format '{{.Names}} {{.Image}}' 2>&1 || true; }
quiet before > "$OUT/quiet.txt"
INNER="set -euo pipefail
'$DH' d mercury volume create $VOL >/dev/null
(cd '$ROOT' && git ls-files -co --exclude-standard -z | xargs -0 tar cf -) | '$DH' d mercury run --rm -i --platform linux/arm64 --network none -v $VOL:/w alpine:3.20 tar xf - -C /w
'$DH' d mercury run --rm -i --platform linux/arm64 --network none -v $VOL:/w alpine:3.20 sh -c 'mkdir -p /w/out/e341-art && tar xzf - -C /w/out/e341-art' < '$TARBALL'
echo \"start \$(date -u +%FT%TZ)\"
rc=0
'$DH' d mercury run --rm --platform linux/arm64 --network none --pull never -u 0 --memory 8g --memory-swap 8g -v $VOL:/tmp/pvsrc -w /tmp/pvsrc '$IMAGE' bash tools/e341-measure.sh out/e341-art $REPS out/e341-res $* || rc=\$?
echo \"end \$(date -u +%FT%TZ) rc=\$rc\"
'$DH' d mercury run --rm --platform linux/arm64 --network none -v $VOL:/w alpine:3.20 tar czf - -C /w/out e341-res > '$OUT/res.tar.gz' || true
'$DH' d mercury volume rm -f $VOL >/dev/null || true
exit \$rc"
rc=0
"$BQ" run "$JOB" -- bash -c "$INNER" 2>&1 | tee "$OUT/turn.log" || rc=$?
quiet after >> "$OUT/quiet.txt"
[ -s "$OUT/res.tar.gz" ] && tar xzf "$OUT/res.tar.gz" -C "$OUT"
echo "turn $JOB rc=$rc, rows in $OUT/e341-res/rows.csv"
exit $rc
