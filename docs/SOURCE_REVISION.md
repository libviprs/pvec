# The source revision record

Capability 29 `source_revision` (issue 346, EPIC E) says what an artifact was compiled from. It is one optional block of kind 12, read at open, and nothing else in the file depends on it: a reader that does not know capability 29 skips the block from its directory entry and reads the same geometry (`Effect::Uncomponented`, `docs/COMPATIBILITY.md`). The registry class is component, so it can never be declared required (`NEGOTIATE-04`).

It is not a stream of the component block, and it is not a calibration. It is a claim by the producer about the source it read, kept next to the artifact digest (which covers every byte of the artifact, this block included) so a host can key a document by both.

## 1. The block

Kind 12, `cell` 0, `subtype` 0, `count` 1, no flag, no bounds, codec 0, capability 29. The writer puts it after the calibration (kind 11), because the directory ascends by kind (LAYOUT-04), so a re-calibration moves it and the blocks after it. A second kind 12 entry, or one with a `cell`, `subtype` or flag set, is `SRC-06` for the record only.

All numbers are little-endian.

| offset | bytes | field |
|---|---|---|
| 0 | 2 | `version`, 1 |
| 2 | 2 | `source_kind`: the producer's namespace, as in the provenance stream |
| 4 | 8 | `source_length`: the length of the source in bytes |
| 12 | 32 | `source_digest`: SHA-256 of the source bytes as the producer read them |
| 44 | 32 | `producer_params`: SHA-256 of the canonical conversion parameters (profile, layout name, tolerances) |
| 76 | 2 | `label_len`, at most 255 |
| 78 | `label_len` | `label`: UTF-8, display only (a file name or a document id, the producer's choice, empty for none) |

The longest record is 333 bytes. The block is held to LIMIT-19 (`max_source_revision_bytes`, 1,024 in both presets) from its directory entry before a byte is fetched, and `decode_source_revision` holds its input to the same constant.

## 2. Determinism

The record is part of the bytes, so two conversions of the same source with the same parameters give the same artifact. A conversion from another copy of the same bytes gives the same record as long as the label is stable or empty, which is the producer's to keep. `EntityId` is unchanged and stays file-local.

## 3. Refusals

The rules refuse the record and never the file: a reader that meets one drops the record and keeps the linework.

| rule | error | meaning |
|---|---|---|
| LIMIT-19 | `TooLarge` | the block is stored as, or decodes to, more than `max_source_revision_bytes` (1,024), refused from the directory entry before a byte is fetched |
| SRC-01 | `Truncated` | the bytes end before the fixed part or the label does |
| SRC-02 | `UnknownVersion` | a version other than 1; nothing may rewrite the block |
| SRC-03 | `LabelTooLong` | a label over 255 bytes |
| SRC-04 | `LabelNotUtf8` | a label that is not UTF-8 |
| SRC-05 | `Trailing` | bytes left over after the label |
| SRC-06 | `Directory` | a second kind 12 block, or a kind 12 entry with `cell`, `subtype` or a flag set |

The writer refuses what a reader would refuse as `WRT-19`, carrying the `SRC-NN` rule.

## 4. What a host reads

`PvecReader::descriptor` (feature `unstable-stream` until E4.1 promotes it) gives one `ArtifactDescriptor`: the artifact digest, the source revision, the container version of the header, the declared and the skipped capabilities, the manifest unit and whether a calibration was read. `PvecReader::block_checksum` gives the stored XXH3-64 of one block, one range of eight bytes from the checksum table, for a host that caches blocks by content.

A host keys by the unit it caches. One that caches decoded or stored blocks can use `(artifact_digest, block)`. One that caches byte chunks of the file keeps its own key, since a byte range does not know what it holds. XXH3 is not a security hash: `block_checksum` is for catching rot in a cache, and trust comes from the artifact digest, which already covers the checksum table.

Per-entity fidelity stays in the producer's report and the provenance stream; the descriptor adds no per-entity flag. The id that survives a recompile is the stable id of E3.8 (issue 347), in a capability of its own.

## 5. Fuzzing

`fuzz_source_revision` (`docs/FUZZING.md`) holds a record that parses to encoding back to the same bytes.
