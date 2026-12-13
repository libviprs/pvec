# E4.4 corpus digests across targets

`crates/pvec-bench/tests/issue_e23_golden_corpus.rs` digests the tessellation of every entity of three corpus entries, the 1e5 spline-heavy one included, in two contexts. `tools/e44-corpus.sh` ran it as a release build natively on arm64 (aarch64, glibc, MacBook container) and amd64 (x86_64, glibc, NAS container), and as a release build for wasm32-wasip1 under node 22 WASI (run in the arm64 container). The rows split each entry in two: the curves that call no libm function (`exact`) and the circles, ellipses and conics built on them (`FR-LIBM`).

| row | ctx | arm64 | amd64 | wasm32 |
| --- | --- | --- | --- | --- |
| architectural-1e3 | 0 | 0x3b3416a75ce0a173 | 0x3b3416a75ce0a173 | 0x0244b562cf686f40 |
| architectural-1e3 | 1 | 0xf54a9e80532419b9 | 0xf54a9e80532419b9 | 0x3efdf704b52e1df3 |
| pathological-1e3 | 0 | 0x104ca8e93e3510e3 | 0x104ca8e93e3510e3 | 0x104ca8e93e3510e3 |
| pathological-1e3 | 1 | 0xb019d0d7c0a3c5ad | 0xb019d0d7c0a3c5ad | 0xb019d0d7c0a3c5ad |
| spline-heavy-1e5 | 0 | 0x82d7b3df954bee4e | 0x82d7b3df954bee4e | 0x83b06aaee24923b4 |
| spline-heavy-1e5 | 1 | 0x3ac9bbf7c3493250 | 0x3ac9bbf7c3493250 | 0x42593d002621ec43 |
| architectural-1e3 exact | 0 | 0xb7f02087ad48f127 | 0xb7f02087ad48f127 | 0xb7f02087ad48f127 |
| architectural-1e3 exact | 1 | 0xcc6c4f1e52684270 | 0xcc6c4f1e52684270 | 0xcc6c4f1e52684270 |
| pathological-1e3 exact | 0 | 0x6f31368bd22bf6ba | 0x6f31368bd22bf6ba | 0x6f31368bd22bf6ba |
| pathological-1e3 exact | 1 | 0x934267215fd1bd4c | 0x934267215fd1bd4c | 0x934267215fd1bd4c |
| spline-heavy-1e5 exact | 0 | 0x42cbeb85197935f1 | 0x42cbeb85197935f1 | 0x42cbeb85197935f1 |
| spline-heavy-1e5 exact | 1 | 0x0d0b7e613b4bfef7 | 0x0d0b7e613b4bfef7 | 0x0d0b7e613b4bfef7 |
| architectural-1e3 FR-LIBM | 0 | 0x455f35b8f3c9b691 | 0x455f35b8f3c9b691 | 0x204b06db07d5421a |
| architectural-1e3 FR-LIBM | 1 | 0xe7058f38fdcee1e4 | 0xe7058f38fdcee1e4 | 0x38d7e24012eaaafe |
| pathological-1e3 FR-LIBM | 0 | 0x236c064e9e281748 | 0x236c064e9e281748 | 0x236c064e9e281748 |
| pathological-1e3 FR-LIBM | 1 | 0x7b1f5b0eba23fe2c | 0x7b1f5b0eba23fe2c | 0x7b1f5b0eba23fe2c |
| spline-heavy-1e5 FR-LIBM | 0 | 0x2c1cd8c9e19bb80e | 0x2c1cd8c9e19bb80e | 0x5e5f3f2969dcda30 |
| spline-heavy-1e5 FR-LIBM | 1 | 0xb2f105a168d6fcfa | 0xb2f105a168d6fcfa | 0xf9c00fb5d5b7760d |

