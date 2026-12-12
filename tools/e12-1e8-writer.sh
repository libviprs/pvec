#!/bin/sh
# The 10^8 writer run of issue pvec#332 (E1.2): writes synthetic-1e8 through the spill writer and prints one
# measured.csv row (time, peak resident set, sha256, bytes). It is a benchmark number, so it runs on MERCURY
# only, one job at a time, through the bench queue, never from a hook or a gate.
#
#   tools/e12-1e8-writer.sh build            build the bench binary (no turn needed, run it first)
#   tools/e12-1e8-writer.sh run SCRATCH      write the entry, SCRATCH is an empty directory with ~20 GB free
#
# Queued as (the marshal enqueues it):
#   bench-queue.sh dh pvec-e12-1e8-writer pvec-rust:1.99.1 sh -c 'cd /src && tools/e12-1e8-writer.sh run /scratch'
#
# The row goes to stdout. Append it to crates/pvec-bench/benches/corpus/measured.csv, run
# `cargo bench -p pvec-bench --bench gen_corpus -- write` and the lock picks it up (the render refuses rows of
# two platforms that disagree on the digest). Peak resident set is VmHWM, which the writer is held to: the spill
# budget (256 MiB) plus the writer's flat cost.
set -eu
case "${1:-}" in
  build)
    cargo bench -p pvec-bench --bench gen_corpus --no-run
    ;;
  run)
    scratch=${2:?a scratch directory}
    [ -d "$scratch" ] || { echo "$scratch is not a directory" >&2; exit 2; }
    CORPUS_HOST=${CORPUS_HOST:-mercury} cargo bench -p pvec-bench --bench gen_corpus -- measure synthetic-1e8 "$scratch"
    ;;
  *)
    echo "usage: $0 build | run SCRATCH" >&2
    exit 2
    ;;
esac
