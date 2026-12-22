# ADR 0025: The font of text records

Status: Accepted, 2026-12-21. Tracks pvec#551 and adds capability 32. Amends ADR 0014, which left the meaning of text and fonts to later work, and `docs/PAINT.md` section 10, which said the text stream names no font.

I ran no benchmark for this ADR. The sizes in it are arithmetic.

## Context

A text record (capability 16) has an entity, an anchor, a cap height, a rotation and a string, and nothing about the face. A plan sheet that a PDF sets in ArialNarrow, ArialMT, Arial-ItalicMT and ArialNarrow-Bold comes out in one regular face stretched to the advance, so the grid bubble labels and titles look lighter than the PDF. The text record has no spare bits and its payload is consumed exactly (COMP-02), so one extra byte makes every existing reader refuse the stream.

## Decision

1. **Capability 32 `text_font`, a component stream beside the text stream.** Optional for good, version 1.0.0, min reader 1.0.0. Stream 16 keeps every byte, and a file without fonts is byte for byte what 1.6.0 writes. Id 31 stays retired (pvec#488), so the new id is 32.
   * Lost: text stream 2.0 with a face index on every record. Cleaner to read, but every 1.x reader skips a 2.0 stream whole, so old viewers would lose all their text. That belongs to a v2.
   * Lost: the font in the hidden anchor's line style name. It ships with no format change, but it is a string convention nothing validates, and it does nothing for DWG text.
2. **A table of faces and runs of records.** The payload is a header of 8 bytes (face count 1 to 4,096, run count 1 to 2^20), then the faces, then the runs, little endian and consumed exactly. A face is 8 bytes plus its name: family class u8 (0 unknown, 1 sans, 2 serif, 3 monospace, 4 script, 5 symbol, 6 stroke), style flags u8 (bit 0 bold, bit 1 italic, bit 2 narrow, the rest zero), weight u16 (0 not stated, else 1 to 1,000), width u16 in percent (0 not stated, else 25 to 400), name length u16 (0 to 127) and the name in UTF-8. A run is 12 bytes: the first text record, the count (at least 1) and the face index. Runs ascend strictly with no overlap. For the four fonts of that sheet it is 80 bytes of faces and 12 bytes per change of font.
3. **The flags are the truth, the numbers refine them.** Regular is flags 0. Every viewer can honour the class and the three flags; a PDF mostly says bold through its name, with no `/FontWeight`. When a number is stated it agrees with its flag: bold is weight 600 and up, narrow is width 90 and down. A face that disagrees with itself is refused.
4. **The name is a hint.** It is the base font name without the subset tag (`ArialNarrow-Bold`), empty when there is none, with no control or bidi character. A viewer matches it against names it already knows. It is never a path, a URL or something to paste into a font string.
5. **The font never changes layout.** The anchor, the cap height, the rotation and the advance of the anchor entity stay the truth. A record no run names has no font and draws as it does today.

## Refusals

COMP-01 to 05, 07, 09, 11, 12 and 28 as everywhere else, and two new rules: COMP-30, a name that holds a control or bidirectional formatting character, and COMP-31, a face whose weight or width is out of range or contradicts its bold or narrow flag. A run past the last text record is COMP-22 at validation.

## Consequences

The format goes from 1.6.0 to 1.7.0, the seventh new optional capability step of `docs/MIGRATION.md`. Container 1.0, capability 16, `min_reader` and the wasm ABI do not move. The 0.1.0 and 0.2.0 readers skip the frame by its length and open the file degraded with the same geometry and text (`tests/compat/matrix.txt`). Nothing frozen is reinterpreted: `docs/FREEZE-v1.md` takes the new registry digest and version. The registry lint now also runs against the published 0.2.0 snapshot, `tests/compat/registry-0.2.0.toml`.

What this does not do: write the stream from a PDF or a DWG (libviprs) or draw it (planviewer). Those follow this step. The corpus golden is `tests/compat/blueprint-mix-32-text-font.pvec` (twelve text records, four faces, one record with no run), written by `crates/pvec-container/tests/issue_551_text_font_golden.rs`, and the 0.1.0 reader walks it in `crates/pvec-conformance/tests/issue_e42_walk.rs`: it opens the file and decodes every block to the bytes the current reader decodes.