arm64 and amd64 agree on every row. wasm32 agrees on every `exact` row and differs only in the `FR-LIBM` rows of the two entries that hold circles or ellipses (and in the whole-entry rows that contain them). `issue_351_the_corpus_digests_agree_across_arm64_amd64_and_wasm32_except_fr_libm` (ignored without `PVEC_E44_DIR`) fails on any other difference, and `issue_351_the_curves_without_a_libm_function_have_the_same_digest_on_every_target` checks the `exact` rows against a table on whichever target runs it. The wasm32 build run on the amd64 host segfaulted under node 22 on the NAS, so there is no wasm32 column from amd64; the module is the same bytes, so the arm64 run stands for it.

The float rule FR-LIBM that explains the differing rows is in `docs/READER.md`.

## Artifact bytes, native against wasm32 (#413)

On architectural-1e5, mep-1e5 and industrial-1e5 the artifact has a different length on wasm32 (architectural-1e5: 0x1b9ff0 native, 0x1b9898 wasm32), while the decoded curves are equal. `issue_413_artifact_blocks` groups the blocks of each artifact by kind, subtype and codec and compares stored lengths and digests of the stored and the decoded bytes (arm64 native against wasm32-wasip1, node 22, MERCURY, one run).

- Decoded bytes of every group: equal on all three entries.
- Stored bytes: equal in every group except one per entry, kind 3 subtype 3 (an advanced arena), codec 1 (LZ4): 60,268 against 58,392 bytes on architectural-1e5, 281,753 against 275,998 on mep-1e5, 377,984 against 369,909 on industrial-1e5. Every deflate group and every block stored as it is has the same digest on both targets.
- Cause: `lz4_flex` picks its match-finder hash by pointer width (`hash5` over a 64-bit read on 64-bit targets, `hash` over 32 bits otherwise, `block/hashtable.rs`), so it finds different matches and writes different, equally valid, LZ4 blocks. `issue_413_lz4_stores_bytes_that_depend_on_the_pointer_width_and_decode_alike` compresses one fixed 256 KiB buffer and pins 83,962 bytes on 64-bit and 85,545 on 32-bit, and checks both decode to the buffer.
- No float rule is involved: these artifacts hold no Tier 0 block, and the FR-LIBM rule of `docs/READER.md` does not reach the writer. The rule that applies is `docs/CONTAINER.md` section 4.7: a compressed artifact is canonical for the codec version and the pointer width.

A comparison of artifact bytes across targets is therefore made per group on the decoded bytes, or within one pointer width.

## The 1e5 entries, native against wasm32, split by float rule (#413)

`issue_413_corpus_digests` digests architectural-1e5, mep-1e5 and industrial-1e5 in rows: the artifact, the decoded curves, the tessellation of the whole entry, of the curves without a libm function (`tessellated-exact`) and of the circles, ellipses and conics built on them (`tessellated-libm`), the read plan of the whole drawing (decoded bytes and block ids per request, not the stored ranges), and the answers of a pick index over every curve at one probe point for every curve whose position n in the entry has n % 250 == 0, the circles, ellipses and conics among them skipped. `issue_413_corpus_up_to_1e5_agrees_native_and_wasm32_except_fr_libm_and_lz4_bytes` compares the runs of `tools/e413-corpus-wasm.sh` (arm64 native against wasm32-wasip1 under node 22, MERCURY, one run). The same script on MARS (amd64, rust 1.99.1, `DH=dh.sh tools/e413-corpus-wasm.sh mars <out>`) gave native-amd64 and wasm-amd64, and with the four files together the compare test passed: native-amd64 equals native-arm64 and wasm-amd64 equals wasm-arm64 on every row, so the amd64 box of issue 413 is answered.

- Equal on wasm32 and native: decoded curves, `tessellated-exact`, plan, pick, on all three entries.
- Different: `tessellated-libm` (and so the whole-entry tessellation), explained by FR-LIBM of `docs/READER.md`; artifact, length, head and tail, explained by the LZ4 pointer-width finding above.
- Two native runs of the same pointer width (arm64 and amd64) must agree on every row, with no rule; the test enforces it when both files are in the directory.
