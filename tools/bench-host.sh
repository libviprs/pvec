BH_NAME=${1:?job name}
case $BH_NAME in pvec-e*|pvec-g*) ;; *) echo "job names start with pvec-e or pvec-g (got $BH_NAME)" >&2; exit 2 ;; esac
D=/opt/homebrew/bin/docker
PLATFORM=linux/arm64; PLAT=linux-aarch64; MOUNT="$BH_NAME:"
RUST_IMAGE=${RUST_IMAGE:-pvec-rust:1.99.1}
BENCH_QUEUE=${BENCH_QUEUE:-/Users/rom/workspace/bench-queue.sh}
BH_TIMEOUT=${BH_TIMEOUT:-3000}
BH_SLOT=

bh_pins() {
  local root=$1 cpu
  cpu=$(bh_ssh "sysctl -n machdep.cpu.brand_string" 2>/dev/null | tr ' ,' '_;')
  PIN_ENV="export PVEC_PIN_COMMIT=$(git -C "$root" rev-parse HEAD)$(git -C "$root" diff --quiet HEAD -- . || echo -dirty)
    PVEC_PIN_LOCK_HASH=$(shasum -a 256 "$root/Cargo.lock" | cut -c1-16)
    PVEC_PIN_FEATURES=${BH_FEATURES:-default}
    PVEC_PIN_CORPUS_DIGEST=$(shasum -a 256 "$root/crates/pvec-bench/benches/corpus/corpus.lock.json" | cut -c1-16)
    PVEC_PIN_CPU=${cpu:-unknown}
    PVEC_PIN_RUSTC=\$(rustc --version | tr ' ,' '_;') PVEC_PIN_KERNEL=\$(uname -sr | tr ' ,' '_;')
    export PVEC_PIN_COMMIT PVEC_PIN_LOCK_HASH PVEC_PIN_FEATURES PVEC_PIN_CORPUS_DIGEST PVEC_PIN_CPU PVEC_PIN_RUSTC PVEC_PIN_KERNEL"
}

host_push() {
  bh_pins "$1"
  bh_ssh "$D image inspect $RUST_IMAGE" >/dev/null 2>&1 || { echo "the image $RUST_IMAGE is not on mercury: the image bootstrap builds it" >&2; return 1; }
  bh_ssh "$D volume create $BH_NAME" >/dev/null
  (cd "$1" && git ls-files -co --exclude-standard -z | xargs -0 tar cf -) | bh_ssh "$D run --rm -i --platform $PLATFORM -v $BH_NAME:/work alpine:3.20 sh -c 'tar xf - -C /work && mkdir -p /work/out'"
}

slot_take() {
  local waited=0 got
  while :; do
    got=$(bh_ssh 'mkdir ~/.pvslot1 2>/dev/null && echo 1 || { mkdir ~/.pvslot2 2>/dev/null && echo 2; }' || true)
    [ -n "$got" ] && { BH_SLOT=$got; return 0; }
    [ $waited -ge 3600 ] && { echo "no build slot on mercury after an hour" >&2; return 1; }
    sleep 30; waited=$((waited + 30))
    [ $((waited % 600)) -eq 0 ] && echo "still waiting for a build slot ($waited s)" >&2
  done
}

slot_release() { [ -z "$BH_SLOT" ] || bh_ssh "rmdir ~/.pvslot$BH_SLOT" 2>/dev/null || true; BH_SLOT=; }

bh_ssh() { ssh -o BatchMode=yes -o LogLevel=ERROR mercury "$@"; }

bh_run() {
  local b
  b=$(printf '%s\n%s\n' "$PIN_ENV" "$1" | base64 | tr -d '\n')
  bh_ssh "$D run --rm --platform $PLATFORM -v ${MOUNT}/work -w /work -e CARGO_TARGET_DIR=/work/.target -e CARGO_HOME=/work/.cargo $RUST_IMAGE sh -c 'echo $b | base64 -d > /tmp/bh.sh; timeout $BH_TIMEOUT sh /tmp/bh.sh'"
}

rust() { slot_take || return 1; local rc=0; bh_run "$1" || rc=$?; slot_release; return $rc; }

load_wrap() {
  local f=${BH_LOAD_FILE:-/work/out/load.samples} n=${BH_LOAD_INTERVAL:-10} p=${BH_LOADAVG:-/proc/loadavg}
  printf '%s\n' "mkdir -p \$(dirname $f); S=0; while [ \$(cut -d' ' -f1 $p | cut -d. -f1) -ge 2 ] && [ \$S -lt 90 ]; do sleep 10; S=\$((S+1)); done; echo \"start \$(date +%s)\" > $f
( while :; do echo \"sample \$(date +%s) \$(cut -d' ' -f1 $p)\" >> $f; sleep $n; done ) & LS=\$!
trap 'kill \$LS 2>/dev/null; echo \"end \$(date +%s)\" >> $f' EXIT
$1"
}

bench() {
  local wrapped
  wrapped=$(load_wrap "$1")
  if [ "${BENCH_HELD:-}" = 1 ]; then bh_run "$wrapped"; else
    export -f bh_ssh bh_run; export D PLATFORM MOUNT RUST_IMAGE BH_TIMEOUT PIN_ENV
    "$BENCH_QUEUE" run "$BH_NAME" -- bash -c 'bh_run "$0"' "$wrapped"
  fi
}

bench_raw() {
  if [ "${BENCH_HELD:-}" = 1 ]; then bh_ssh "$1"; else
    export -f bh_ssh
    "$BENCH_QUEUE" run "$BH_NAME" -- bash -c 'bh_ssh "$0"' "$1"
  fi
}

fetch() {
  bh_ssh "$D run --rm --platform $PLATFORM -v ${MOUNT}/vol alpine:3.20 sh -c 'cat /vol/$1'"
}

host_cleanup() {
  slot_release
  bh_ssh "$D volume rm -f $BH_NAME" >/dev/null 2>&1 || true
}
