# Layout, index and compression benchmark, arm64 baseline (E1.4)

Part of #334, #512 and #515. Every number here is a row of the MERCURY run at the release commit `545cb7b406c7c8920dd5058c08e0d5e5a75493e3` (the head of the 0.2.0 bump PR, pvec#540, branch `e45-bump-0.2.0`, clean tree; `git diff ff289d7 545cb7b -- crates/*/src Cargo.toml Cargo.lock` is empty) (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1, corpus lock digest `9df09435a433a1d2`, lock hash `d1ebf6dc5a71359b`), and every row of the CSV next to it carries the seven pin columns. The P8 report this one replaces is archived byte for byte in `p8/` (x86_64 from MARS and arm64 from MERCURY, not re-run); BASELINE.md lists where the raw rows of the runs are.

## Inputs and platforms

Corpus: `crates/pvec-bench/benches/corpus/corpus.lock.json`, sha256 9df09435a433a1d2ba605a10bc4c59d6f8997f39a116c12aad64f93a5625e25b. Platform: arm64 only (`linux-aarch64`, host `mercury`). The rows are the release-commit baseline of G3.7 (`g37/baseline/linux-aarch64/layout.rows.csv`, job `pvec-g37-release-layout`), taken from a clean checkout through the bench queue. The G3.1 baseline at `b3f8a97` (`g31/baseline/linux-aarch64/layout.rows.csv`, job `pvec-g31-baseline-layout`) and its A/A pair stay as history. Counts (bytes, ranges, index bytes) are exact and do not depend on load. The CSV is `docs/bench/layout.csv`, the P8 header plus the pin columns, and `crates/pvec-bench/tests/issue_62_layout.rs` holds this document to it.

In-container load (G3.7): `pvec-g37-release-layout` 62 samples every 10 s over 10 minutes, mean 1.10, max 1.79. No sample is above 2. The spread rows of this pass are noisier than the G3.1 ones, which the load samples do not show: layout decode `pass_s_spread` has a median of 7.9 percent against 2.3 in the G3.1 baseline, with 18 of 45 rows above 10 percent against 1; geometry has 39 of 157 spread rows above 10 percent against 6, the widest at 637 percent (`line/chain-offset` `derivative_ns_spread`); the progressive spread rows match G3.1 (median 1.89 against 1.88). The in-container sampler cannot see what competes with the VM on the macOS side of the host. The medians, the verdicts and the moved table do not depend on it: the table uses only progressive, step and count rows, and the cubic moved 1.35 percent against a rules spread of 1.79.

In-container load (G3.1): `pvec-g31-baseline-layout` 62 samples every 10 s over 10 minutes, mean 1.10, max 1.94; `pvec-g31-aa-layout` 123 samples over both runs, mean 1.05, max 1.90. No sample is above 2.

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

