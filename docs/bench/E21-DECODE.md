# E2.1 decode into aligned storage: the clean A/B and the Option A or B call (pvec#336)

Part of #336. I took the A/B the issue was waiting for. Both sides ran on MERCURY (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1) on 2026-12-13 with nothing else on the host (in-container load 1.0).

- A: the baseline layout rerun at the pin `c7650a9`, job `pvec-e14-baseline-layout`, 09:07Z to 09:15Z. Rows: `e14/baseline-rerun/linux-aarch64/layout.rows.csv` (1324 rows).
- B: job `pvec-e21-decode-rows` on main `89b94b3` (includes #368), five entries, 09:15Z to 09:21Z. Rows: `e21/linux-aarch64/layout.rows.csv` (736 rows).

## Decode `entities_per_s`, B over A (millions of entities per second)

| Entry | soa | record | aos | variable | arena A | arena B | arena B/A |
|---|---|---|---|---|---|---|---|
| architectural-1e5 | 0.98 | 1.00 | 1.00 | 0.98 | 6.84 | 7.73 | 1.13 |
| mep-1e5 | 0.98 | 0.98 | 1.00 | 0.99 | 6.85 | 6.83 | 1.00 |
| industrial-1e5 | 0.98 | 1.00 | 1.00 | 0.99 | 5.77 | 5.78 | 1.00 |
| spline-heavy-1e5 | 0.99 | 1.00 | 1.01 | 1.00 | 4.38 | 4.36 | 1.00 |
| architectural-1e6 | 0.98 | 1.00 | 0.94 | 0.99 | 5.79 | 8.20 | 1.42 |

The arms #368 does not touch (soa, record, aos, variable) sit at 0.98 to 1.00 (one 0.94, aos on architectural-1e6), so this baseline is clean, unlike the disturbed one that showed 1.7 to 2.8 times on the same arms. The only real movement is the arena arm on the two architectural entries.

## The rule applied

`rules.toml`: adopt at 15 percent gain on the primary metric, no other tracked metric more than 5 percent worse, and a margin counts only when it is 3 times the A/A spread. The committed decode A/A median is 8.7 percent (`BASELINE.md`), so 3 times is about 26 percent.

- architectural-1e6 arena, 1.42: clears 15 percent and the 26 percent resolve line.
- architectural-1e5 arena, 1.13: under 15 percent, not adopted on its own.
- mep, industrial, spline-heavy 1e5 arena, 1.00: no gain.
- No untouched arm is more than 5 percent worse except aos on architectural-1e6 (0.94), which is an arm #368 does not touch, so I read it as noise at an 8.7 percent median spread.

## Decision

Option B stays, Option A (the fourth `unsafe` block and the ADR 0016 amendment) is not adopted. These rows measure what the merged path (#368, no new unsafe) gained over the old path: 1.42 on one entry, 1.13 on one, nothing on three. The issue adopts A only if the remaining copy and the two allocations cost at least the rule's margin of decode time on the hot-block rows, and nothing here shows that: the rows have no arm with the copy removed, and three of five entries do not move at all. The unsafe count stays at three. If a later row shows the remaining copy at 15 percent or more, A is reopened from this table.

## Not claimed

One run per side, so the per-case spread of the arena arm is not measured, and I read it from the layout median. The wasm high-water, the bomb and the fault walk of the acceptance are tests of #368 and not read here. The before and after rows in `TUNING.md` are still open.
