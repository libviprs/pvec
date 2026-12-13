#![allow(missing_docs)]

use pvec::unstable::{ByteClass, HostBudget};
use pvec::{
    Bounds2, Curve, EntityId, Manifest, PickIndex, PickTolerance, Point2, PvecReader, PvecWriter, Tessellate,
    TessellationContext, Transform2,
};
use pvec_container::limits::{Accountant, Limits};
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::{MemorySource, Recording};
use pvec_geometry::Polyline;
use pvec_stream::{Aabb, GenerationClock, SpatialDirectory, Tier0Leaves, ViewportConfig, ViewportQuery};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const LINES: u32 = 400;
const CAP: u64 = 8 << 20;

fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h = (*h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
}

#[derive(Debug, Default)]
struct Host {
    held: Mutex<HashMap<ByteClass, u64>>,
    peak: Mutex<u64>,
}

impl Host {
    fn total(&self) -> u64 {
        self.held.lock().unwrap().values().sum()
    }
}

impl HostBudget for Host {
    fn try_reserve(&self, class: ByteClass, bytes: u64) -> bool {
        let mut held = self.held.lock().unwrap();
        let total: u64 = held.values().sum();
        if total + bytes > CAP {
            return false;
        }
        *held.entry(class).or_default() += bytes;
        let mut peak = self.peak.lock().unwrap();
        *peak = (*peak).max(total + bytes);
        true
    }
    fn release(&self, class: ByteClass, bytes: u64) {
        let mut held = self.held.lock().unwrap();
        let slot = held.entry(class).or_default();
        *slot = slot.checked_sub(bytes).expect("a release the host never gave");
    }
}

fn manifest() -> Manifest {
    Manifest {
        metres_per_unit: 0.001,
        bounds: Bounds2 { min: [0.0, 0.0], max: [1000.0, 1000.0] },
        capabilities: Vec::new(),
        producer_id: "issue-e41".into(),
        producer_version: "1".into(),
    }
}

fn line(i: u32, shift: f64) -> Curve {
    let (x, y) = (f64::from(i % 20) * 50.0, f64::from(i / 20) * 50.0);
    Curve::Polyline(
        Polyline::new(vec![Point2 { x, y }, Point2 { x: x + 30.0 + shift, y: y + 10.0 }]).unwrap(),
    )
}

fn drawing() -> Vec<u8> {
    let mut w = PvecWriter::new_indexed(manifest(), 32, Some(0.5)).unwrap();
    for n in 0..LINES {
        w.push(EntityId::new(n).unwrap(), &line(n, 0.0)).unwrap();
    }
    w.finish().unwrap()
}

fn ctx() -> TessellationContext {
    TessellationContext {
        source_to_map: Transform2::IDENTITY,
        map_to_screen: Transform2::IDENTITY,
        pixel_ratio: 1.0,
        max_screen_error_px: 0.25,
        max_world_error: f64::INFINITY,
        max_segments: 1024,
    }
}

