#![allow(missing_docs)]

use pvec::{
    Bounds2, Curve, EntityId, Manifest, PickIndex, PickTolerance, Point2, PvecReader, PvecWriter, RectMode,
    Transform2,
};
use pvec_geometry::Polyline;

const SIDE: u32 = 64;
const COUNT: u32 = SIDE * SIDE;

fn manifest() -> Manifest {
    Manifest {
        metres_per_unit: 1.0,
        bounds: Bounds2 { min: [-10.0, -10.0], max: [700.0, 700.0] },
        capabilities: Vec::new(),
        producer_id: "issue-417".into(),
        producer_version: "1".into(),
    }
}

fn eid(i: u32) -> EntityId {
    EntityId::new(i).unwrap()
}

fn pt(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

fn ends(i: u32) -> ([f64; 2], [f64; 2]) {
    let (x, y) = (f64::from(i % SIDE) * 10.0, f64::from(i / SIDE) * 10.0);
    ([x, y], [x + 4.0, y + 3.0])
}

fn push_all(w: &mut PvecWriter) {
    for i in 0..COUNT {
        let (a, b) = ends(i);
        let line = Polyline::new(vec![pt(a[0], a[1]), pt(b[0], b[1])]).unwrap();
        w.push(eid(i), &Curve::Polyline(line)).unwrap();
    }
}

fn plain() -> PvecReader {
    let mut w = PvecWriter::new(manifest()).unwrap();
    push_all(&mut w);
    PvecReader::open(w.finish().unwrap()).unwrap()
}

fn filled() -> (PvecReader, PickIndex) {
    let reader = plain();
    let mut index = PickIndex::new(&reader).unwrap();
    index.fill_from_reader(&reader).unwrap();
    (reader, index)
}

fn distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

fn scan_nearest(p: [f64; 2], max: f64) -> Option<(u32, f64)> {
    let mut best: Option<(u32, f64)> = None;
    for i in 0..COUNT {
        let (a, b) = ends(i);
        let d = distance_to_segment(p, a, b);
        if d <= max && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best
}

#[test]
fn issue_417_the_index_fills_from_the_reader_and_a_second_fill_adds_nothing() {
    let reader = plain();
    let mut index = PickIndex::new(&reader).unwrap();
    assert_eq!(index.held(), 0);
    assert_eq!(index.fill_from_reader(&reader).unwrap(), COUNT as usize);
    assert_eq!(index.held(), COUNT as usize);
    assert_eq!(index.fill_from_reader(&reader).unwrap(), 0);
}

#[test]
fn issue_417_a_point_query_examines_a_small_share_of_a_large_index() {
    let (_, index) = filled();
    let tol = PickTolerance::new(2.0, &Transform2::IDENTITY).unwrap();
    let hit = index.query_point(pt(332.0, 211.5), tol).expect("the segment of id 1377 is under the point");
    assert_eq!(hit.entity, eid(21 * SIDE + 33));
    assert!(index.last_query_examined() <= 64, "examined {} of {COUNT}", index.last_query_examined());
}

#[test]
fn issue_417_a_rectangle_examines_a_small_share_and_selects_what_a_scan_selects() {
    let (_, index) = filled();
    let r = Bounds2 { min: [100.0, 100.0], max: [130.0, 125.0] };
    let got = index.query_rect(r, RectMode::Intersects);
    let want: Vec<u32> = (0..COUNT)
        .filter(|i| {
            let (a, b) = ends(*i);
            a[0] <= r.max[0] && b[0] >= r.min[0] && a[1] <= r.max[1] && b[1] >= r.min[1]
        })
        .collect();
    assert_eq!(got.as_slice(), want.as_slice());
    assert!(index.last_query_examined() <= 64, "examined {} of {COUNT}", index.last_query_examined());
    let inside = index.query_rect(r, RectMode::Contains);
    let want_inside: Vec<u32> = want
        .iter()
        .copied()
        .filter(|i| {
            let (a, b) = ends(*i);
            a[0] >= r.min[0] && b[0] <= r.max[0] && a[1] >= r.min[1] && b[1] <= r.max[1]
        })
        .collect();
    assert_eq!(inside.as_slice(), want_inside.as_slice());
}

#[test]
fn issue_417_a_nearest_query_with_a_radius_answers_as_a_scan_does() {
    let (_, index) = filled();
    for k in 0..200u32 {
        let p = [f64::from(k * 37 % 640) + 0.3, f64::from(k * 91 % 640) + 0.7];
        let want = scan_nearest(p, 6.0);
        let got = index.query_nearest(pt(p[0], p[1]), 6.0);
        assert_eq!(got.map(|h| h.entity.index()), want.map(|(i, _)| i), "point {p:?}");
        if let (Some(g), Some((_, d))) = (got, want) {
            assert!((g.distance - d).abs() < 0.000001, "point {p:?}");
        }
        assert!(index.last_query_examined() <= 128, "examined {} at {p:?}", index.last_query_examined());
    }
}

#[test]
fn issue_417_an_unbounded_radius_finds_the_nearest_wherever_it_is() {
    let (_, index) = filled();
    let p = [-500.0, 2000.0];
    let want = scan_nearest(p, f64::INFINITY).unwrap();
    let got = index.query_nearest(pt(p[0], p[1]), f64::INFINITY).unwrap();
    assert_eq!(got.entity.index(), want.0);
    assert_eq!(index.last_query_examined(), COUNT as usize);
}

#[test]
fn issue_417_equal_distances_go_to_the_lowest_id() {
    let reader = plain();
    let mut index = PickIndex::new(&reader).unwrap();
    for i in [9u32, 2, 5] {
        let line = Polyline::new(vec![pt(50.0, 0.0), pt(54.0, 3.0)]).unwrap();
        index.insert_exact(eid(i), Curve::Polyline(line)).unwrap();
    }
    let hit = index.query_nearest(pt(52.0, 1.5), 100.0).unwrap();
    assert_eq!(hit.entity, eid(2));
}

#[test]
fn issue_417_an_id_outside_the_files_range_is_still_refused_after_a_fill() {
    let (_, mut index) = filled();
    let line = Polyline::new(vec![pt(0.0, 0.0), pt(1.0, 1.0)]).unwrap();
    assert!(index.insert_exact(eid(COUNT), Curve::Polyline(line)).is_err());
}

#[cfg(feature = "unstable-stream")]
#[test]
fn issue_417_a_region_fill_reads_only_the_cells_that_touch_it() {
    let mut w = PvecWriter::new_indexed(manifest(), 64, None).unwrap();
    push_all(&mut w);
    let reader = PvecReader::open(w.finish().unwrap()).unwrap();
    let mut index = PickIndex::new(&reader).unwrap();
    let region = Bounds2 { min: [100.0, 100.0], max: [130.0, 125.0] };
    let added = index.fill_region(&reader, region).unwrap();
    assert!(added > 0 && added < COUNT as usize / 4, "added {added} of {COUNT}");
    assert_eq!(index.held(), added);
    let want: Vec<u32> = (0..COUNT)
        .filter(|i| {
            let (a, b) = ends(*i);
            a[0] <= region.max[0] && b[0] >= region.min[0] && a[1] <= region.max[1] && b[1] >= region.min[1]
        })
        .collect();
    assert_eq!(index.query_rect(region, RectMode::Intersects).as_slice(), want.as_slice());
    let rest = index.fill_from_reader(&reader).unwrap();
    assert_eq!(added + rest, COUNT as usize);
}
