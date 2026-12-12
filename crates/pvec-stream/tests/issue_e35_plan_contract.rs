//! The plan contract for an outside scheduler (issue E3.5, pvec#345).
//!
//! A consumer that keeps its own scheduler above `ViewportQuery::plan_tiered` reserves budget per request before
//! it fetches, so a request has to say what its blocks decode to. These tests hold the planner to that number
//! (`decoded_bytes` on a request and on each class of metrics), to the `decoded_budget` ceiling, to the rule that
//! Tier 0 is local (a plan asks for the Tier 0 blocks of leaves that touch the viewport or its margin and no
//! others), and to the bound on stale work after a generation advance.
//!
//! The fixtures are the ones of the tier plan tests (pvec#129): a 6,400 entity drawing with and without Tier 0,
//! `rooms-1m`, and one with straddlers.
#![allow(missing_docs)]

use pvec_container::directory::BlockKind;
use pvec_container::source::{MemorySource, Recording};
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig};
use pvec_container::{BlockId, Bounds, ContainerReader, LengthUnit, Metadata, ReaderConfig};
use pvec_entity::EntityId;
use pvec_stream::{
    Aabb, EntityBox, GenerationClock, JobOutcome, LongEntity, PayloadRef, Preview, PreviewForm, Priority,
    ReadPlan, SpatialDirectory, Tier, Tier0Builder, Tier0Leaves, Tier0Params, ViewportConfig, ViewportQuery,
    build_directory, classify, payload_cells, run_job, tier0_blocks,
};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// The leaf size these fixtures are built for (the 64 of P1.6). The shipped default is `CELL_CAPACITY`.
const LEAF: u32 = 64;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn bx(a: f64, b: f64, c: f64, d: f64) -> Aabb {
    Aabb::new([a, b], [c, d]).unwrap()
}

