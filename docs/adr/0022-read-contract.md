# ADR 0022: The READ contract between PVec, libviprs and a viewer

Status: Accepted, 2026-12-12. Tracks #331 (E1.1), part of EPIC E (#330). The map of what exists is `docs/READ_MAP.md`. The viewer's side is the READ runtime EPIC, iasbuilt/planviewer#1589 (Gitea), which links this page, and this page links it back. Builds on ADR 0016 (mapped source), ADR 0017 (instances) and ADR 0020 (the viewer).

I ran no benchmark for this ADR. The numbers in it are read from the code at pvec `0ccc6a1` and libviprs `29b6299`.

## Context

Two specs drive this work: the 2D refactor spec and the unified architecture spec it sits under. Both were written from a source review. They disagree with each other (the architecture spec wants the borrowed-view, accounting, identity, batch and error interfaces agreed before either side builds, its gate G1, while the 2D spec puts "stabilize the public API" last) and with the code (the architecture spec gives range coalescing to "shared transport", and coalescing needs the block directory). The architecture spec says a conflict is resolved by ADR before anything is built, so this is that ADR. Other issues' code does not wait for it, only their merge does.

## Options

For the ADR as a whole, three options.

1. **One ADR per conflict.** Four small files nobody reads together, and the decisions lean on each other (ownership, identity and the two doors).
2. **No ADR, a section in the EPIC.** The architecture spec asks for an ADR by name, and an EPIC body is not where a later reader looks for a decision.
3. **One ADR with the decisions numbered** (chosen). The cost is that it is long, and a reversal of one decision needs a short superseding note rather than a file of its own.

The platform for any number cited here is the code itself (native x64 and arm64 read the same limits table), so no timing is claimed.

## Decision

Option 3, with six decisions. Each names the two options that lost.

1. **Ownership.** PVec owns the format-aware half: which blocks a view needs, how they coalesce into ranges, the decoded block and its lease, exact evaluation and queries, the budget hook as a trait, and the identity records inside the artifact. A viewer owns HTTP, authorization, the encoded byte cache and its persistence, the arbiter behind the hook, scheduling across documents, and everything from the caller's sink to the GPU. `HttpRangeSource` stays in PVec as the reference for the validator rules (a 200 refused, a weak ETag refused), not as anybody's product transport.
   * Lost: coalescing in "shared transport", as the architecture spec has it. It needs the block directory, which only PVec reads.
   * Lost: the viewer decodes and leases blocks itself. Two implementations of the checksum and limit rules would drift, and the format's refusals would be tested on one side only.
2. **Contract first, stable last.** The contract (borrowed views, accounting, identity, batch, errors) lands now behind `unstable-stream` and is promoted in #348 (E4.1). Both specs hold: the architecture spec's gate G1 is met by the contract, and the 2D spec's last phase is the promotion.
   * Lost: wait for the stable API before the viewer builds. The viewer would build against guesses for the whole EPIC.
   * Lost: stabilize now. It freezes shapes before the measurements of #335 (E1.5) say which ones stay.
3. **Identity.** Two ids, two jobs. `EntityId` stays a file-local, dense u32: blocks, tiers and streams index by it, and nothing here widens it. Beside it an entity has a stable id that survives a recompile of the same source and is never reused (the owner's decision of 12 December, E-D24 to E-D28). It is allocated from the source's own keys and carried forward from one compile to the next, it lives in cold blocks no viewport read touches, and its format gets its own ADR in #347 (E3.8), which is the place that decides it. A document and a revision are the host's and the artifact's (#346, E3.6). An instance path is part of an entity's key and of its provenance, because the artifact is curve-only (ADR 0017).
   * Lost: widen `EntityId` to u64. Every hot column and index entry grows for a property only cold lookups need.
   * Lost: key by provenance handle. A block member carries its outermost INSERT's handle, so it is not unique.
4. **Numbers.** `Limits::DEFAULT` and `Limits::BROWSER` stay the hard ceilings. The spec's 256 MiB and 1 GiB working sets are report profiles, and 100M entities is a writer-only target: `BROWSER` refuses anything over 16.7 million entities (1 << 24) by design.
   * Lost: make the two working sets the limits. A limit that is a report number refuses files the ceilings accept, or loosens a ceiling the hostile corpus is tuned to.
   * Lost: raise the `BROWSER` entity cap to 100M. It is a refusal rule for hostile input, not a capacity figure.
5. **Letters.** The specs call this EPIC "P". Here P is PVec Core v1 (#1), so this is E.
   * Lost: keep P. It collides with an existing EPIC in this tracker.
   * Lost: use B, the letter that was skipped. It reads as an earlier EPIC that was never written.
6. **Two doors.** A consumer reaches PVec through the facade (a stable root and an `unstable` module behind the `unstable-stream` feature) or through the component crates. The viewer uses the component crates at one exact revision and won't ship with an unstable feature on. So "unstable" is a statement about the facade: the planner types of `pvec-stream` stay out of its stable root through 0.2.0, a consumer on the component crates plans without any feature, and what it is owed for a shape change is a migration note and a consumer test that breaks first. The two distance functions are defined in the facade, so they are the one item such a consumer needs the feature for, and #340 (E2.5) moves them out early.
   * Lost: require the feature from the viewer. It won't ship with it on.
   * Lost: make the planner types stable now. It freezes them before #345 (E3.5) changes what a request says.

## Consequences

* Every other issue in the EPIC cites this ADR for who owns its interface, and none merges before it does.
* The viewer's EPIC lists, per interface, the issue here that supplies it, and links this page.
* A reader of `READ_MAP.md` sees each gap with its issue, and the test keeps the paths honest.
* A producer or consumer that wants a different split writes a superseding ADR, not an edit here.

## Reversal threshold

Reopen decision 6 if the viewer ships with `unstable-stream` on, or if a shape change reaches a consumer on the component crates without its consumer test breaking first in 2 consecutive releases. Reopen decision 4 if the hostile corpus is re-tuned to a different ceiling than 1 << 24 entities. Reopen decision 1 if a second viewer needs a different split of the byte cache than the one here.