- soa-3x-record on linux-aarch64: FAIL (architectural-1e6: SoA 1.515e8 entities/s against 1.274e8 for per-entity records, 1.19x (needs 3x))
- index-vs-best-alternative on linux-aarch64: FAIL (7 of 7 entries over 1.25x the cheapest alternative's viewport cost: architectural-1e5 (5mbit-100ms 4.87x, 25mbit-50ms 2.90x, 100mbit-20ms 2.16x; shipped 2.56 ranges and 2421696 bytes against the best alternatives' 4.74 and 234020); architectural-1e6 (5mbit-100ms 4.61x, 25mbit-50ms 3.38x, 100mbit-20ms 2.74x; shipped 6.94 ranges and 7804076 bytes against the best alternatives' 8.78 and 1223623); mep-1e5 (5mbit-100ms 4.68x, 25mbit-50ms 3.02x, 100mbit-20ms 2.31x; shipped 3.36 ranges and 3638682 bytes against the best alternatives' 5.64 and 450653); industrial-1e5 (5mbit-100ms 4.30x, 25mbit-50ms 2.81x, 100mbit-20ms 2.18x; shipped 3.38 ranges and 3283938 bytes against the best alternatives' 5.68 and 451958); huge-coordinate-1e5 (5mbit-100ms 5.57x, 25mbit-50ms 3.67x, 100mbit-20ms 2.81x; shipped 3.36 ranges and 4801017 bytes against the best alternatives' 5.46 and 531023); spline-heavy-1e5 (5mbit-100ms 3.43x, 25mbit-50ms 2.82x, 100mbit-20ms 2.49x; shipped 7.14 ranges and 3921415 bytes against the best alternatives' 4.06 and 933592); spline-heavy-1e6 (5mbit-100ms 2.00x, 25mbit-50ms 1.92x, 100mbit-20ms 1.86x; shipped 17.82 ranges and 12219822 bytes against the best alternatives' 8.34 and 5887375))
- index-share-15pct on linux-aarch64: PASS (9 entries, none above 15% of the file)
- block-size-within-10pct on linux-aarch64: FAIL (2 of 2 scales more than 10% off the best arm: architectural-1e5 (shipped 633335736 bytes against 163488853, 287.4% over); architectural-1e6 (shipped 2609576624 bytes against 1078894209, 141.9% over))
- compression-crossover-25mbit on linux-aarch64: PASS (LZ4 wins on any link slower than its crossover; the lowest of 18 crossovers is 5412 Mbit/s (link 25 Mbit/s))

### What the verdicts say

The byte and range verdicts read exactly as in P8 and in G3.1: the shipped index loses to the best alternative on 7 of 7 entries and the block size is 141.9% to 287.4% over the best arm, and neither moved because both are counts. The decode verdict is the one that moved, and a quiet host does not bring it back: `soa-3x-record` is judged on this run and not edited to match it (#493).

G3.2 (#513): the soa decode row of architectural-1e5 reads 1.62G entities per second (73,788 MiB/s) in P8 at 2439e1c, which is implausible for a decode of 4.74 MB of encoded blocks and is not reproduced by the E1.4 harness (5 warm-ups, 30 runs, `pass_s`). That harness reads 151.5M at the release commit (545cb7b), read 152.8M in the G3.1 baseline (b3f8a970) and read 153.0M at c7650a9 (the E1.4 report, `e14/baseline-rerun`). No timed arm for it in this turn, so the P8 number is not taken as a decode rate and the layout row is judged on the release-commit reading.

## Moved since P8

- soa-3x-record on linux-aarch64, P8 PASS (architectural-1e6: SoA 7.713e8 entities/s against 1.231e8 for per-entity records, 6.27x (needs 3x)), now FAIL soa-3x-record(architectural-1e6: SoA 1.515e8 entities/s against 1.274e8 for per-entity records, 1.19x (needs 3x)).
- compression-crossover-25mbit on linux-aarch64, P8 PASS (LZ4 wins on any link slower than its crossover; the lowest of 18 crossovers is 5785 Mbit/s (link 25 Mbit/s)), now PASS (LZ4 wins on any link slower than its crossover; the lowest of 18 crossovers is 5412 Mbit/s (link 25 Mbit/s)).
- decode on architectural-1e6 (arm64): P8 read 7.713e8 entities/s for the SoA arm, this quiet run at the release commit reads 1.515e8 (the record arm reads 1.274e8, against 1.231e8 in P8, unchanged). Nothing in the rows says why the SoA arm lost about five times, and #493 follows it up.

## What this does not do

It takes no x86_64 row, no timing under load that is not marked as such, and it changes no threshold. The timing lines are armed or not per metric in the G3.1 section of BASELINE.md, and the G3.7 section says what moved between that baseline and this one.

x86_64 not taken under E1.4: a verdict is judged on arm64, the x86_64 numbers stay as history in `p8/`, and they are taken again when the owner names an amd64 benchmark host.
