# Sourced by the benchmark drivers (tools/layout-bench.sh, geometry-bench.sh, progressive-bench.sh, step-compare.sh).
# MERCURY only (native arm64, Colima): every number is taken there, one job at a time, through the bench queue
# (/Users/rom/workspace/bench-queue.sh). Nothing runs on a host but ssh, docker and tar, and nothing here is called
# from tools/gate.sh, a hook or a workflow.
#
#   . tools/bench-host.sh JOB      JOB starts with pvec-e (the queue ticket, the volume and the pins' name)
#
# sets D PLATFORM PLAT MOUNT RUST_IMAGE, and defines
#   host_push ROOT   a named volume with the tree (git ls-files) at /work, /work/out made
#   rust 'cmd'       build, prepare, pin: takes a build slot (mkdir ~/.pvslot1|2 on mercury, released after) and runs
#                    cmd in the Rust image; nothing that times anything goes here
#   bench 'cmd'      the measurement: waits for its turn in the bench queue, runs cmd in the Rust image, releases.
#                    BENCH_HELD=1 says the caller holds the turn already
#   bench_raw 'host cmd'  the same turn for a command that is not the Rust image (the OCCT reader)
#   fetch FILE       prints a file of the volume
#   host_cleanup     removes the volume and a held slot (call it from a trap)
# Every command sees the pins as PVEC_PIN_COMMIT, _LOCK_HASH, _RUSTC, _FEATURES, _CORPUS_DIGEST, _KERNEL and _CPU,
# which `harness pin` writes into every row. BH_FEATURES names the feature flags (default: default).
# Every container command runs under timeout BH_TIMEOUT seconds (default 3000).
BH_NAME=${1:?job name}
case $BH_NAME in pvec-e*) ;; *) echo "job names start with pvec-e (got $BH_NAME)" >&2; exit 2 ;; esac
D=/opt/homebrew/bin/docker
PLATFORM=linux/arm64; PLAT=linux-aarch64; MOUNT="$BH_NAME:"
RUST_IMAGE=${RUST_IMAGE:-pvec-rust:1.99.1}   # arm64 build of the image, with libhdf5; RUST_IMAGE=rust:1.99.1-bookworm if a driver needs none
BENCH_QUEUE=${BENCH_QUEUE:-/Users/rom/workspace/bench-queue.sh}
BH_TIMEOUT=${BH_TIMEOUT:-3000}
BH_SLOT=

bh_pins() { # the pins that the host side knows; the container adds the compiler and the kernel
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

host_push() { # host_push ROOT
  bh_pins "$1"
  bh_ssh "$D image inspect $RUST_IMAGE" >/dev/null 2>&1 || { echo "the image $RUST_IMAGE is not on mercury: the image bootstrap builds it" >&2; return 1; }
  bh_ssh "$D volume create $BH_NAME" >/dev/null
  (cd "$1" && git ls-files -co --exclude-standard -z | xargs -0 tar cf -) | bh_ssh "$D run --rm -i --platform $PLATFORM -v $BH_NAME:/work alpine:3.20 sh -c 'tar xf - -C /work && mkdir -p /work/out'"
}

slot_take() { # waits up to an hour for one of the two build slots; says so every ten minutes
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

bh_run() { # bh_run 'cmd': the script goes over as base64, so newlines and quotes survive ssh, zsh and sh
  local b
  b=$(printf '%s\n%s\n' "$PIN_ENV" "$1" | base64 | tr -d '\n')
  bh_ssh "$D run --rm --platform $PLATFORM -v ${MOUNT}/work -w /work -e CARGO_TARGET_DIR=/work/.target -e CARGO_HOME=/work/.cargo $RUST_IMAGE sh -c 'echo $b | base64 -d > /tmp/bh.sh; timeout $BH_TIMEOUT sh /tmp/bh.sh'"
}

rust() { slot_take || return 1; local rc=0; bh_run "$1" || rc=$?; slot_release; return $rc; }

bench() {
  if [ "${BENCH_HELD:-}" = 1 ]; then bh_run "$1"; else
    export -f bh_ssh bh_run; export D PLATFORM MOUNT RUST_IMAGE BH_TIMEOUT PIN_ENV
    "$BENCH_QUEUE" run "$BH_NAME" -- bash -c 'bh_run "$0"' "$1"
  fi
}

bench_raw() { # a docker command on mercury that is a measurement but not in the Rust image
  if [ "${BENCH_HELD:-}" = 1 ]; then bh_ssh "$1"; else
    export -f bh_ssh
    "$BENCH_QUEUE" run "$BH_NAME" -- bash -c 'bh_ssh "$0"' "$1"
  fi
}

fetch() { # fetch PATH-IN-TREE
  bh_ssh "$D run --rm --platform $PLATFORM -v ${MOUNT}/vol alpine:3.20 sh -c 'cat /vol/$1'"
}

host_cleanup() {
  slot_release
  bh_ssh "$D volume rm -f $BH_NAME" >/dev/null 2>&1 || true
}