fn eid(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

fn rooms(seed: u64, side: u32, per_room: u32, room: f64) -> Vec<EntityBox> {
    let mut rng = Rng(seed);
    let mut out = Vec::with_capacity((side * side * per_room) as usize);
    for ry in 0..side {
        for rx in 0..side {
            for _ in 0..per_room {
                let (ox, oy) = (f64::from(rx) * room, f64::from(ry) * room);
                let wall = rng.next() % 20 == 0;
                let (w, h) = if wall {
                    if rng.next() % 2 == 0 { (room * 0.9, 0.0) } else { (0.0, room * 0.9) }
                } else {
                    (rng.unit() * room * 0.04, rng.unit() * room * 0.04)
                };
                let x = ox + rng.unit() * (room - w);
                let y = oy + rng.unit() * (room - h);
                let r = |v: f64| (v * 1000.0).round() / 1000.0;
                out.push(EntityBox { id: eid(out.len() as u32), bounds: bx(r(x), r(y), r(x + w), r(y + h)) });
            }
        }
    }
    out
}

fn config() -> WriterConfig {
    WriterConfig {
        unit: LengthUnit::Millimetre,
        metadata: Metadata {
            producer_id: "pvec-stream-tests".into(),
            producer_version: "t/e35".into(),
            corpus_revision: None,
        },
        bounds: None,
        capabilities: Vec::new(),
    }
}

fn to_bounds(b: Aabb) -> Bounds {
    Bounds { min: b.min(), max: b.max() }
}

/// A Tier 0 plan over `total` entities: a preview for one in ten, the rest exact.
fn tier0_plan(total: u32) -> pvec_stream::Tier0Plan {
    let mut b = Tier0Builder::new(total, Tier0Params { max_error: 5.0 }).unwrap();
    for i in 0..total {
        if i % 10 == 3 {
            let v = vec![[0.0, 0.0], [1.5, 2.5], [4.0, 4.0]];
            let p = Preview::new(eid(i), PreviewForm::ChordPolyline, 0.5, [f64::from(i), 7.0], v).unwrap();
            b.add_preview(p).unwrap();
        } else {
            b.add_exact(eid(i)).unwrap();
        }
    }
    b.finish().unwrap()
}

/// Entities in their cells, and a Tier 0 block per leaf when `tier0` is set.
fn artifact(entities: &[EntityBox], tier0: bool) -> Vec<u8> {
    let built = build_directory(entities, LEAF).expect("directory");
    let mut w = ContainerWriter::new(config());
    for (e, cell) in entities.iter().zip(&built.cells) {
        let meta = EntityMeta { id: e.id, style: 0, cell: cell.get(), bounds: to_bounds(e.bounds) };
        w.push_line(meta, e.bounds.min(), e.bounds.max()).unwrap();
    }
    w.set_spatial_directory(built.nodes, to_bounds(built.bounds), built.bytes.clone()).unwrap();
    if tier0 {
        let plan = tier0_plan(entities.len() as u32);
        for b in tier0_blocks(&plan, entities, &built.cells).unwrap() {
            w.push_tier0_leaf(b.cell.get(), b.count, to_bounds(b.bounds), b.bytes).unwrap();
        }
    }
    w.finish().unwrap()
}

/// Long lines that cross the whole drawing, so `classify` makes straddlers of them. Their payload blocks
/// are hot blocks in the payload cells, and the Tier 0 plan covers every entity but is cut by the leaves,
/// so the straddlers are in no Tier 0 block.
fn with_straddlers() -> Vec<u8> {
    let mut all = rooms(12, 12, 250, 500.0);
    let mut rng = Rng(77);
    for k in 0..200 {
        let t = (rng.unit() * 6000.0 * 1000.0).round() / 1000.0;
        let bounds = if k % 2 == 0 { bx(0.0, t, 6000.0, t) } else { bx(t, 0.0, t, 6000.0) };
        all.push(EntityBox { id: eid(all.len() as u32), bounds });
    }
    let c = classify(&all, 4.0, LEAF).expect("classified");
    assert!(!c.long.is_empty(), "the fixture has straddlers");
    let built = build_directory(&c.local, LEAF).unwrap();
    let placeholder = |e: &EntityBox| LongEntity {
        id: e.id,
        bounds: e.bounds,
        payload: PayloadRef { block_id: BlockId(0), slot: 0 },
    };
    let cells = payload_cells(&c.scale, &c.long.iter().map(placeholder).collect::<Vec<_>>()).unwrap();
    let mut w = ContainerWriter::new(config());
    for (e, cell) in c.local.iter().zip(&built.cells) {
        let meta = EntityMeta { id: e.id, style: 0, cell: cell.get(), bounds: to_bounds(e.bounds) };
        w.push_line(meta, e.bounds.min(), e.bounds.max()).unwrap();
    }
    for e in &c.long {
        let cell = cells.iter().find(|(id, _)| *id == e.id).unwrap().1;
        let meta = EntityMeta { id: e.id, style: 0, cell, bounds: to_bounds(e.bounds) };
        w.push_line(meta, e.bounds.min(), e.bounds.max()).unwrap();
    }
    w.set_spatial_directory(built.nodes, to_bounds(built.bounds), built.bytes.clone()).unwrap();
    let plan = tier0_plan(all.len() as u32);
    for b in tier0_blocks(&plan, &c.local, &built.cells).unwrap() {
        w.push_tier0_leaf(b.cell.get(), b.count, to_bounds(b.bounds), b.bytes).unwrap();
    }
    w.finish().unwrap()
}

fn small(tier0: bool) -> Vec<u8> {
    artifact(&rooms(5, 8, 100, 1000.0), tier0)
}

fn million() -> &'static Vec<u8> {
    static M: OnceLock<Vec<u8>> = OnceLock::new();
    M.get_or_init(|| artifact(&rooms(1, 50, 400, 2000.0), true))
}

type Mem = Recording<MemorySource<Vec<u8>>>;

fn open(bytes: &[u8]) -> (ContainerReader<Mem>, SpatialDirectory, Tier0Leaves) {
    let cfg = ReaderConfig { cache_bytes: 1 << 30, ..ReaderConfig::default() };
    let r = ContainerReader::open(Recording::new(MemorySource::new(bytes.to_vec())), cfg).unwrap();
    let dir = SpatialDirectory::open(&r).unwrap().expect("a directory");
    let leaves = Tier0Leaves::new(r.entries(), &dir).unwrap();
    (r, dir, leaves)
}

