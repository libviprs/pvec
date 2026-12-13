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
4. **One optional capability with cold blocks, and an id map beside the artifact (E-D27).** Capability 30, kinds 13 to 16, in no plan. The first revision stores nothing per entity. The map is derived data, named by SHA-256 in the header.
   * Lost: a stable id column inside the hot block, 8 bytes on every entity of every viewport read.
   * Lost: a sidecar for the ids too, since the first copy of the file loses them.
5. **Proven by tests, priced by rows (E-D28).** Red-first tests for the three promises and a model-based test a thousand revisions deep. Costs are report rows and none is a gate.
   * Lost: a byte budget per entity as a gate.
   * Lost: rely on the determinism tests, which say nothing about the second revision.

## Consequences

`docs/ENTITY_ID.md` keeps `EntityId` file-local and replaces its refusal of identity across artifacts with the three promises. The format version stays at 1.5.0, the step issue 346 took, because both land before a release. The first step covers the container; `docs/IDENTITY.md` section 7 lists what moves to a follow-up. Issue 400 then finished the pieces that change how the file is laid out, before the freeze: kind 14 pages carry a codec (deflate when smaller, raw when not), the header is 128 bytes with a page encoding, a flags word and reserved bytes, and kinds 15 and 16 are reserved and specified under capability 30 with no writer. The capability stays at 1.0.0 and the format version at 1.5.0, because nothing has been released with capability 30 and the registry snapshot, and its digest in `docs/FREEZE-v1.md`, did not change (its entries carry no layout text). Delta coding, the lookup pages and the index are still to come, and the header already says which of them a file has.
