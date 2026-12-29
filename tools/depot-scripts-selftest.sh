#!/usr/bin/env bash
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/.." && pwd)
T=$(mktemp -d "${TMPDIR:-/tmp}/depot-scripts-selftest.XXXXXX")
trap 'rm -rf "$T"' EXIT

mkdir -p "$T/fakes" "$T/log" "$T/tree/tools" "$T/tree/spikes/geometry-api" "$T/tree/crates/demo/src"
cat > "$T/fakes/busfactory" <<'FAKE'
#!/usr/bin/env bash
n=$(ls "$FAKE_LOG" | grep -c '^busfactory\.[0-9]*$' || true)
f="$FAKE_LOG/busfactory.$((n + 1))"
printf '%s\n' "$@" > "$f"
pwd > "$f.cwd"
if [ "${1:-}" = depot ] && [ "${2:-}" = run ]; then
  case " $* " in *" --json "*) echo '{"passenger":{"id":"fake-passenger-1"},"terminal":true}' ;; esac
  exit "${FAKE_DEPOT_EXIT:-0}"
fi
if [ "${1:-}" = depot ] && [ "${2:-}" = parcels ] && [ "${3:-}" = fetch ]; then
  while [ $# -gt 0 ]; do [ "$1" = --output ] && out=$2; shift; done
  mkdir -p "$out/fmt-out" "$FAKE_LOG/made/crates/demo/src"
  printf 'fn main() {}\n' > "$FAKE_LOG/made/crates/demo/src/lib.rs"
  tar -cf "$out/fmt-out/fmt.tar" -C "$FAKE_LOG/made" crates
  exit 0
fi
exit 0
FAKE
for tool in ssh docker nas.sh scp rsync; do
  printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$0 $*" >> "$FAKE_LOG/%s.log"\nexit 0\n' "$tool" "$tool" > "$T/fakes/$tool"
done
chmod +x "$T/fakes/"*
cp "$REPO/Cargo.toml" "$T/tree/Cargo.toml"
for s in gate fmt msrv spike; do cp "$REPO/tools/$s.sh" "$T/tree/tools/$s.sh"; done
printf 'pub fn f() {}\n' > "$T/tree/crates/demo/src/lib.rs"

export FAKE_LOG=$T/log NAS_SH=$T/fakes/nas.sh PATH=$T/fakes:$PATH
export NAS=nobody@invalid
fails=0
fail() { echo "FAIL $name: $*" >&2; fails=$((fails + 1)); }
pass() { echo "ok   $name"; }

reset() { rm -rf "$FAKE_LOG"; mkdir -p "$FAKE_LOG"; }
depot_runs() { grep -l -x -F run "$FAKE_LOG"/busfactory.[0-9] "$FAKE_LOG"/busfactory.[0-9][0-9] 2>/dev/null; }
has_pair() { awk -v k="$2" -v v="$3" 'prev == k && $0 == v { found = 1 } { prev = $0 } END { exit !found }' "$1"; }
has_arg() { grep -q -x -F -- "$2" "$1"; }
body_has() { grep -q -F -- "$2" "$1"; }

expect_one_depot_run() {
  profile=$1; key=$2
  count=$(depot_runs | grep -c . || true)
  [ "$count" = 1 ] || { fail "wanted exactly one busfactory depot run, got $count"; return 1; }
  call=$(depot_runs)
  has_pair "$call" depot run || { fail "the call is not depot run"; return 1; }
  has_pair "$call" --image rust || { fail "no --image rust"; return 1; }
  has_pair "$call" --platform amd64 || { fail "no --platform amd64"; return 1; }
  has_pair "$call" --profile "$profile" || { fail "no --profile $profile"; return 1; }
  has_pair "$call" --cache-key "$key" || { fail "no --cache-key $key"; return 1; }
  has_pair "$call" --project pvec || { fail "no --project pvec"; return 1; }
  [ "$(cd "$(cat "$call.cwd")" && pwd -P)" = "$(cd "$T/tree" && pwd -P)" ] || { fail "not started from the tree root: $(cat "$call.cwd")"; return 1; }
  for tool in ssh docker nas.sh scp rsync; do
    [ ! -s "$FAKE_LOG/$tool.log" ] || { fail "$tool was called: $(head -n 1 "$FAKE_LOG/$tool.log")"; return 1; }
  done
  return 0
}

name=gate_is_one_passenger
reset
"$T/tree/tools/gate.sh" >"$T/out" 2>&1; rc=$?
if [ $rc != 0 ]; then fail "exit $rc: $(head -n 3 "$T/out")"
elif expect_one_depot_run unit-test pvec-gate; then
  call=$(depot_runs)
  missing=
  for want in 'toolchain install' rustfmt clippy wasm32-unknown-unknown RUSTUP_TOOLCHAIN tools/exponent-check.sh 'cargo fmt --all -- --check' 'cargo clippy --workspace --all-targets --locked -- -D warnings' tools/compat-old-reader.sh 'cargo test --workspace --locked' 'cargo build -p pvec-geometry -p pvec-container --target wasm32-unknown-unknown --locked'; do
    body_has "$call" "$want" || { missing=$want; break; }
  done
  if [ -n "$missing" ]; then fail "the passenger script lacks: $missing"
  elif has_arg "$call" 1.99.1; then pass
  else fail "the default toolchain 1.99.1 is not passed"; fi
fi

name=gate_takes_toolchain_and_cargo_args
reset
"$T/tree/tools/gate.sh" 1.100.0 --no-fail-fast >"$T/out" 2>&1; rc=$?
if [ $rc != 0 ]; then fail "exit $rc"
elif expect_one_depot_run unit-test pvec-gate; then
  call=$(depot_runs)
  if has_arg "$call" 1.100.0 && has_arg "$call" --no-fail-fast && ! has_arg "$call" 1.99.1; then pass
  else fail "toolchain or cargo args are not forwarded"; fi
fi

name=gate_passes_the_exit_code_back
reset
FAKE_DEPOT_EXIT=3 "$T/tree/tools/gate.sh" >"$T/out" 2>&1; rc=$?
if [ $rc = 3 ]; then pass; else fail "exit $rc, wanted 3"; fi

name=msrv_is_one_passenger_with_the_declared_toolchain
reset
msrv=$(sed -n 's/^rust-version *= *"\(.*\)"/\1/p' "$T/tree/Cargo.toml" | head -1)
"$T/tree/tools/msrv.sh" --no-fail-fast >"$T/out" 2>&1; rc=$?
if [ $rc != 0 ]; then fail "exit $rc: $(head -n 3 "$T/out")"
elif expect_one_depot_run unit-test pvec-msrv; then
  call=$(depot_runs)
  if [ -n "$msrv" ] && has_arg "$call" "$msrv" && has_arg "$call" --no-fail-fast && body_has "$call" 'toolchain install' && body_has "$call" 'cargo test --workspace --locked'; then pass
  else fail "the declared '$msrv' is not the toolchain, or the test line is missing"; fi
fi

name=spike_runs_in_the_spike_folder
reset
"$T/tree/tools/spike.sh" geometry-api 'cargo test --locked' >"$T/out" 2>&1; rc=$?
if [ $rc != 0 ]; then fail "exit $rc: $(head -n 3 "$T/out")"
elif expect_one_depot_run unit-test pvec-spike; then
  call=$(depot_runs)
  if has_pair "$call" --cwd spikes/geometry-api && has_arg "$call" 'cargo test --locked' && body_has "$call" 'toolchain install'; then pass
  else fail "no --cwd spikes/geometry-api, or the command is not passed"; fi
fi

name=fmt_is_one_passenger_and_copies_the_sources_back
reset
printf 'fn  main( ) {}\n' > "$T/tree/crates/demo/src/lib.rs"
"$T/tree/tools/fmt.sh" >"$T/out" 2>&1; rc=$?
if [ $rc != 0 ]; then fail "exit $rc: $(head -n 3 "$T/out")"
elif expect_one_depot_run lint pvec-fmt; then
  call=$(depot_runs)
  has_pair "$call" --require-parcel fmt-out/fmt.tar || fail "no --require-parcel fmt-out/fmt.tar"
  body_has "$call" 'cargo fmt --all' || fail "the passenger script does not run cargo fmt --all"
  fetched=$(grep -l -x -F fetch "$FAKE_LOG"/busfactory.[0-9] "$FAKE_LOG"/busfactory.[0-9][0-9] 2>/dev/null | grep -c . || true)
  [ "$fetched" = 1 ] || fail "wanted one parcels fetch, got $fetched"
  if [ "$(cat "$T/tree/crates/demo/src/lib.rs")" = 'fn main() {}' ]; then pass; else fail "the formatted source did not come back"; fi
fi

mkdir -p "$T/execfakes" "$T/run/tools"
cat > "$T/execfakes/busfactory" <<'FAKE'
#!/usr/bin/env bash
while [ $# -gt 0 ] && [ "$1" != -- ]; do
  if [ "$1" = --env ]; then export "$2"; fi
  shift 2
done
shift
exec "$@"
FAKE
cat > "$T/execfakes/cargo" <<'FAKE'
#!/usr/bin/env bash
printf '%s|%s\n' "$(basename "$PWD")" "$*" >> "$RUN_LOG/cargo.log"
if [ "$(basename "$PWD")" = "${CARGO_FAIL:-}" ] && [ "$1" = test ]; then exit 101; fi
exit 0
FAKE
printf '#!/usr/bin/env bash\nexit 0\n' > "$T/execfakes/rustup"
printf '#!/usr/bin/env bash\necho rustc-standin\n' > "$T/execfakes/rustc"
printf '#!/usr/bin/env bash\nexit 1\n' > "$T/execfakes/pkg-config"
chmod +x "$T/execfakes/"*
cp "$REPO/tools/gate.sh" "$T/run/tools/gate.sh"
for s in exponent-check compat-old-reader; do printf '#!/usr/bin/env bash\necho %s-standin\n' "$s" > "$T/run/tools/$s.sh"; done
chmod +x "$T/run/tools/"*.sh
for d in aaa-ok bad-spike step-hdf step-hdf-wasm tier0; do mkdir -p "$T/run/spikes/$d"; done
mkdir -p "$T/hdf5/include"
: > "$T/hdf5/include/hdf5.h"

run_gate_body() {
  rm -rf "$T/runlog"; mkdir -p "$T/runlog"
  env -u HDF5_DIR -u PVEC_GATE_REQUIRE_HDF5 -u CARGO_FAIL RUN_LOG="$T/runlog" PATH="$T/execfakes:$PATH" "$@" "$T/run/tools/gate.sh" >"$T/runlog/out" 2>&1
}
ran() { grep -q -F -x -- "$1" "$T/runlog/cargo.log"; }
named_lines() { grep -c -F 'needs busfactory#874' "$T/runlog/out" || true; }

name=gate_body_without_headers_names_the_hdf5_spike_and_still_runs_every_step
run_gate_body; rc=$?
if [ $rc != 0 ]; then fail "exit $rc: $(tail -n 3 "$T/runlog/out")"
elif ran 'step-hdf|test --locked'; then fail "step-hdf ran without the headers"
elif ! ran 'step-hdf-wasm|test --locked'; then fail "step-hdf-wasm did not run"
elif ! ran 'tier0|test --locked'; then fail "tier0 did not run"
elif ! ran "$(basename "$T/run")|build -p pvec-geometry -p pvec-container --target wasm32-unknown-unknown --locked"; then fail "the wasm32 build did not run"
elif [ "$(named_lines)" -lt 2 ]; then fail "the named line is not printed twice, got $(named_lines)"
elif ! grep -q -F 'NOT RUN' "$T/runlog/out"; then fail "the closing line does not say a spike was not run"
else pass; fi

name=gate_body_collects_a_failing_spike_and_fails
run_gate_body CARGO_FAIL=bad-spike; rc=$?
if [ $rc = 0 ]; then fail "exit 0 with a failing spike"
elif ! ran 'tier0|test --locked'; then fail "tier0 did not run after the failing spike"
elif ! ran "$(basename "$T/run")|build -p pvec-geometry -p pvec-container --target wasm32-unknown-unknown --locked"; then fail "the wasm32 build did not run"
elif ! grep -q -F 'FAILED spikes/bad-spike/' "$T/runlog/out"; then fail "the failing spike is not named"
elif [ "$(named_lines)" -lt 2 ]; then fail "the named line is missing"
else pass; fi

name=gate_body_fails_on_missing_headers_when_the_flag_is_set
run_gate_body PVEC_GATE_REQUIRE_HDF5=1; rc=$?
if [ $rc = 0 ]; then fail "exit 0 with PVEC_GATE_REQUIRE_HDF5=1 and no headers"
elif ! ran 'tier0|test --locked'; then fail "tier0 did not run"
elif [ "$(named_lines)" -lt 2 ]; then fail "the named line is missing"
else pass; fi

name=gate_body_runs_step_hdf_when_the_headers_are_there
run_gate_body HDF5_DIR="$T/hdf5"; rc=$?
if [ $rc != 0 ]; then fail "exit $rc: $(tail -n 3 "$T/runlog/out")"
elif ! ran 'step-hdf|test --locked'; then fail "step-hdf did not run"
elif [ "$(named_lines)" != 0 ]; then fail "the named line is printed with the headers present"
else pass; fi

name=gate_body_fails_when_step_hdf_fails_with_the_headers
run_gate_body HDF5_DIR="$T/hdf5" CARGO_FAIL=step-hdf; rc=$?
if [ $rc = 0 ]; then fail "exit 0 with a failing step-hdf"
elif ! ran 'tier0|test --locked'; then fail "tier0 did not run after it"
else pass; fi

[ $fails = 0 ] || { echo "$fails failed" >&2; exit 1; }
echo "all passed"