fn view(x: f64, y: f64, w: f64, h: f64) -> ViewportQuery {
    ViewportQuery::new(bx(x, y, x + w, y + h), 1000.0 / w)
}

fn no_margin() -> ViewportConfig {
    ViewportConfig { prefetch_margin_px: 0.0, ..ViewportConfig::default() }
}

fn kind_of(r: &ContainerReader<Mem>, id: BlockId) -> Option<BlockKind> {
    r.entries()[id.0 as usize].block_kind()
}

// ------------------------------------------------------------ the corpus and the zoom script

fn corpus() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("small-tier0", small(true)),
        ("small-exact", small(false)),
        ("rooms-1m", million().clone()),
        ("straddlers", with_straddlers()),
    ]
}

/// Viewports from a full view down to a small window, panned over the drawing: the zoom script of the plans.
fn script(extent: f64) -> Vec<ViewportQuery> {
    let mut out = Vec::new();
    for (i, frac) in [1.0, 0.4, 0.1, 0.03].into_iter().enumerate() {
        let w = extent * frac;
        for k in 0..=i.min(2) {
            let at = (extent - w) * f64::from(k as u32) / 2.0;
            out.push(view(at, at * 0.5, w, w));
        }
    }
    out
}

fn margins() -> [ViewportConfig; 3] {
    [
        no_margin(),
        ViewportConfig::default(),
        ViewportConfig { prefetch_margin_px: 400.0, ..ViewportConfig::default() },
    ]
}

fn extent_of(r: &ContainerReader<Mem>) -> f64 {
    r.entries().iter().filter_map(|e| e.bounds).map(|b| b.max[0].max(b.max[1])).fold(1.0, f64::max)
}

fn decoded(r: &ContainerReader<Mem>, blocks: &[BlockId]) -> u64 {
    blocks.iter().map(|b| u64::from(r.entries()[b.0 as usize].uncompressed_length)).sum()
}

fn all_requests(plan: &ReadPlan) -> impl Iterator<Item = &pvec_stream::PlannedRequest> {
    plan.requests.iter().chain(&plan.deferred)
}

// ------------------------------------------------------------ decoded bytes

#[test]
fn decoded_bytes_of_every_request_is_the_sum_of_the_uncompressed_lengths_of_its_blocks() {
    let mut seen = 0;
    for (name, bytes) in corpus() {
        let (r, dir, leaves) = open(&bytes);
        for q in script(extent_of(&r)) {
            for cfg in margins() {
                let plan = q.plan_tiered(&dir, &r, &leaves, &cfg).unwrap();
                for p in all_requests(&plan) {
                    assert_eq!(p.decoded_bytes, decoded(&r, &p.request.blocks), "{name}: {:?}", p.request);
                    seen += 1;
                }
                let untiered = q.plan(&dir, &r, &cfg).unwrap();
                for p in all_requests(&untiered) {
                    assert_eq!(p.decoded_bytes, decoded(&r, &p.request.blocks), "{name} (untiered)");
                }
            }
        }
    }
    assert!(seen > 100, "the script plans real requests, saw {seen}");
}

#[test]
fn the_decoded_bytes_of_the_classes_add_up_to_those_of_the_requests() {
    for (name, bytes) in corpus() {
        let (r, dir, leaves) = open(&bytes);
        for q in script(extent_of(&r)) {
            for cfg in margins() {
                let plan = q.plan_tiered(&dir, &r, &leaves, &cfg).unwrap();
                let m = plan.metrics;
                let by_class = m.visible.decoded_bytes + m.tier0.decoded_bytes + m.prefetch.decoded_bytes;
                let by_request: u64 = plan.requests.iter().map(|p| p.decoded_bytes).sum();
                assert_eq!(by_class, by_request, "{name}");
            }
        }
    }
}

// ------------------------------------------------------------ the decoded ceiling

