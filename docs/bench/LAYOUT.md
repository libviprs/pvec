# Layout, index and compression benchmark, arm64 baseline (E1.4)

Part of #334. Every number here is a row of the MERCURY runs at the pinned commit `c7650a9461fdc03692659366e7140449bea94897` (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs and platforms

Corpus: `crates/pvec-bench/benches/corpus/corpus.lock.json`, sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The rows are the quiet rerun of 2026-12-13 (job `pvec-e14-baseline-layout`, 09:07Z to 09:15Z, quiet host) in `e14/baseline-rerun/linux-aarch64/layout.rows.csv`; the first layout run of the baseline was disturbed (load up to 8 on 6 CPUs) and stays only as history. Counts (bytes, ranges, index bytes) are exact and do not depend on load; times are those of the quiet rerun. The CSV is `docs/bench/layout.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_62_layout.rs` holds this document to it.

## Thresholds

Declared in `tests/issue_62_layout.rs` and `src/layout_bench.rs` before the first run. Failure if:

* the shipped SoA immediate path decodes under 3x the entities per second of the per-entity-record arm on the 10^6 architectural entry;
* the shipped index needs more range reads than the best alternative for the same recorded mid-zoom viewports, or more than 1.25x its bytes;
* index plus duplicated references exceed 15% of the file on any entry;
* the shipped block size is more than 10% off the best measured arm on total viewport bytes at the 10^5 and 10^6 scales;
* LZ4 (the chosen setting, `CodecPolicy::RECOMMENDED`) costs more to decode than the range-read time it saves on a 25 Mbit/s link. The
  crossover is computed and printed: LZ4 saves `1 - ratio` of the bytes and decodes at `d` MiB/s, so it wins on any link slower than
  `(1 - ratio) * d * 8.388608` Mbit/s.

A missed threshold is a result and is recorded below. P8.7 decides what to do about each one.

## Results

- soa-3x-record on linux-aarch64: FAIL (architectural-1e6: SoA 1.522e8 entities/s against 1.254e8 for per-entity records, 1.21x (needs 3x))
- index-vs-best-alternative on linux-aarch64: FAIL (7 of 7 entries over the limit: architectural-1e5 (shipped 2.56 ranges and 2421696 bytes against the best alternatives' 4.74 and 234020); architectural-1e6 (shipped 6.94 ranges and 7804076 bytes against the best alternatives' 8.78 and 1223623); mep-1e5 (shipped 3.36 ranges and 3638682 bytes against the best alternatives' 5.64 and 450653); industrial-1e5 (shipped 3.38 ranges and 3283938 bytes against the best alternatives' 5.68 and 451958); huge-coordinate-1e5 (shipped 3.36 ranges and 4801017 bytes against the best alternatives' 5.46 and 531023); spline-heavy-1e5 (shipped 7.14 ranges and 3921415 bytes against the best alternatives' 4.06 and 933592); spline-heavy-1e6 (shipped 17.82 ranges and 12219822 bytes against the best alternatives' 8.34 and 5887375))
- index-share-15pct on linux-aarch64: PASS (9 entries, none above 15% of the file)
- block-size-within-10pct on linux-aarch64: FAIL (2 of 2 scales more than 10% off the best arm: architectural-1e5 (shipped 633335736 bytes against 163488853, 287.4% over); architectural-1e6 (shipped 2609576624 bytes against 1078894209, 141.9% over))
- compression-crossover-25mbit on linux-aarch64: PASS (LZ4 wins on any link slower than its crossover; the lowest of 18 crossovers is 5570 Mbit/s (link 25 Mbit/s))

### What the verdicts say

The three byte and range verdicts read exactly as in P8: the shipped index loses to the best alternative on 7 of 7 entries and the block size is 141.9% to 287.4% over the best arm, and neither moved because both are counts. The one verdict that moved is the decode one, and it moved by a factor that load does not explain (see below, and #493). `soa-3x-record` is judged on this run and not edited to match it.

## Moved since P8

- soa-3x-record on linux-aarch64, P8 PASS (architectural-1e6: SoA 7.713e8 entities/s against 1.231e8 for per-entity records, 6.27x (needs 3x)), now FAIL (architectural-1e6: SoA 1.522e8 entities/s against 1.254e8 for per-entity records, 1.21x (needs 3x)).
- compression-crossover-25mbit on linux-aarch64, P8 PASS (LZ4 wins on any link slower than its crossover; the lowest of 18 crossovers is 5785 Mbit/s (link 25 Mbit/s)), now PASS (LZ4 wins on any link slower than its crossover; the lowest of 18 crossovers is 5570 Mbit/s (link 25 Mbit/s)).
- decode on architectural-1e6 (arm64): P8 read 7.713e8 entities/s for the SoA arm, this run 1.522e8 (the record arm reads 1.254e8, against 1.231e8 in P8, unchanged). Nothing in the rows says why the SoA arm lost about five times, and #493 follows it up.

## What this does not do

It takes no x86_64 row, no timing under load that is not marked as such, and it changes no threshold. The timing lines are not armed against the A/A spread (`rules.toml`) until the quiet pair of #492 replaces it.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
