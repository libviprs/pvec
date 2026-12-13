# ADR 0023: Stable entity ids

Status: Accepted, 2026-12-12. Tracks #347 (E3.8), part of EPIC E (#330). Amends ADR 0022's identity record and `docs/ENTITY_ID.md`, which said an id is file-local and promised nothing across artifacts. The owner decided on 12 December that an entity id has to survive a recompile of the same source.

I ran no benchmark for this ADR. The sizes in it are arithmetic, and each becomes a report row.

## Context

A viewer keeps bookmarks, pins, selections and markup anchors that point at entities, and a drawing gets re-issued. Until now every one of those died at the next conversion, because `EntityId` is a dense index assigned in the writer's canonical order.

## Decision

Five decisions. Each names the two options that lost. The layouts and rules are `docs/IDENTITY.md`.

1. **What survives (E-D24).** Same inputs give the same bytes, ids included. A new revision keeps the id of every entity whose key is still there, and an edited entity keeps its id and is marked changed. A retired id is never handed out again in its lineage, and a successor link exists only where the producer proves it from keys.
   * Lost: determinism only, which is what 0.1.0 has and why a bookmark dies at every re-issue.
   * Lost: let the id follow the geometry, which makes an entity lose its id exactly when somebody revises it although its handle says it is the same one.
2. **Allocated and carried forward (E-D25).** A u64 per entity from a counter that never goes back, kept across compiles by joining the new keys with the previous id map. `EntityId` is not touched.
   * Lost: hash the key into the id. Nothing to carry, but a re-added key gets its old id back by construction, 64 bits collide at about 1 in 500 at the entity ceiling, and retired cannot be told from never existed.
   * Lost: make `EntityId` itself stable. Ids stop being dense, which Tier 0 and the entity table rely on, and every hot id array grows from 4 to 8 bytes.
3. **The key is the source's own identity (E-D26).** The producer decides the key (libviprs#1834). Where the source has none the promise is smaller, and that is the producer's to document.
   * Lost: one content key for every source, which throws handles away.
   * Lost: match by nearest geometry when a key is gone, where a wrong match is silent.
4. **One optional capability with cold blocks, and an id map beside the artifact (E-D27).** Capability 30, kinds 13 and 14, in no plan. The first revision stores nothing per entity. The map is derived data, named by SHA-256 in the header.
   * Lost: a stable id column inside the hot block, 8 bytes on every entity of every viewport read.
   * Lost: a sidecar for the ids too, since the first copy of the file loses them.
5. **Proven by tests, priced by rows (E-D28).** Red-first tests for the three promises and a model-based test a thousand revisions deep. Costs are report rows and none is a gate.
   * Lost: a byte budget per entity as a gate.
   * Lost: rely on the determinism tests, which say nothing about the second revision.

## Consequences

`docs/ENTITY_ID.md` keeps `EntityId` file-local and replaces its refusal of identity across artifacts with the three promises. The format version stays at 1.5.0, the step issue 346 took, because both land before a release. The first step covers the container; `docs/IDENTITY.md` section 7 lists what moves to a follow-up.

## Addendum, 13 December: page order, capability 30 is provisional in 0.2.0 (issue 429)

The count the 25% rule asked for is in `docs/IDENTITY.md` section 8 and `docs/bench/identity-counts.csv` (issue 402): over the 199 recorded box selects the mean share of id pages touched is 31.6% for architectural-1e6 and 27.6% for spline-heavy-1e6 in entity order, 45 to 64% at 1e5 entities (four pages), and a quarter-side box touches 32.5% and 30.5% at 1e6. Hilbert-ordered ids bring the 1e6 means to 25.0% and 21.6%, which is not a margin.

Decision: I keep the layout (kind 14 pages of 32,768 ids in `EntityId` order) and mark capability 30 provisional in 0.2.0. The order is not switched to leaf-aligned blocks or Hilbert ids, because the count gives no margin and its order is the generator's, not a converter's, so a real drawing could be better or worse and I cannot measure one before the freeze. Provisional means the page layout (and only that: the header, the id map and the three promises stay) may change before capability 30 is declared stable, and a consumer must not store pages or depend on their order. The registry has no provisional status, so `status` stays `active` and the word is carried by `docs/FREEZE-v1.md` and the release notes.

Left to close it: the same count over the ids of a real DWG compile (libviprs), and a row for smaller pages. Payload blocks and read plans do not depend on kinds 13 and 14, so either change moves only those blocks.