#[test]
fn without_a_decoded_budget_the_plan_is_what_it_was() {
    let (r, dir, leaves) = open(&small(true));
    let q = view(0.0, 0.0, 6000.0, 6000.0);
    let open_plan = q.plan_tiered(&dir, &r, &leaves, &ViewportConfig::default()).unwrap();
    let mut huge = q;
    huge.decoded_budget = Some(u64::MAX);
    assert_eq!(huge.plan_tiered(&dir, &r, &leaves, &ViewportConfig::default()).unwrap(), open_plan);
    assert!(q.decoded_budget.is_none(), "ViewportQuery::new sets no decoded budget");
}

#[test]
fn a_decoded_budget_keeps_the_requests_under_it_and_defers_the_rest() {
    for (name, bytes) in corpus() {
        let (r, dir, leaves) = open(&bytes);
        for q in script(extent_of(&r)) {
            let full = q.plan_tiered(&dir, &r, &leaves, &ViewportConfig::default()).unwrap();
            let total: u64 = full.requests.iter().map(|p| p.decoded_bytes).sum();
            for divisor in [2, 5, 50] {
                let mut capped = q;
                let budget = total / divisor;
                capped.decoded_budget = Some(budget);
                let plan = capped.plan_tiered(&dir, &r, &leaves, &ViewportConfig::default()).unwrap();
                let spent: u64 = plan.requests.iter().map(|p| p.decoded_bytes).sum();
                let alone = plan.requests.len() == 1 && plan.requests[0].request.blocks.len() == 1;
                assert!(spent <= budget || alone, "{name}: {spent} decoded over a budget of {budget}");
                if spent > budget {
                    assert!(
                        plan.requests[0].decoded_bytes > budget,
                        "{name}: a lone block bigger than the budget"
                    );
                }
                // nothing is lost: what the budget pushed out is in the deferred list
                let kept: BTreeSet<BlockId> =
                    all_requests(&plan).flat_map(|p| p.request.blocks.iter().copied()).collect();
                let wanted: BTreeSet<BlockId> =
                    all_requests(&full).flat_map(|p| p.request.blocks.iter().copied()).collect();
                assert!(
                    wanted.is_subset(&kept),
                    "{name}: the budget dropped blocks instead of deferring them"
                );
                assert_eq!(plan.metrics.deferred_ranges as usize, plan.deferred.len());
            }
        }
    }
}

#[test]
fn a_block_bigger_than_the_decoded_budget_goes_as_a_request_of_its_own() {
    let (r, dir, leaves) = open(&small(true));
    let mut q = view(0.0, 0.0, 8000.0, 8000.0);
    q.decoded_budget = Some(1);
    let plan = q.plan_tiered(&dir, &r, &leaves, &no_margin()).unwrap();
    assert_eq!(plan.requests.len(), 1, "the first request goes so a query makes progress");
    assert_eq!(plan.requests[0].request.blocks.len(), 1, "and it holds one block, not a coalesced run");
    assert_eq!(plan.requests[0].tier, Tier::Tier0);
    assert!(!plan.deferred.is_empty());
}

#[test]
fn the_decoded_budget_also_holds_back_prefetch() {
    let (r, dir, _) = open(million());
    let q = view(30_000.0, 30_000.0, 25_000.0, 25_000.0);
    let cfg = ViewportConfig { prefetch_margin_px: 1000.0, ..ViewportConfig::default() };
    let open_plan = q.plan(&dir, &r, &cfg).unwrap();
    let visible: u64 =
        open_plan.requests.iter().filter(|p| p.priority == Priority::Visible).map(|p| p.decoded_bytes).sum();
    assert!(open_plan.requests.iter().any(|p| p.priority == Priority::Prefetch), "the margin has requests");
    let mut capped = q;
    capped.decoded_budget = Some(visible);
    let plan = capped.plan(&dir, &r, &cfg).unwrap();
    assert!(plan.requests.iter().all(|p| p.priority == Priority::Visible), "no room is left for the margin");
    assert!(plan.deferred.iter().any(|p| p.priority == Priority::Prefetch));
}

// ------------------------------------------------------------ Tier 0 is local

