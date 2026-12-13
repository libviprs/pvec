# Fuzz regressions

One directory per fuzz target (`fuzz_header`, `fuzz_directory_traversal`, `fuzz_immediate_blocks`, `fuzz_advanced_blocks`, `fuzz_decompress_boundary`, `fuzz_component_streams`, `fuzz_raster_index`, `fuzz_raster_headers`, `fuzz_raster_plan`, `fuzz_raster_archive`, `fuzz_spill_writer`, `fuzz_calibration`, `fuzz_fill_paint`, `fuzz_scene_plan`, `fuzz_source_revision`, `fuzz_vector_plan`, `fuzz_budget_walk`, `fuzz_identity_blocks`, `fuzz_id_map`, `fuzz_identity_carry`), one file per crash, named for what it was (`oob-knot-count-<short hash>`).

A crash is fixed by adding or correcting a bounds check or a limit check in the reader, never by widening a limit, and the input that crashed is copied here unchanged. `crates/pvec-fuzz/tests/regressions.rs` replays every file in the directory of its target and fails if any of them panics, so the fix cannot quietly go away.

To add one: take the input libFuzzer wrote (`fuzz/artifacts/<target>/crash-...`), put it in `tests/regressions/<target>/`, and note in the pull request which check now refuses it.

`fuzz_raster_plan/slow-quadratic-range-check-*` is the one finding of the plan target so far, and it was in the target and not in the plan: the smoke driver ran 215 seconds on it because the target's own check of the ranges was quadratic in the tiles of a window of a million. The check is a binary search now, and the file replays in milliseconds.

`fuzz_raster_plan/slow-plan-window-walk-9ba3541d` is the second one, and this one was in the plan: a placement with a huge shear and a pyramid of 32 levels made the plan walk a window of almost a million cells (about 0.9 s in a debug build, over the 10 s libFuzzer limit under instrumentation). The plan now refuses to walk a window over `MAX_WINDOW_CELLS` (65,536) and goes coarser instead; `crates/pvec-stream/tests/issue_410_raster_plan_work.rs` counts the lookups.
