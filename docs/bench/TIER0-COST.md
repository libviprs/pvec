# Tier 0 classification cost per curve kind (pvec#376)

Part of #376. The rows are `e376/linux-aarch64/tier0-cost.rows.csv`, taken on MERCURY (linux-aarch64, Apple M1, kernel 6.8.0-117, rustc 1.99.1) by `tools/tier0-cost-bench.sh` in the bench-queue job `pvec-e-tier0-cost` on 2026-12-13 from 05:36Z to 05:38Z, from a clean tree at main `89b94b3`, on the corpus entry `spline-heavy-1e5` (digest `9df09435a433a1d2`) with `max_error=0.05`, a sample of 50 curves per capability and 30 kept passes. The load on the host while it ran was not recorded in the rows, so the `spread` column is the only noise figure I have.

## The cost of one classification

| Curve kind | Curves in the entry | Outcomes in the sample | `tier0_outcome` per curve (median) | p95 | spread |
|---|---|---|---|---|---|
| `b_spline_curve` | 51021 | 48 preview, 2 infeasible | 27.08 ms | 27.82 ms | 0.13 |
| `rational_b_spline_curve` | 8890 | 49 preview, 1 infeasible | 22.65 ms | 37.67 ms | 0.68 |
| `ellipse` | 5077 | 50 preview | 6.11 ms | 6.24 ms | 0.08 |
| `trimmed_curve` | 10072 | 50 exact | 67.5 ns | 73.3 ns | 0.16 |
| `line` | 15072 | 50 exact | 15.8 ns | 15.8 ns | 0.10 |
| `polyline` | 9868 | 50 exact | 8.3 ns | 13.3 ns | 0.90 |

A spline costs about six orders of magnitude more than a line or a polyline and an ellipse about four. The two rows with a wide spread (rational splines and polylines) are the ones I would not quote to better than a factor of two. The B-spline row is steady.

One classification pass over the whole entry is the curves times the median: 51021 x 27.08 ms + 8890 x 22.65 ms + 5077 x 6.11 ms is about 1613 s, roughly 27 minutes. That is an extrapolation from a sample of 50 per kind, not a measured pass.

## Does the entry still pay twice

The number that shows it is a count, not a time: how often `tier0_outcome` runs per curve (`pvec_stream::classifications`, a per-thread counter behind `count-classifications`).

| Writer | accepts, then push, then seal | Classifications per curve | Test |
|---|---|---|---|
| streaming (`new_streaming`, spill) | each curve asked and pushed | 1 | `issue_376_a_push_after_accepts_does_not_classify_the_curve_again` (#384) |
| streaming, `accepts` alone | each curve asked | 1 | `issue_376_accepts_alone_classifies_each_curve_once` |
| streaming, no Tier 0 bound | each curve asked and pushed | 0 | `issue_376_accepts_with_no_tier0_bound_classifies_nothing` |
| in memory (`new_indexed`) | each curve asked and pushed | 1 | `issue_376_the_in_memory_writer_classifies_each_curve_once_with_accepts` |
| in memory (`new_indexed`) | pushed with no accepts | 1, at the seal | `issue_376_the_in_memory_writer_classifies_once_at_the_seal_without_accepts` |

#384 solved the pays-twice for the streamed conversion (the spill writer classifies as it takes a push and `accepts` hands it the outcome). The in-memory indexed writer now does the same: `accepts` keeps the outcome beside the curve it classified, the next push of an equal curve takes it, and `Indexing::tier0_plan` feeds it to the plan (`Tier0Builder::add_outcome`) instead of classifying at the seal. An accepted curve is used for one push only, and a push of a different curve is classified at the seal as before, so the artifact is byte for byte the one a writer with no `accepts` gives (`issue_376_the_in_memory_artifact_is_the_same_with_and_without_accepts`).

## Decision on a cheaper classification

I am not making the spline classification itself cheaper in #376. Both writers now classify each curve once, so the cost left is the 27 ms a spline takes one time, about 27 minutes for `spline-heavy-1e5`. Bounding the preview fit by the span count, or reusing the tessellator's hull test, changes the preview vertices and so the bytes of every Tier 0 block, which means re-blessing the goldens and the identity digests for a saving nobody has asked for yet. If a producer needs the pass faster than one classification per curve, that is a new issue with its own measurement, not a box here.

## Where this leaves #376

Boxes 1 to 4 are done (#384, #387, #441 and this change) and the decision above closes box 5. The issue asked for either a cheaper classification or the outcome cached for the push that follows, and the cache now holds for both writers, so the acceptance is met.