#[test]
fn a_tiered_plan_asks_for_the_tier_0_blocks_of_leaves_that_touch_the_view_or_its_margin_and_no_others() {
    for (name, bytes) in corpus().into_iter().filter(|(n, _)| *n != "small-exact") {
        let (r, dir, leaves) = open(&bytes);
        let extent = extent_of(&r);
        let mut some_view_is_partial = false;
        for q in script(extent) {
            for cfg in margins() {
                let plan = q.plan_tiered(&dir, &r, &leaves, &cfg).unwrap();
                let margin = cfg.prefetch_margin_px / q.scale;
                let (lo, hi) = (q.bounds.min(), q.bounds.max());
                let outer = bx(lo[0] - margin, lo[1] - margin, hi[0] + margin, hi[1] + margin);
                let near: BTreeSet<BlockId> = (0..r.entries().len() as u32)
                    .map(BlockId)
                    .filter(|b| kind_of(&r, *b) == Some(BlockKind::Tier0))
                    .filter(|b| {
                        let e = r.entries()[b.0 as usize].bounds.unwrap();
                        Aabb::new(e.min, e.max).unwrap().intersects(&outer)
                    })
                    .collect();
                let planned: BTreeSet<BlockId> = all_requests(&plan)
                    .filter(|p| p.tier == Tier::Tier0)
                    .flat_map(|p| p.request.blocks.iter().copied())
                    .filter(|b| kind_of(&r, *b) == Some(BlockKind::Tier0))
                    .collect();
                assert_eq!(
                    planned, near,
                    "{name}: {:?} with a margin of {}px",
                    q.bounds, cfg.prefetch_margin_px
                );
                some_view_is_partial |= planned.len() < leaves.len();
            }
        }
        assert!(some_view_is_partial, "{name}: no view of the script is smaller than the drawing");
    }
}

// ------------------------------------------------------------ stale work

#[test]
fn after_an_advance_no_job_of_the_older_generation_commits_and_each_runs_at_most_one_more_unit() {
    for seed in 0..64u64 {
        let mut rng = Rng(seed);
        let clock = GenerationClock::new();
        let jobs = 1 + (rng.next() % 6) as usize;
        let tokens: Vec<_> = (0..jobs).map(|_| clock.token()).collect();
        let advance_at = (rng.next() % 5) as usize;
        let mut steps_after = 0usize;
        let mut advanced = false;
        for (j, token) in tokens.iter().enumerate() {
            let units = 3 + (rng.next() % 8) as usize;
            let out = run_job(token, 0..units, |u| -> Result<usize, ()> {
                if advanced {
                    steps_after += 1;
                }
                // the viewport changes while the job at `advance_at` is mid-unit
                if j == jobs / 2 && u == advance_at.min(units - 1) && !advanced {
                    clock.advance();
                    advanced = true;
                }
                Ok(u)
            })
            .unwrap();
            let stale = token.generation() != clock.current();
            match out {
                JobOutcome::Complete(_) => {
                    assert!(!stale, "seed {seed}: a job of an older generation committed")
                }
                JobOutcome::Cancelled { discarded, .. } => {
                    assert!(stale, "seed {seed}: a current job was cancelled");
                    assert!(discarded <= 1, "seed {seed}");
                }
            }
        }
        assert!(advanced, "seed {seed}");
        assert!(steps_after <= jobs, "seed {seed}: {steps_after} steps after the advance for {jobs} jobs");
    }
}

// ------------------------------------------------------------ the shape

#[test]
fn a_request_and_a_class_can_be_built_with_their_decoded_bytes() {
    let (r, dir, leaves) = open(&small(true));
    let plan = view(0.0, 0.0, 2000.0, 2000.0).plan_tiered(&dir, &r, &leaves, &no_margin()).unwrap();
    let p = &plan.requests[0];
    let rebuilt = pvec_stream::PlannedRequest {
        tier: p.tier,
        request: p.request.clone(),
        priority: p.priority,
        gain: p.gain,
        decoded_bytes: p.decoded_bytes,
    };
    assert_eq!(&rebuilt, p);
    let class = pvec_stream::ClassMetrics { decoded_bytes: 7, ..Default::default() };
    assert_eq!(class.decoded_bytes, 7);
}
