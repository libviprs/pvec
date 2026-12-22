# Fuzzing and hardening the reader

This is the hardening report for issue P7.8 (pvec#59), and how to rerun it. The reader, the decompress boundary, the geometry payloads and the component streams are fuzzed continuously, and a mechanical old/new capability matrix runs as an ordinary test. Every number below was measured in the session that wrote this file; the claims it does not support are in the last section.

## What is fuzzed

The twenty targets are plain functions in `crates/pvec-fuzz` (`fn(&[u8]) -> String`, the string being the rule that refused the input or `ok`), so the same code runs under libFuzzer, under the stable-Rust smoke driver and in `cargo test`. The libFuzzer entry points are in `fuzz/fuzz_targets/`, a workspace of its own because `libfuzzer-sys` builds C++ and the root `Cargo.lock` is kept free of native source.

| target | input | what it holds the reader to |
|---|---|---|
| `fuzz_header` | the first 4 KiB of an artifact | a header that is accepted points inside the file; the manifest parses or is refused by name |
| `fuzz_directory_traversal` | a whole artifact | open, plan, read every block, validate and verify the digest; an accepted directory has every block inside the file, every planned request inside the file, every decoded block the length the directory said |
| `fuzz_immediate_blocks` | one hot block | an accepted block has ascending entity ids, finite coordinates and equal-length polyline columns |
| `fuzz_advanced_blocks` | six `u32` lengths, then the records, knots, weights, control points, segments and trims blocks | an accepted spline has a knot vector of the right length that does not decrease, finite numbers and strictly positive weights; a composite names only records that exist; nesting is checked before any segment is resolved |
| `fuzz_decompress_boundary` | `[codec][declared length u32][stored bytes]`, laid out as a one-block artifact and read back | a block that decodes decodes to exactly the declared length and no more than the expansion ratio (64) times the stored length; a bomb is `LIMIT-01`; the same stream through `decompress_into` into zeros, 0xFF and a recycled buffer (another block's bytes) and through the allocating `decompress` gives one verdict and, when it decodes, one set of bytes (pvec#336, issue 350) |
| `fuzz_component_streams` | a component stream set | a frame is stepped over by its declared length; only registered streams are read; a text_font stream (capability 32) that decodes encodes back to the bytes it came from, and a text and text_font pair is among the seeds (issue 551) |
| `fuzz_raster_headers` | `[codec][edge][format][bytes]`: the codec id, the edge in units of 128, the format (channels less one, and a bit for one bit deep), then a tile | an accepted tile is what the contract says: a PNG with the signature, an `IHDR` of the placement's edge, bit depth and a colour type that is not palette, no interlace and `IEND` as its last chunk and its last byte; a JPEG with `SOI`, only under gray or RGB at 8 bits, ending in `EOI`; a WebP whose RIFF size is its length less 8; none longer than `LIMIT-15`; and no sniffer examines more than 64 KiB of any tile |
| `fuzz_raster_index` | one raster index block (kind 9, `docs/RASTER.md`) | a block that parses encodes back to the same bytes; every level starts where the last ended and holds `cols * rows` tiles in the grid; every tile the lookup is asked for is found; an inline tile has its bytes (its checksum is the reader's to check when the tile is read, not the parser's); a tile in a chunk names a chunk the level has and every chunk has a tile; a tile that is not stored carries zeros; the chunk blocks the tiles describe are exactly as long as their tiles; a count in the header is checked against the block's length before anything is sized by it |
| `fuzz_raster_plan` | a raster grid, a placement (six `f64`) and a viewport, framed in 116 bytes (pvec#220) | the plan never panics; every tile is inside its level, the decoded bytes are under the limit (`LIMIT-16`), a range starts at its first tile and ends at its last, no range is over the request ceiling unless it is one tile, and a not-stored tile is in no range |
| `fuzz_raster_archive` | a PMTiles v3 archive, with or without the `vnd.pvec` placement (pvec#222) | an archive that reads is written back to the same tiles, at distinct addresses inside their zoom; an import that succeeds gives a placement the stream encoder accepts and tiles inside its pyramid; the limits are checked before anything is sized by a count in the header or a directory |
| `fuzz_spill_writer` | `[budget][store fails at call][sink room]`, then pushes of seven bytes each (pvec#235) | the writer that keeps its pushes in files writes the in-memory writer's artifact byte for byte for the same pushes, whatever the budget; a rule refused at a push or at the finish is the same rule; a store that fails at any call or a sink that fills is a typed error, and a build that was refused writes nothing to the sink, and one whose files cannot be read back while the bytes flow leaves a prefix of the artifact in it |
| `fuzz_fill_paint` | one fill paint payload (capability 25, `docs/PAINT.md` section 2.4) | a payload that parses encodes back to the same bytes; stops ascend and a gradient is not degenerate; a tiling holds at most 8,192 points; assignments ascend and index real gradients and tilings |
| `fuzz_scene_plan` | seven bytes (strokes, fills, texts, rasters, raster bands, batch limit, split), then a paint order payload and a clip payload (capabilities 23 and 26, `docs/PAINT.md` sections 2.2 and 5.3) | the plan names every item once; a plan that gave up equals the legacy plan; the clip tree has parents before children, depths 1 to 8 with the bits that follow, runs inside their batches, and every item is in a run or counted in a `ClipUnbuildable`; building twice gives the same answer |
| `fuzz_calibration` | one calibration block (kind 11, `docs/CALIBRATION.md`, ADR 0019) | a block that parses encodes back to the same bytes; it has a scale or a georeference; an accepted affine passes NP-19; the point count is inside its cap and was checked before the tail was sized; a georeference names a CRS id or carries a definition; the residual check of `pvec validate` runs without panicking |
| `fuzz_budget_walk` | `[local ceiling][host cap][host says no every nth call]`, then pairs of `[op][size or index]` (pvec#337, issue 350) | the accountant and the host hold the same bytes after every step; a refusal leaves both where they were and a local refusal never reaches the host; the host never holds more than it allowed or is released bytes it did not hold; every reservation dropped leaves both at zero |
| `fuzz_identity_blocks` | `[entities: u8][header length: u16 le]`, the header block bytes, then one id page (kind 13 and 14, `docs/IDENTITY.md`, issue 347) | the section is refused whole with its `IDENT-NN` or `LIMIT-20` rule and the file still opens with every block in place; one that is read has an id below `next_id` for every entity, no id twice, no `changed_at` above the ordinal, ids equal to entity ids at ordinal 0, and every id resolves `Exact` at its own revision; nothing is sized from a count before the bytes are checked |
| `fuzz_id_map` | one id map (`PVIM`, `docs/IDENTITY.md`) | refused with `IDENT-09` or encoded back to the same bytes, which also says its keys are strictly ascending, with every id below `next_id`; the key count fits the bytes |
| `fuzz_identity_carry` | `[revisions][alphabet]` then a script of keys and digests per revision, or with the top bit set a previous map with bits flipped (issue 347) | no id live for two keys, a key keeps its id, a key not in the previous map gets an id at or above its `next_id`, no retired id comes back and each answers `Gone`, `next_id` never falls, the map a compile writes parses and is named by the header's digest; a previous map that is not the parent's is refused with `IDENT-07` |
| `fuzz_vector_plan` | a 64 byte frame (viewport, scale, prefetch margin, tier budget, decoded budget), then a container with a spatial directory (pvec#345) | the plan has `decoded_bytes` per request equal to the sum over its blocks, the classes add up to the requests, and a plan under a decoded budget is under it unless it is one request holding one block |
| `fuzz_source_revision` | one source revision record (kind 12, `docs/SOURCE_REVISION.md`, issue 346) | a record that parses encodes back to the same bytes; its label is inside 255 bytes and is UTF-8; the size is held to `LIMIT-19` before anything is read |

Each target asserts these, so a parser that accepts something it should have refused is a crash, as well as one that panics.

`fuzz_raster_index` is the seventh and the first of the raster targets (ADR 0018, issue #218), and `fuzz_raster_headers` the eighth (issue #219; seeds: one tile of each codec and variant libviprs writes at 256, 512 and 1024, the thirteen hostile tiles of `pvec_testkit::raster_hostile` and four header mutants of each). Its seeds are not artifacts: they are the index blocks of the test-only tiler in `pvec-testkit` (a single tile, a pyramid with inline levels, a sparse one, a split one, a 65,000 entry tile table), eight mutants of each from `pvec_fuzz::mutate::mutate_index` (which keeps the length, so the counts in the header keep adding up and a mutant reaches the parts behind the length check), and header-only blocks that claim more tiles than the ceiling. Its libFuzzer entry point has the same mutator as `fuzz_mutator!`. `fuzz_raster_plan` is the ninth (issue #220): its seeds are not artifacts either but framed placements and viewports (an upright image, a rotated and sheared one, a tiny scale, overzoom, a viewport off the image, a huge viewport, a singular map), each under two request limits.

`fuzz_raster_archive` is the tenth (issue #222, the raster half of the PMTiles interchange): its seeds are sparse three level pyramids of each tile type with and without the placement, each cut short at six lengths and with a byte of the header and of the first directory flipped. It ran 300 seconds under libFuzzer on mars (native x86_64, the row above): 2.55 million executions, no crash, no out-of-memory, no timeout. It ran the 4 hour budget later, 14,400 s on native arm64 (run macA) in the four hour run of issue 410.

`fuzz_spill_writer` is the eleventh (issue #235) and the first that is not a parser: it drives `SpillWriter` over a store in memory that fails at the call the input names, against `ContainerWriter` for the same pushes. Its seeds are sixty scripts and the empty one: budgets from 0 to 1 MiB, a store that never fails or fails at a call between 0 and 79, a sink with room for none of the artifact up to all of it, and pushes of every kind, with a repeated id and with a spline given a cell so that the refusals are reached. The deterministic runs of the unit tests in `crates/pvec/tests/issue_235_streaming_writer.rs` and `crates/pvec-container/tests/issue_235_spill_writer.rs` cover the same ground on the real directory of files. It has run under the stable-Rust smoke driver (below), and under libFuzzer for 14,400 s on native arm64 (run macBm) in the four hour run of issue 410.

`fuzz_calibration` is the twelfth (issue #266, ADR 0019), over the block the reader parses at open. Its seeds are the five blocks the panel on #263 named (a GeoPDF-shaped one with four corners to longitude and latitude and a WKT2 definition, a plan scale, a measured pair, 1,024 points, a 16 KiB PROJJSON definition) and nine or ten mutants of each: the magic, the version, the length, the flags cleared, a float set to NaN or to `-0.0`, a tag past its range, a point count past 1,024 and the block cut by a byte. The seeds run in `cargo test -p pvec-fuzz --test targets`, which reaches `ok` and CAL-01, CAL-02, CAL-04 and CAL-08 among others. It ran 14,400 s under libFuzzer on native arm64 (run macA) in the four hour run of issue 410.

`fuzz_fill_paint` is the thirteenth (issue 286, ADR 0021). Its seeds are payloads with an axial gradient, a radial one, a coloured tiling and bare assignments, and about ten mutants of each: a count past its ceiling, a tag past its range, a reserved byte, a float set to NaN, a zero-length axis, a stop count of 65,535 and the payload cut or extended by a byte. The seeds run in `cargo test -p pvec-fuzz --test targets` and reach `ok`, COMP-01, COMP-02, COMP-03 and COMP-23. It ran 14,400 s under libFuzzer on native arm64 (run macA) in the four hour run of issue 410.

`fuzz_scene_plan` is the fourteenth (issue 300, `pvec-scene`). Its seeds are pages with a valid paint order payload, a valid clip payload over rings that are fine, missing, short and NaN, and about ten mutants of each: a count past the page, a kind tag past its range, a run that overlaps, a batch limit of 0 and of 1, a split in the middle of a payload and the payloads cut or extended by a byte. The seeds run in `cargo test -p pvec-fuzz --test targets` and reach `ok`, `too_many_batches`, `clip_unbuildable` and COMP rules. It runs in `tools/fuzz.sh` with the others. It ran 14,400 s under libFuzzer on native arm64 (run macBm) in the four hour run of issue 410.

`fuzz_source_revision` is the fifteenth (issue 346). Its seeds are records with a file name, no label, a 255 byte label and multi-byte text, and about ten mutants of each: the version, the label length short, long and past the cap, a byte of the label set to 0xff, a byte left over, the record cut short, and one of 1,025 bytes. The seeds run in `cargo test -p pvec-fuzz --test targets` and reach `ok`, SRC-01 to SRC-05 and LIMIT-19. It runs in `tools/fuzz.sh` with the others. It ran 14,400 s under libFuzzer on native arm64 (run macBm) in the four hour run of issue 410.

`fuzz_vector_plan` is the sixteenth (pvec#345, `pvec-stream`). The input is a 64 byte frame (a viewport, a scale, a prefetch margin, a tier budget and a decoded budget) and then a container with a spatial directory. It plans the viewport tiered and untiered and holds the plan to the contract: `decoded_bytes` of each request is the sum over its blocks, the classes add up to the requests, and a plan under a decoded budget is under it unless it is one request holding one block. Its seeds are two small drawings (with and without Tier 0 blocks) behind six frames each, plus a hurt file, a cut one, a NaN viewport and a short input. They run in `cargo test -p pvec-fuzz --test targets`. It ran 14,400 s under libFuzzer on the MacBook (native arm64) in the long run of issue 350.

`fuzz_budget_walk` is the seventeenth (issue 350, `HostBudget` of pvec#337). Its seeds are nine scripts by hand (nothing refused, the host refusing, the local ceiling refusing, both, a drop of nothing, a host with a cap of zero) and thirty-two from a fixed generator. They run in `cargo test -p pvec-fuzz --test targets` and `--test issue_e43_targets` and reach `ok`, `host`, `local` and `both`. It runs in `tools/fuzz.sh` with the others. It ran 14,400 s under libFuzzer on native arm64 (run macBm) in the four hour run of issue 410.

Issue 350 asked for four more things. `fuzz_leaf_subblocks` was built (capability 31, pvec#430) and is removed with the capability (pvec#488), and `fuzz_decompress_boundary` is extended over `decompress_into` and a recycled buffer (pvec#336). The seeds of `fuzz_vector_plan` (the plan under a decoded budget, pvec#345) and `fuzz_spill_writer` (byte identity with the streaming writer, pvec#343) cover the other two rows. The four hour run per target has been made: eighteen targets in the four hour run of issue 410 below (and the removed `fuzz_leaf_subblocks`, kept as a record), and `fuzz_vector_plan` and `fuzz_decompress_boundary` in the long run of issue 350.

## Run of issue 410 (2026-12-13)

This is a partial run of the other fifteen targets, made on the NAS (HIGARA, native x86_64, 6 cpus) from main at 89b94b3 (the sources of the run), in one fenced container at a time (2 cpus, 3 GiB, no swap) with libFuzzer from nightly Rust and `cargo-fuzz`, with `-rss_limit_mb=500 -timeout=10`. The driver is `tools/fuzz.sh`-shaped but chunked by waves: five targets run concurrently inside the container for 25.7 minutes of wall clock, then the next five, then the last five, one corpus volume per target, seeded by `seed-corpus`. MARS was shut down and the MacBook already held its two runs, so there was no second host. Five targets share two cpus, so each target had about 0.4 cpu for 25.7 minutes, roughly 10 cpu-minutes. That is **not** the 4 hour budget: each target got about 10 cpu-minutes against the 4 hours the acceptance asks for. The rest of the four hours ran later, in the four hour run of issue 410 below.

| target | wall s | executions | exec/s | peak RSS MB | corpus before / after | crashes | result |
|---|---|---|---|---|---|---|---|
| fuzz_header | 1544 | 12,609,539 | 8,161 | 298 | 257 / 423 | 0 | no crash |
| fuzz_directory_traversal | 1544 | 3,040,668 | 1,968 | 252 | 257 / 1056 | 0 | no crash |
| fuzz_immediate_blocks | 1544 | 23,583,280 | 15,264 | 277 | 46 / 89 | 0 | no crash |
| fuzz_advanced_blocks | 1544 | 9,509,943 | 6,155 | 254 | 57 / 248 | 0 | no crash |
| fuzz_component_streams | 1544 | 3,492,214 | 2,260 | 253 | 9 / 156 | 0 | no crash |
| fuzz_raster_index | 1541 | 18,519,228 | 12,009 | 478 | 69 / 102 | 0 | no crash |
| fuzz_raster_headers | 1541 | 56,837,981 | 36,859 | 332 | 147 / 505 | 0 | no crash |
| fuzz_raster_plan | about 190 (stopped by the finding) | 11,209 | 30 | 359 | 16 / 131 | 2 | timeout, see below |
| fuzz_raster_archive | 1541 | 2,124,477 | 1,377 | 271 | 1091 / 1969 | 0 | no crash |
| fuzz_spill_writer | 1541 | 64,303 | 41 | 392 | 61 / 733 | 0 | no crash, very slow (41 exec/s) |
| fuzz_calibration | 1541 | 1,309,661 | 849 | 256 | 71 / 706 | 0 | no crash |
| fuzz_fill_paint | 1541 | 17,138,756 | 11,114 | 263 | 45 / 266 | 0 | no crash |
| fuzz_scene_plan | 1541 | 2,825,763 | 1,831 | 264 | 122 / 430 | 0 | no crash |
| fuzz_source_revision | 1541 | 49,695,819 | 32,228 | 266 | 47 / 69 | 0 | no crash |
| fuzz_budget_walk | 1541 | 10,439,570 | 6,770 | 261 | 41 / 158 | 0 | no crash |

No out-of-memory and no panic in any target. `fuzz_raster_plan` stopped at its first timeout, so it ran for about 190 seconds and not the 1541 of its wave.

### fuzz_raster_plan: a 116 byte input that runs past the 10 second timeout

libFuzzer wrote a `slow-unit` (over 1 s) and a `timeout` (over 10 s) input, both 116 bytes. The timeout input is (hex): ffffffff 24ffffff 00200406 00000000 00000200 ff00ffff ffffffff 00000000 0000f03f 00000000 00000400 00000000 000000c5 00000000 0000f03f 00000000 00000000 00000000 00000000 00000000 65cdcd00 00000000 65cdcdc1 00000000 65edcd41 00000000 65cdcd41 95d626e8 0b2e113e. The frame reads as a grid of 4,294,967,295 by 4,294,967,076 pixels, 32 levels and 256 pixel tiles, with a viewport box and a scale; I have not yet confirmed which loop in `plan_raster` is slow, so I do not say here that it is the tile range walk. The run happened at about 0.4 cpu, so the time on a full cpu is shorter, and the cost and the fix have not been measured yet. A regression input and a fix PR follow the bug rule (red first); they are not in this PR.

What this partial run did not cover: the 4 hour budget for any of the fifteen (that came in the four hour run of issue 410 below), arm64, the checksum gate off (`--no-checksum-gate`) variant, and a second host.


## Four hour run of issue 410 (2026-12-13 to 2026-12-14)

The table is written by `tools/fuzz-table.sh --write <run root>` from the driver logs of the four hour run (one `elapsed-TARGET.txt`, `chunk-N.log` and `driver.log` per run directory). Where two runs cover one target, the row is the one with more seconds and the other is named in the last column. A target is `done` at 14,400 s with no artifact and no non-zero exit, and `running` while its driver has not finished. The security row of `docs/FREEZE-v1.md` is written by the same script and stays NOT FROZEN until `tools/fuzz-table.sh --check` exits 0.

<!-- fuzz-410-table:begin -->
| target | run | arch | wall s | executions | exec/s | peak RSS MB | corpus before / after | crashes | state |
|---|---|---|---|---|---|---|---|---|---|
| `fuzz_advanced_blocks` | merM | arm64 | 14400 | 380,269,951 | 26,407 | 513 | 57 / 377 | 0 | done (also mercury 7200 s) |
| `fuzz_budget_walk` | macBm | arm64 | 14400 | 537,785,687 | 37,346 | 454 | 41 / 211 | 0 | done (also macB 5400 s) |
| `fuzz_calibration` | macA | arm64 | 14400 | 164,258,940 | 11,406 | 462 | 71 / 1058 | 0 | done |
| `fuzz_component_streams` | merM | arm64 | 14400 | 157,697,704 | 10,951 | 422 | 9 / 207 | 0 | done (also mercury 7200 s) |
| `fuzz_directory_traversal` | merM | arm64 | 14400 | 99,328,760 | 6,897 | 533 | 257 / 1571 | 0 | done (also mercury 7200 s) |
| `fuzz_fill_paint` | macA | arm64 | 14400 | 852,021,178 | 59,168 | 519 | 45 / 1033 | 0 | done |
| `fuzz_header` | merM | arm64 | 14400 | 488,712,149 | 33,938 | 556 | 257 / 646 | 0 | done (also mercury 7200 s) |
| `fuzz_id_map` | idn | amd64 | 14400 | 2,997,997,293 | 208,194 | 518 | 45 / 108 | 0 | done |
| `fuzz_identity_blocks` | idn | amd64 | 14400 | 35,397,239 | 2,458 | 431 | 23 / 589 | 0 | done |
| `fuzz_identity_carry` | idn | amd64 | 14400 | 46,791,470 | 3,249 | 546 | 29 / 1887 | 0 | done |
| `fuzz_immediate_blocks` | merM | arm64 | 14400 | 1,126,786,787 | 78,249 | 507 | 46 / 91 | 0 | done (also mercury 7200 s) |
| `fuzz_raster_archive` | macA | arm64 | 14400 | 22,615,812 | 1,570 | 763 | 1091 / 3839 | 0 | done |
| `fuzz_raster_headers` | merM | arm64 | 14400 | 1,016,965,495 | 70,622 | 506 | 147 / 1230 | 0 | done (also mercury 7200 s) |
| `fuzz_raster_index` | merM | arm64 | 14400 | 978,657,434 | 67,962 | 413 | 69 / 103 | 0 | done (also mercury 5400 s) |
| `fuzz_raster_plan` | macA | arm64 | 14400 | 7,890,117 | 547 | 404 | 16 / 178 | 0 | done |
| `fuzz_scene_plan` | macBm | arm64 | 14400 | 113,141,103 | 7,857 | 533 | 122 / 654 | 0 | done (also macB 5400 s) |
| `fuzz_source_revision` | macBm | arm64 | 14400 | 3,100,881,955 | 215,339 | 487 | 47 / 61 | 0 | done (also macB 5400 s) |
| `fuzz_spill_writer` | macBm | arm64 | 14400 | 2,029,587 | 140 | 492 | 61 / 2109 | 0 | done (also macB 5400 s) |

18 of 18 targets show 14400 s with no crash, 0 running, 0 stopped short, 0 did not run, 0 with a crash or a bad exit after running.
<!-- fuzz-410-table:end -->

### Removed target

| target | run | arch | wall s | executions | exec/s | peak RSS MB | corpus before / after | crashes | state |
|---|---|---|---|---|---|---|---|---|---|
| `fuzz_leaf_subblocks` | leaf | amd64 | 14400 | 617,174,597 | 42,859 | 173 | 74 / 703 | 0 | done (also idn 0 s), target removed with capability 31, pvec#488 |

The three `idn` identity rows are the run on MARS (native x86_64, 28 cpus, from the source pushed at 8eca036, finished 2026-12-14 11:47Z, `-rss_limit_mb=1000 -timeout=10`, eight chunks of 1,800 s per target): they ran the full 14,400 s each with no artifact and no non-zero exit. `fuzz_leaf_subblocks` did not run in that pass, because the source that was pushed had no `fuzz_leaf_subblocks` bin in `fuzz/Cargo.toml` ("no bin target named `fuzz_leaf_subblocks`" in all eight chunks, zero executions). It got its own run directory `leaf` on MARS (native x86_64, same flags, eight chunks of 1,800 s, driver done 2026-12-14 15:59Z): 617,174,597 executions, peak 173 MB, corpus 74 to 703, no artifact and no non-zero exit. That made 19 of 19 targets at 14,400 s with no crash. The target is gone now, so the table above counts 18 and the row of the run stays below as a record. No timing was taken on either run.

## Seed corpus

`cargo run --release -p pvec-fuzz --bin seed-corpus -- <dir>` writes it, per target, as libFuzzer wants it:

| source | artifacts |
|---|---|
| hostile corpus of P2.7 (the named cases; the 37,000 truncation sweeps are left to the hostile test) | 149 |
| `KNOWN_TRUTH_EXACT` fixtures of the vendored bundle, written sealed by the container writer | 22 |
| container writer output of the synthetic shapes (drawing, splines, composites, streams, gapped, lz4, deflate) and four mutated manifests of each, sealed again | 35 |

From these, per target: 206 inputs for `fuzz_header` and `fuzz_directory_traversal`, 40 hot blocks, 57 framed advanced sets, 409 framed blocks for the decompress boundary (the stored block, and the same block packed by each codec) and 8 component stream sets.

Not included, and why: the P8.1 benchmark corpus after minimisation (P8.1 is not on main, so there is nothing to minimise) and the `KNOWN_TRUTH_EXACT` fixtures of `libviprs/pvec-gold-fixtures#1` (EPIC O has produced none; the vendored records stand in for them). `pvec_fuzz::seeds::DEFERRED` says the same and a test pins it.

The corpus persists between runs in the docker volume `pvec-fuzz-corpus` on the host (`tools/fuzz.sh --keep-corpus`), and `cp -n` adds the seeds without overwriting what a run grew.

### Raster seeds (issues 216 and 217, ADR 0018)

`fuzz_directory_traversal` gets, for each of the writer bases, three files that add a kind 9 and a kind 10 entry naming
capability 21, naming none, and naming an unregistered capability (77), so the traversal meets the capability-owned
kinds in every state the negotiation rules decide: handed over, skipped, and refused (`NEGOTIATE-06`). `fuzz_component_streams`
now implements the raster class as well as the components, decodes the raster stream of every set it opens, asserts that
what decodes writes back to something that decodes to the same placements, and is seeded with one stream set holding a
valid placement (the test vector of `docs/RASTER.md`). A smoke run is 300 seconds on MARS (native x86_64) per target:
`fuzz_directory_traversal` ran 6,849,016 executions at about 22,700 a second and found nothing (issue 216), and
`fuzz_component_streams` ran 10,444,284 executions at about 34,700 a second and found nothing (issue 217). The long run of issue 190 has not run with these seeds; only the smoke
runs have.

## The mutator and the checksum gate

A byte flip in a sealed artifact is stopped by a block checksum or the artifact digest, which is a check the fuzzer then spends its executions on. Two things deal with that:

* `pvec_fuzz::mutate` is a structure-aware mutator (it is also libFuzzer's `fuzz_mutator!`): it changes a byte of the header, the manifest, the directory or one block, sometimes to an edge value (0, 1, a sign bit, the largest) and sometimes cuts the tail, then seals the file again over the layout it has, so the checksum table and the digest are right. Measured on the known-truth seeds, 484 of 880 plain byte flips (55%) are stopped at an integrity check and fewer than one in five mutants are (a test pins both).
* The `no-checksum-gate` feature (`cargo +nightly fuzz run --features no-checksum-gate <target>`, which is the fuzz-only `--no-checksum-gate` of the issue) makes every target reseal its input first. The reader is never changed, so a limit or a bounds check cannot be weakened by it; only the input is.

On `fuzz_directory_traversal`, arm64, the mutator alone reached 4,271 edges in 300 s and the flag 4,247 in 120 s, so the structure-aware mutator already does most of what the flag does for this target. The flag matters for inputs the mutator does not produce, such as libFuzzer's own splices of two artifacts.

## Results

`tools/fuzz.sh` runs libFuzzer in throw-away containers (`--platform` always passed; the image is the host's `rust:1.99.1-bookworm`, never built or pulled by the script, and nightly Rust and `cargo-fuzz` are installed at run time into the named volume `pvec-fuzz-tool`, which `--drop-tools` removes; the sources and the corpus are in named volumes that the script removes). The smoke budget of a pull request is 300 seconds per target. I ran 300 s per target on arm64, and 120 s per target on x86_64 because mars is shared with two other agents' gates. Platforms: mercury is an Apple silicon Mac running Colima (native arm64), jupiter is the MacBook (Docker Desktop, native arm64), mars is native x86_64. No emulated result is reported.

| target | host | platform | checksum gate in play | time | executions | exec/s | edges | features | corpus | peak RSS |
|---|---|---|---|---|---|---|---|---|---|---|
| `fuzz_header` | jupiter | native arm64 | yes | 301 s | 31,775,131 | 105,565 | 494 | 746 | 330 -> 368 | 532 MB |
| `fuzz_header` | mars | native x86_64 | yes | 121 s | 13,378,888 | 110,569 | 459 | 689 | 206 -> 368 | 576 MB |
| `fuzz_directory_traversal` | jupiter | native arm64 | yes | 301 s | 12,066,780 | 40,088 | 4,271 | 9,928 | 206 -> 1,067 | 540 MB |
| `fuzz_directory_traversal` | mars | native x86_64 | yes | 121 s | 3,198,725 | 26,435 | 3,907 | 8,882 | 206 -> 910 | 463 MB |
| `fuzz_directory_traversal` (flag) | jupiter | native arm64 | no | 121 s | 4,975,399 | 41,119 | 4,247 | 10,023 | 206 -> 1,071 | 472 MB |
| `fuzz_immediate_blocks` | jupiter | native arm64 | yes | 301 s | 41,388,812 | 137,504 | 236 | 325 | 40 -> 78 | 488 MB |
| `fuzz_immediate_blocks` | mars | native x86_64 | yes | 121 s | 24,837,711 | 205,270 | 229 | 321 | 40 -> 77 | 486 MB |
| `fuzz_advanced_blocks` | mercury | native arm64 | yes | 301 s | 15,637,984 | 51,953 | 852 | 1,971 | 57 -> 263 | 535 MB |
| `fuzz_advanced_blocks` | mars | native x86_64 | yes | 121 s | 9,652,299 | 79,771 | 791 | 1,816 | 57 -> 248 | 536 MB |
| `fuzz_decompress_boundary` | mercury | native arm64 | yes | 301 s | 5,744,672 | 19,085 | 2,162 | 4,018 | 409 -> 801 | 438 MB |
| `fuzz_decompress_boundary` | mars | native x86_64 | yes | 121 s | 2,477,290 | 20,473 | 2,191 | 4,003 | 409 -> 769 | 436 MB |
| `fuzz_decompress_boundary` (flag) | jupiter | native arm64 | no | 121 s | 4,599,176 | 38,009 | 2,160 | 4,051 | 409 -> 794 | 442 MB |
| `fuzz_component_streams` | mercury | native arm64 | yes | 301 s | 11,015,253 | 36,595 | 420 | 603 | 8 -> 74 | 413 MB |
| `fuzz_component_streams` | mars | native x86_64 | yes | 121 s | 5,397,979 | 44,611 | 449 | 616 | 8 -> 58 | 417 MB |
| `fuzz_raster_plan` | mars | native x86_64 | yes | 301 s | 12,390 | 41 | 379 | 1,291 | 16 -> 141 | 374 MB |
| `fuzz_raster_archive` | mars | native x86_64 | yes | 301 s | 2,548,480 | 8,466 | not logged | not logged | 1,091 -> 2,035 | 817 MB |

Every run ended with no crash, no out-of-memory and no timeout. The peak RSS of 413 to 576 MB is the process, libFuzzer and the sanitizer included, and the limit libFuzzer was given was 2,560 MB (the 2,048 MB `max_alloc_bytes` of the P4.8 budget plus 512 MB for the runtime): an execution over it is an `oom` artifact and would be a finding. Every target went past a million executions in its smoke budget on both architectures, the least being 2.48 million for the decompress boundary on x86_64.

The same targets also run on stable Rust without libFuzzer, so the pull request gate does not need a nightly toolchain: `PVEC_FUZZ_EXECUTIONS=3000000 cargo test --release -p pvec-fuzz --test smoke -- --nocapture` ran three seeds of 3,000,000 executions per target (54 million in about 40 seconds on the MacBook), with the allocator counted per execution against the same budget. That driver is not coverage guided and is the weaker evidence; it is the one a test can run every time.

## The raster targets (issues #218 and #219)

The smoke budget of a pull request for the raster work is 300 seconds a target, run on MARS (native x86_64, one container, two cpus) with `tools/fuzz.sh --host mars --seconds 300 fuzz_raster_index fuzz_raster_headers fuzz_directory_traversal`. `fuzz_directory_traversal` has the kind 9 and kind 10 seed entries of issue #216 in its corpus, which is where the traversal changed. No run produced a crash, an out-of-memory or a timeout.

| target | host | platform | time | executions | exec/s | edges | features | corpus | peak RSS |
|---|---|---|---|---|---|---|---|---|---|
| `fuzz_raster_index` | mars | native x86_64 | 301 s | 38,193,245 | 126,887 | 479 | 1,159 | 69 -> 102 | 457 MB |
| `fuzz_directory_traversal` | mars | native x86_64 | 301 s | 7,927,434 | 26,336 | 4,251 | 9,976 | 257 -> 1,067 | 466 MB |
| `fuzz_raster_headers` | mars | native x86_64 | 301 s | 80,509,768 | 267,474 | not kept | not kept | 147 -> 520 | 624 MB |

The edge and feature counts of the headers run were not kept (the log keeps its last forty lines). The index target plateaus early (479 edges after 1.3 million executions): its parser is a short chain of checks, and the structure-aware mutator keeps the length so the counts keep adding up. The corpus of the run lives in a docker volume that `tools/fuzz.sh` removes at the end unless `--keep-corpus` is given; the seeds are rebuilt from the tiler by `seed-corpus`, so nothing is lost by that.

The four hour nightly of the two raster targets (issue #219), `tools/fuzz.sh --host mars --seconds 14400 --keep-corpus`, one container each, started 2026-10-31 about 04:00 PDT: no crash, out-of-memory or timeout, and no file in any artifact directory.

| target | host | platform | time | executions | exec/s | corpus | peak RSS |
|---|---|---|---|---|---|---|---|
| `fuzz_raster_index` | mars | native x86_64 | 4.0 h (14,400 s) | 2,245,200,601 | 155,905 | 69 -> 105 | 652 MB |
| `fuzz_raster_headers` | mars | native x86_64 | 4.0 h (14,400 s) | 4,772,243,633 | 331,382 | 147 -> 615 | 713 MB |

Both are far past 10^6 executions. The corpora are in the docker volumes `pvec-fuzz-corpus-r219n-index` and `pvec-fuzz-corpus-r219n-headers` on MARS.

## The long run (P7.8, issue #190)

`--seconds` is per target and the targets of one invocation run one after the other, so six targets at 14,400 s on one host is 24 hours. To fit the window I ran separate `tools/fuzz.sh` invocations in parallel, one container each (`--cpus 1`, libFuzzer is single threaded), each with its own `RUN_ID` and its own corpus volume (`CORPUS_VOL`), after installing the toolchain volume once on every host (a first run of `tools/fuzz.sh --seconds 1 fuzz_header`) so they did not race on it. All of it started at 00:07 PDT on 2026-10-28 and ended by 04:12.

| target | host | platform | time | executions | exec/s | corpus | peak RSS |
|---|---|---|---|---|---|---|---|
| `fuzz_directory_traversal` | nas | native x86_64 | 4.0 h (14,400 s) | 124,787,740 | 8,665 | 206 -> 1,198 | 650 MB |
| `fuzz_decompress_boundary` | nas | native x86_64 | 4.0 h (14,400 s) | 103,382,149 | 7,178 | 409 -> 866 | 426 MB |
| `fuzz_header` | mars | native x86_64 | 1.94 h (7,000 s) | 805,371,179 | 115,036 | 206 -> 685 | 533 MB |
| `fuzz_immediate_blocks` | mars | native x86_64 | 1.94 h (7,000 s) | 1,398,219,331 | 199,717 | 40 -> 79 | 495 MB |
| `fuzz_advanced_blocks` | mercury | native arm64 | 1.94 h (7,000 s) | 415,395,283 | 59,333 | 57 -> 286 | 536 MB |
| `fuzz_component_streams` | mercury | native arm64 | 1.94 h (7,000 s) | 323,627,667 | 46,225 | 8 -> 74 | 409 MB |

Every run ended with no crash, no out-of-memory and no timeout (no file in any artifact directory), and every target is far past 10^6 executions.

I did not give every target 4 hours. Only the two targets on nas ran the full 4 hours. Mars and mercury are shared with benchmark runs, so I kept each to one container, which meant two targets one after the other at 7,000 s (1.94 h) each. Jupiter was not used: Docker Desktop was not running on the MacBook and I left it alone. The two nas targets are also the slowest per second because the container had one cpu, so their count is lower, still more than 100 million.

## Findings

None. Neither the 187 million libFuzzer executions of the smoke runs, the 3.17 billion of the long run, nor the 54 million executions of the smoke driver found a crash, an assertion failure, an out-of-memory or a hang, so there is no reproducer to check in and `tests/regressions/` holds only its README. The replay test is in place (`crates/pvec-fuzz/tests/regressions.rs`): the first crash lands there as a file named for its target, with the bounds or limit check that fixed it named in the pull request.

## Capability matrix

`crates/pvec-fuzz/tests/capability_matrix.rs` is an ordinary test. It reads the pairs P7.6 declared in `tests/compat/matrix.txt` (thirty-two, with the outcome written in the fixture), builds the six readers (`S_old`, `S_new`, `S_raster`, `S_150`, the tagged 0.1.0 reader, this build), and checks that each declared pair keeps its outcome, that every one of the 6 x 34 reader and file crossings is consistent (`negotiate` refuses exactly when `open` does, with the same rule; a degraded open skips only declared capabilities and validates; negotiation is deterministic) and that the geometry read is the same whichever reader opens the file. Another test edits a declared outcome and shows the harness disagrees, which is what turns the matrix red when an outcome changes.

## Running it

```
tools/fuzz.sh --host mercury --seconds 300                      # all ten targets, arm64, the smoke budget
tools/fuzz.sh --host mars --seconds 300 fuzz_header             # one target, native x86_64
tools/fuzz.sh --host jupiter --no-checksum-gate fuzz_directory_traversal
tools/fuzz.sh --host mars --seconds 14400                       # the nightly: 4 hours per target, one after the other
RUN_ID=a CORPUS_VOL=corpus-a FUZZ_CPUS=1 tools/fuzz.sh --host nas --seconds 14400 fuzz_header   # parallel: one invocation per target, toolchain volume filled first
```

Crash reproducers come back to `.fuzz-out/<run>/<host>/<target>/`. Hosted CI is off, so nothing schedules the nightly; the long run above was started by hand.

## What is not claimed

* The nightly of the two raster targets ran 4.0 h each on MARS (see "The raster targets"); the other six targets were not rerun. It was one container each, one cpu, so the counts are one core's.
* `fuzz_raster_plan` (pvec#220) first ran 300 seconds on mars (native x86_64): 12,390 executions with no crash, the row above. It ran the 4 hour budget later, on native arm64 (run macA, 14,400 s, 7,890,117 executions, no crash, in the table of the four hour run of issue 410), and has not run 4 hours on x86_64. In that first run the throughput was 41 executions a second against thousands for the others, because one input could make the plan look at a window of a million cells, which was the old bound (`MAX_WINDOW_CELLS`, now 65,536 after the slow unit of pvec#410); mars was also loaded by other jobs during the run (its load average was above 40).
* Four of the six targets ran 1.94 hours, not 4 (see the long run above); only `fuzz_directory_traversal` and `fuzz_decompress_boundary` ran the full 4 hours, on x86_64 only. Neither architecture ran every target for 4 hours. All six passed 10^6 executions with no crash, and the extra two hours of coverage guided search on those four finished in the issue 410 run (all four at 14,400 s in the table of the four hour run of issue 410).
* The x86_64 results are 120 seconds, not the stated 300. The arm64 ones are the stated budget.
* The P8.1 benchmark corpus and the EPIC O gold fixtures are not in the seed corpus (see above), and the P2.8 and P4.8 conformance gates they would be judged by are not on main.
* Fuzzing the exporters, converters and a WASM host embedding is out of scope (phase 6, EPICs N, O and M).

## The long run (issue 350, E4.3)

`fuzz_vector_plan` (pvec#345) and `fuzz_decompress_boundary` (extended over `decompress_into` and a recycled buffer, pvec#336) each ran the full 4 hours (14,400 s, eight chunks of 1,800 s) from 2026-12-13 00:34Z to 04:33Z. Both ran together in one fenced container on the MacBook (arm64, `--cpus 2 --memory 3g`, one libFuzzer process each, `-rss_limit_mb=1200 -timeout=10`), at head 74cfc0a. No crash, no out-of-memory kill, and no assertion failure.

| target | host | platform | time | executions | exec/s | corpus | peak RSS |
|---|---|---|---|---|---|---|---|
| `fuzz_vector_plan` | macbook | native arm64 | 4.0 h (14,400 s) | 266,567,463 | about 20,000 | 18 -> 1,246 | 482 MB |
| `fuzz_decompress_boundary` | macbook | native arm64 | 4.0 h (14,400 s) | 212,032,386 | about 15,000 | 433 -> 887 | 444 MB |

Each target also got one `timeout` artifact, in chunk 1 (about 01:33Z), both reported as "timeout after 1143 seconds" at the same moment. The two inputs (22,664 bytes and 53 bytes) replay in 25 ms and 21 ms, so the stall was the host (the Docker VM paused on a busy MacBook) and not the input. Chunk 1 ended early because libFuzzer exits on a timeout, and the next chunk resumed from the corpus, so the seconds are counted per chunk and chunk 1 ran fewer executions than the others. The logs and the artifacts are in the docker volume `pv350-fuzz-out`. The other nineteen targets got their four hours in the issue 410 run, see the table of the four hour run of issue 410.

## Identity targets, 300 second smoke (issue 405)

Run on mars (native x86_64) at main 2478bdb with `tools/fuzz.sh --host mars --seconds 300 fuzz_identity_blocks fuzz_id_map fuzz_identity_carry`, one target after the other.

| target | executions | libFuzzer exec/s | executions / exec/s (s) | corpus | peak RSS |
|---|---|---|---|---|---|
| `fuzz_identity_blocks` | 557,474 | 1,852 | 301 | 23 -> 240 | 413 MB |
| `fuzz_id_map` | 64,581,678 | 191,637 | 337 | 45 -> 93 | 551 MB |
| `fuzz_identity_carry` | 1,558,654 | 4,979 | 313 | 29 -> 433 | 561 MB |

No crash, no out-of-memory, no timeout, so there is no reproducer to add to `tests/regressions/`. Each run had a 300 second budget (`-max_total_time=300`); `exec/s` is libFuzzer's own `stat::average_exec_per_sec`, which it averages on its own clock, so executions divided by it comes out a little over 300 and is not a wall time. The identity row of `docs/FREEZE-v1.md` stays NOT FROZEN: it waits on the read side at the facade root and the 1e7 run, and on the last box of issue 405 (the row updated from these runs). The three also ran 14,400 s in the issue 410 run (idn, native x86_64), see the table of the four hour run of issue 410.

## Run of issue 551 (2026-12-22)

`fuzz_component_streams` ran the four hour budget after the text_font round trip and its seed went in (sources at e6dcbea of pvec#552), on MARS (native x86_64) in one devq container (2 cpus, 3 GiB, no swap) with libFuzzer from nightly Rust and `cargo-fuzz` 0.13.2, with `-rss_limit_mb=2560 -timeout=10`: 14,401 s, 328,815,326 executions at 22,832 a second, peak RSS 431 MB, corpus 10 to 291 (coverage 1,356, features 2,040), no crash, no out-of-memory, no timeout. Only this target ran, and only on amd64.
