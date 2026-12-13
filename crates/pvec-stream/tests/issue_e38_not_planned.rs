#![allow(missing_docs)]

use pvec_container::directory::BlockKind;
use pvec_container::identity::{IDS_PER_PAGE, IdentityTable, Keyed, Previous, carry};
use pvec_container::source::{MemorySource, Recording};
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig};
use pvec_container::{BlockId, Bounds, ContainerReader, LengthUnit, Metadata, ReaderConfig};
use pvec_entity::EntityId;
use pvec_stream::{
    Aabb, EntityBox, Preview, PreviewForm, ReadPlan, SpatialDirectory, Tier0Builder, Tier0Leaves,
    Tier0Params, ViewportConfig, ViewportQuery, build_directory, tier0_blocks,
};

const LEAF: u32 = 64;
const IDENTITY_KINDS: [u16; 2] = [13, 14];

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
            producer_version: "t/e38".into(),
            corpus_revision: None,
        },
        bounds: None,
        capabilities: Vec::new(),
    }
}

fn to_bounds(b: Aabb) -> Bounds {
    Bounds { min: b.min(), max: b.max() }
}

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

fn second_revision(n: u32) -> IdentityTable {
    let keys: Vec<Vec<u8>> = (0..n).map(|i| format!("h{i}").into_bytes()).collect();
    let first_entities: Vec<Keyed<'_>> = keys.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
    let first = carry(5, b"plan", None, &first_entities).unwrap();
    let mut next: Vec<Vec<u8>> =
        keys.iter().enumerate().filter(|(i, _)| *i != 3).map(|(_, k)| k.clone()).collect();
    next.push(b"new-one".to_vec());
    let digests: Vec<u64> = next.iter().map(|k| if k == b"h9" { 2 } else { 1 }).collect();
    let entities: Vec<Keyed<'_>> =
        next.iter().zip(&digests).map(|(k, d)| Keyed { key: k, digest: *d }).collect();
    let previous = Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 };
    carry(5, b"", Some(previous), &entities).unwrap().0
}

fn artifact(entities: &[EntityBox], tier0: bool, identity: bool) -> Vec<u8> {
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
    if identity {
        w.identity(second_revision(entities.len() as u32)).unwrap();
    }
    w.finish().unwrap()
}

type Mem = Recording<MemorySource<Vec<u8>>>;

fn open(bytes: Vec<u8>) -> (ContainerReader<Mem>, SpatialDirectory, Tier0Leaves) {
    let cfg = {
        let mut built = ReaderConfig::default();
        built.cache_bytes = 1 << 30;
        built
    };
    let r = ContainerReader::open(Recording::new(MemorySource::new(bytes)), cfg).unwrap();
    let dir = SpatialDirectory::open(&r).unwrap().expect("a directory");
    let leaves = Tier0Leaves::new(r.entries(), &dir).unwrap();
    (r, dir, leaves)
}

fn view(x: f64, y: f64, w: f64, h: f64) -> ViewportQuery {
    ViewportQuery::new(bx(x, y, x + w, y + h), 1000.0 / w)
}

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
        ViewportConfig { prefetch_margin_px: 0.0, ..ViewportConfig::default() },
        ViewportConfig::default(),
        ViewportConfig { prefetch_margin_px: 400.0, ..ViewportConfig::default() },
    ]
}

fn extent_of(r: &ContainerReader<Mem>) -> f64 {
    r.entries().iter().filter_map(|e| e.bounds).map(|b| b.max[0].max(b.max[1])).fold(1.0, f64::max)
}

fn is_identity(kind: u16) -> bool {
    IDENTITY_KINDS.contains(&kind)
}

fn payload_shape(r: &ContainerReader<Mem>) -> Vec<[u64; 9]> {
    r.entries()
        .iter()
        .enumerate()
        .filter(|(_, e)| !is_identity(e.kind))
        .map(|(i, e)| {
            [
                u64::from(e.stored_length),
                u64::from(e.uncompressed_length),
                u64::from(e.count),
                u64::from(e.cell),
                u64::from(e.kind),
                u64::from(e.subtype),
                u64::from(e.flags),
                u64::from(e.codec),
                r.block_checksum(i as u32).unwrap_or(0),
            ]
        })
        .collect()
}

fn run(r: &ContainerReader<Mem>, plans: &[ReadPlan]) {
    for plan in plans {
        for p in plan.requests.iter().chain(&plan.deferred) {
            r.read_blocks(&p.request.blocks).unwrap();
        }
    }
}

fn plans(r: &ContainerReader<Mem>, dir: &SpatialDirectory, leaves: &Tier0Leaves) -> Vec<ReadPlan> {
    let mut out = Vec::new();
    for q in script(extent_of(r)) {
        for cfg in margins() {
            out.push(q.plan_tiered(dir, r, leaves, &cfg).unwrap());
            out.push(q.plan(dir, r, &cfg).unwrap());
        }
    }
    out
}