#[test]
fn issue_348_a_viewer_written_against_the_contract_plans_reads_draws_and_picks() {
    let rev0 = drawing();
    let mut obs: Vec<(&str, u64)> = Vec::new();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    fnv(&mut h, &rev0);
    obs.push(("artifact", h));

    let host = Arc::new(Host::default());
    let config = ReaderConfig::default();
    let acct = Accountant::with_host(&Limits::DEFAULT, host.clone());
    let source = Recording::new(MemorySource::new(rev0.clone()));
    let container = ContainerReader::open_with(source, config, acct).unwrap();
    let dir: SpatialDirectory = SpatialDirectory::open(&container).unwrap().expect("an indexed artifact");
    let tier0 = Tier0Leaves::new(container.entries(), &dir).unwrap();
    let at_open = host.total();

    let view = Aabb::new([0.0, 0.0], [400.0, 400.0]).unwrap();
    let mut query = ViewportQuery::new(view, 1.0);
    query.decoded_budget = Some(CAP / 2);
    let plan = query.plan_tiered(&dir, &container, &tier0, &ViewportConfig::default()).unwrap();
    assert!(!plan.requests.is_empty());
    let want: u64 = plan.requests.iter().map(|r| r.decoded_bytes).sum();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for r in &plan.requests {
        fnv(&mut h, &r.decoded_bytes.to_le_bytes());
        fnv(&mut h, format!("{:?}", r.request.blocks).as_bytes());
    }
    obs.push(("plan", h));
    assert!(want <= CAP / 2, "the planner holds itself to the ceiling it was given: {want}");

    assert!(host.try_reserve(ByteClass::Output, want.min(1 << 20)), "the host has room for the plan");
    host.release(ByteClass::Output, want.min(1 << 20));
    let clock = GenerationClock::new();
    let token = clock.token();
    let mut held = Vec::new();
    for request in &plan.requests {
        held.extend(container.read_blocks(&request.request.blocks).unwrap());
    }
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for block in &held {
        fnv(&mut h, block.as_bytes());
    }
    obs.push(("decoded", h));
    assert!(host.total() > at_open, "decoded blocks are on the host's books while the viewer holds them");

    let facade = PvecReader::open(rev0.clone()).unwrap();
    let cells: Vec<u32> = dir.query(&view).map(|c| c.id.get()).collect();
    let entities = facade.entities_in(Some(&cells), false).unwrap();
    assert!(!entities.is_empty());
    let (mut out, mut scratch) = (Vec::new(), pvec::TessScratch::default());
    let mut committed = Vec::new();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for (i, (_, id, curve, _)) in entities.iter().enumerate() {
        if i == entities.len() / 2 {
            clock.advance();
        }
        out.clear();
        let report = curve.tessellate_into(&ctx(), &mut scratch, &mut out).unwrap();
        assert_eq!(report.vertices, out.len());
        for v in &out {
            fnv(&mut h, &v[0].to_bits().to_le_bytes());
            fnv(&mut h, &v[1].to_bits().to_le_bytes());
        }
        assert!(scratch.is_empty(), "the scratch is empty between calls");
        if !token.is_cancelled() {
            committed.push(*id);
        }
    }
    assert!(!committed.is_empty() && committed.len() < entities.len(), "the generation moved mid-read");
    assert!(committed.iter().all(|id| entities.iter().take(entities.len() / 2 + 1).any(|e| e.1 == *id)));

    obs.push(("tessellated", h));
    let mut index = PickIndex::new(&facade).unwrap();
    for (_, id, curve, _) in &entities {
        index.insert_exact(*id, curve.clone()).unwrap();
    }
    let tol = PickTolerance::new(3.0, &Transform2::IDENTITY).unwrap();
    let hit = index.query_point(Point2 { x: 15.0, y: 5.0 }, tol).expect("the first line is under the point");
    assert_eq!(hit.entity, EntityId::new(0).unwrap());
    obs.push(("pick", u64::from(hit.entity.index())));
    if std::env::var_os("PVEC_PRINT_CONSUMER").is_some() {
        for (name, value) in &obs {
            println!("PVEC_OBS {name} {value:#018x}");
        }
    }

    drop(held);
    container.set_cache_bytes(0);
    assert!(
        host.total() <= at_open,
        "a finished read leaves nothing on the host's books beyond what the open file held"
    );
    drop(tier0);
    drop(dir);
    drop(container);
    assert_eq!(host.total(), 0, "nothing the reader reserved is still on the host's books");
}

#[cfg(any())]
mod identity_half {
    use super::*;
    use pvec::unstable::IdMapReader;
    use pvec::{Resolution, StableId};

    fn revision(previous: Option<(&[u8], &[u8])>) -> (Vec<u8>, Vec<u8>) {
        let second = previous.is_some();
        let mut w = PvecWriter::new_indexed(manifest(), 32, Some(0.5)).unwrap();
        let mut map = Vec::new();
        w.identity(1, b"issue-e41", previous.map(|(m, _)| IdMapReader::new(m).unwrap()), &mut map).unwrap();
        let mut next = 0;
        for n in (0..LINES).filter(|n| !(second && *n == 5)) {
            let shift = if second && n == 7 { 4.0 } else { 0.0 };
            w.push_keyed(EntityId::new(next).unwrap(), &line(n, shift), format!("k{n}").as_bytes(), false)
                .unwrap();
            next += 1;
        }
        (w.finish().unwrap(), map)
    }

    #[test]
    fn issue_348_three_stable_ids_resolve_across_two_revisions() {
        let (rev0, map0) = revision(None);
        let (rev1, _) = revision(Some((&map0, &rev0)));
        let facade = PvecReader::open(rev0).unwrap();
        let second = PvecReader::open(rev1).unwrap();
        let lineage = facade.identity().unwrap().expect("identity is on").lineage;
        let mut ids: Vec<StableId> = Vec::new();
        let (e7, e5, e9) = (EntityId::new(7).unwrap(), EntityId::new(5).unwrap(), EntityId::new(9).unwrap());
        facade.stable_ids(&[e7, e5, e9], &mut ids).unwrap();
        assert_eq!(
            second.resolve(&lineage, 0, ids[2]).unwrap(),
            Resolution::Exact(EntityId::new(8).unwrap())
        );
        assert_eq!(
            second.resolve(&lineage, 0, ids[0]).unwrap(),
            Resolution::Changed(EntityId::new(6).unwrap())
        );
        assert_eq!(
            second.resolve(&lineage, 1, ids[0]).unwrap(),
            Resolution::Exact(EntityId::new(6).unwrap())
        );
        assert_eq!(second.resolve(&lineage, 0, ids[1]).unwrap(), Resolution::Gone);
    }
}