fn pins_zero(name: &str, entities: &[EntityBox], tier0: bool) {
    let n = entities.len() as u32;
    let (off, off_dir, off_leaves) = open(artifact(entities, tier0, false));
    let (on, on_dir, on_leaves) = open(artifact(entities, tier0, true));

    let id_entries: Vec<_> = on.entries().iter().filter(|e| is_identity(e.kind)).collect();
    let pages = n.div_ceil(IDS_PER_PAGE) as usize;
    assert_eq!(
        id_entries.len(),
        1 + pages,
        "{name}: the identity file carries a header and one page per 32768 ids"
    );
    assert!(
        off.entries().iter().all(|e| !is_identity(e.kind)),
        "{name}: the control file has no identity block"
    );
    assert!(on.identity().unwrap().is_some() && off.identity().unwrap().is_none(), "{name}");
    assert_eq!(on.entries().len(), off.entries().len() + id_entries.len(), "{name}");
    assert!(
        id_entries.iter().map(|e| u64::from(e.uncompressed_length)).sum::<u64>() >= 12 * u64::from(n),
        "{name}"
    );
    assert!(
        payload_shape(&on) == payload_shape(&off),
        "{name}: every payload block is the same, checksum included"
    );
    let shift = on.entries()[0].offset - off.entries()[0].offset;
    assert!(
        on.entries()
            .iter()
            .filter(|e| !is_identity(e.kind))
            .zip(off.entries())
            .all(|(a, b)| a.offset - b.offset == shift),
        "{name}: the payload blocks keep their order and move together"
    );
    assert!(
        id_entries.iter().all(|e| e.offset
            > on.entries().iter().filter(|x| !is_identity(x.kind)).map(|x| x.offset).max().unwrap()),
        "{name}: the identity blocks sit after every payload block"
    );

    let on_plans = plans(&on, &on_dir, &on_leaves);
    let off_plans = plans(&off, &off_dir, &off_leaves);
    assert!(on_plans.iter().map(|p| p.requests.len() + p.deferred.len()).sum::<usize>() > 50, "{name}");
    let mut on_plans = on_plans;
    for plan in &mut on_plans {
        for p in plan.requests.iter_mut().chain(plan.deferred.iter_mut()) {
            p.request.offset -= shift;
        }
    }
    assert!(
        on_plans == off_plans,
        "{name}: the plans are equal request for request, offsets moved by the directory growth"
    );
    for plan in &on_plans {
        for p in plan.requests.iter().chain(&plan.deferred) {
            for BlockId(b) in &p.request.blocks {
                assert!(
                    !is_identity(on.entries()[*b as usize].kind),
                    "{name}: a plan names an identity block"
                );
            }
        }
    }

    let (on_open, off_open) = (on.source().requests().len(), off.source().requests().len());
    run(&on, &on_plans);
    run(&off, &off_plans);
    let on_reads = on.source().requests()[on_open..].to_vec();
    let off_reads = off.source().requests()[off_open..].to_vec();
    assert!(!off_reads.is_empty(), "{name}: the script reads something");
    assert_eq!(on_reads.len(), off_reads.len(), "{name}: +0 ranges");
    assert_eq!(
        on_reads.iter().map(|r| u64::from(r.len)).sum::<u64>(),
        off_reads.iter().map(|r| u64::from(r.len)).sum::<u64>(),
        "{name}: +0 bytes"
    );
    assert!(
        on_reads.iter().zip(&off_reads).all(|(a, b)| a.len == b.len && a.offset - b.offset == shift),
        "{name}: the same ranges at the same offsets, moved by the directory growth"
    );
    for e in &id_entries {
        assert!(
            !on_reads.iter().any(|r| r.offset < e.offset + u64::from(e.stored_length)
                && e.offset < r.offset + u64::from(r.len)),
            "{name}: a viewport read touched an identity block at {}",
            e.offset
        );
    }
}

#[test]
fn a_viewport_script_over_a_small_drawing_with_tier_0_pays_nothing_for_identity() {
    pins_zero("small-tier0", &rooms(5, 8, 100, 1000.0), true);
}

#[test]
fn a_viewport_script_over_a_small_drawing_without_tier_0_pays_nothing_for_identity() {
    pins_zero("small-exact", &rooms(5, 8, 100, 1000.0), false);
}

#[test]
fn a_viewport_script_over_a_million_entities_pays_nothing_for_identity() {
    pins_zero("rooms-1m", &rooms(1, 50, 400, 2000.0), true);
}

#[test]
fn the_instrument_sees_identity_bytes_when_the_table_is_read() {
    let entities = rooms(5, 8, 100, 1000.0);
    let (on, _, _) = open(artifact(&entities, false, true));
    let ids: Vec<_> =
        on.entries().iter().filter(|e| e.kind == 14).map(|e| (e.offset, e.stored_length)).collect();
    assert!(!ids.is_empty());
    assert!(ids.iter().all(|(o, l)| !on.source().touched(*o, u64::from(*l))));
    on.identity_table().unwrap().expect("a table");
    assert!(
        ids.iter().all(|(o, l)| on.source().touched(*o, u64::from(*l))),
        "reading the identity table fetches every id page, so a touch would show"
    );
    assert!(on.entries().iter().any(|e| e.block_kind() == Some(BlockKind::Hot)));
}
