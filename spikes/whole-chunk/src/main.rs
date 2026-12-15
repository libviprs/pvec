#![allow(missing_docs)]

use pvec_fixtures::{Geom, dump::load};
use spatial_index_spike::curve::hilbert;
use spatial_index_spike::{Items, items_of, merge, overlaps};
use std::collections::BTreeMap;

const GAPS_KIB: [u64; 3] = [64, 128, 256];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Order {
    Hilbert,
    Str,
    Whole,
}

impl Order {
    fn name(self) -> &'static str {
        match self {
            Order::Hilbert => "hilbert",
            Order::Str => "str",
            Order::Whole => "whole",
        }
    }
}

struct World {
    items: Items,
    geoms: Vec<Geom>,
    rank: Vec<u32>,
    hot_leaf_of: Vec<u32>,
}

fn union(a: &[f64; 4], b: &[f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn hot_size(g: &Geom) -> Option<u64> {
    match g {
        Geom::Line { .. } => Some(12 + 8 * 4),
        Geom::Polyline { pts } => Some(16 + 16 * pts.len() as u64),
        Geom::Circle { .. } | Geom::Arc { .. } => Some(12 + 8 * 5),
        Geom::Ellipse { .. } => Some(12 + 8 * 7),
        Geom::Spline { .. } | Geom::Composite { .. } => None,
    }
}

fn world_of(entry: &str, dump: &str) -> World {
    const LEAF: usize = 32768;
    let d = load(entry, &std::fs::read(dump).expect("the dump")).unwrap_or_else(|e| panic!("{entry}: {e}"));
    let items = items_of(&d);
    let n = items.len();
    let mut keyed: Vec<(u64, u32)> = (0..n as u32)
        .map(|i| {
            let (ix, iy) = items.cell_of(items.center(i as usize), 16);
            (hilbert(16, ix, iy), i)
        })
        .collect();
    keyed.sort_unstable();
    let geoms: Vec<Geom> = d.entities.into_iter().map(|e| e.geom).collect();
    let mut rank = vec![0u32; n];
    let mut hot_leaf_of = vec![u32::MAX; n];
    let mut hot_seen = 0usize;
    for (pos, k) in keyed.iter().enumerate() {
        rank[k.1 as usize] = pos as u32;
        if hot_size(&geoms[k.1 as usize]).is_some() {
            hot_leaf_of[k.1 as usize] = (hot_seen / LEAF) as u32;
            hot_seen += 1;
        }
    }
    World { items, geoms, rank, hot_leaf_of }
}

struct Run {
    bounds: [f64; 4],
    offset: u64,
    len: u64,
}

struct Leaf {
    bounds: [f64; 4],
    base: u64,
    table_len: u64,
    total_len: u64,
    runs: Vec<Run>,
}

fn cut(sizes: &[u64], target: u64) -> Vec<(usize, usize, u64)> {
    let mut cuts = Vec::new();
    let (mut start, mut bytes) = (0usize, 0u64);
    for (i, &s) in sizes.iter().enumerate() {
        if bytes > 0 && bytes + s > target {
            cuts.push((start, i, bytes));
            start = i;
            bytes = 0;
        }
        bytes += s;
    }
    cuts.push((start, sizes.len(), bytes));
    cuts
}

fn layout_of(w: &World, target: u64, order: Order, region_start: u64) -> Vec<Leaf> {
    const HEADER: u64 = 8;
    const ENTRY: u64 = 56;
    let mut buckets: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for e in 0..w.items.len() {
        if hot_size(&w.geoms[e]).is_some() {
            buckets.entry(w.hot_leaf_of[e]).or_default().push(e as u32);
        }
    }
    let size_of = |e: u32| hot_size(&w.geoms[e as usize]).unwrap_or(0);
    let center = |e: u32, axis: usize| w.items.center(e as usize)[axis];
    let stored_len =
        |run: &[u32]| -> u64 { 32 + 8 * run.len() as u64 + run.iter().map(|&e| size_of(e)).sum::<u64>() };
    let mut leaves = Vec::new();
    let mut cursor = region_start;
    for (_, mut members) in buckets {
        match order {
            Order::Hilbert | Order::Whole => members.sort_unstable_by_key(|&e| w.rank[e as usize]),
            Order::Str => {
                let total: u64 = members.iter().map(|&e| size_of(e)).sum();
                let slabs = (total.div_ceil(target).max(1) as f64).sqrt().ceil() as usize;
                members.sort_unstable_by(|&a, &b| center(a, 0).total_cmp(&center(b, 0)));
                let per = members.len().div_ceil(slabs).max(1);
                for slab in members.chunks_mut(per) {
                    slab.sort_unstable_by(|&a, &b| center(a, 1).total_cmp(&center(b, 1)));
                }
            }
        }
        let cuts = if order == Order::Whole {
            vec![(0, members.len(), 0)]
        } else {
            cut(&members.iter().map(|&e| size_of(e)).collect::<Vec<_>>(), target)
        };
        let table_len = if order == Order::Whole { 0 } else { HEADER + ENTRY * cuts.len() as u64 };
        let mut at = cursor + table_len;
        let mut runs = Vec::with_capacity(cuts.len());
        for (a, b, _) in cuts {
            let len = stored_len(&members[a..b]);
            let bounds = members[a..b]
                .iter()
                .map(|&e| w.items.bbox[e as usize])
                .reduce(|x, y| union(&x, &y))
                .expect("a run has entities");
            runs.push(Run { bounds, offset: at, len });
            at += len;
        }
        let bounds = runs.iter().map(|r| r.bounds).reduce(|x, y| union(&x, &y)).expect("a leaf has runs");
        leaves.push(Leaf { bounds, base: cursor, table_len, total_len: at - cursor, runs });
        cursor = at;
    }
    leaves
}

fn reads_of(leaves: &[Leaf], order: Order, rect: &[f64; 4]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    for l in leaves.iter().filter(|l| overlaps(&l.bounds, rect)) {
        if order == Order::Whole {
            out.push((l.base, l.total_len));
            continue;
        }
        out.push((l.base, l.table_len));
        for r in l.runs.iter().filter(|r| overlaps(&r.bounds, rect)) {
            out.push((r.offset, r.len));
        }
    }
    out
}

struct Block {
    offset: u64,
    len: u64,
    bounds: [f64; 4],
}

fn blocks_of(path: &str) -> Vec<Block> {
    std::fs::read_to_string(path)
        .expect("the blocks file")
        .lines()
        .skip(1)
        .map(|l| {
            let c: Vec<&str> = l.split(',').collect();
            Block {
                len: c[4].parse().expect("len"),
                offset: c[5].parse().expect("offset"),
                bounds: [c[6], c[7], c[8], c[9]].map(|x| x.parse().expect("bound")),
            }
        })
        .collect()
}

struct Other {
    region_start: u64,
    reads: Vec<Vec<(u64, u64)>>,
}

fn other_of(path: &str) -> Other {
    let text = std::fs::read_to_string(path).unwrap_or_else(|_| panic!("{path}"));
    let mut o = Other { region_start: 0, reads: vec![Vec::new(); 200] };
    for l in text.lines().skip(1) {
        let c: Vec<&str> = l.split(',').collect();
        if c[0] == "region" {
            o.region_start = c[1].parse().expect("start");
        } else {
            o.reads[c[0].parse::<usize>().expect("vp")]
                .push((c[1].parse().expect("offset"), c[2].parse().expect("len")));
        }
    }
    o
}

#[derive(Clone, Copy, Default)]
struct Stats {
    mid_ranges: f64,
    mid_bytes: f64,
}

fn stats(gap_kib: u64, other: Option<&Other>, reads: &dyn Fn(usize) -> Vec<(u64, u64)>) -> Stats {
    let mut s = Stats::default();
    let mut mid_n = 0.0;
    for i in (0..200).filter(|i| i % 4 == 2) {
        let mut all = reads(i);
        if let Some(o) = other {
            all.extend(&o.reads[i]);
        }
        let (n, b) = merge(&all, gap_kib * 1024);
        s.mid_ranges += n as f64;
        s.mid_bytes += b as f64;
        mid_n += 1.0;
    }
    s.mid_ranges /= mid_n;
    s.mid_bytes /= mid_n;
    s
}

fn rects_of(path: &str) -> Vec<[f64; 4]> {
    let v: Vec<[f64; 4]> = std::fs::read_to_string(path)
        .expect("viewports")
        .lines()
        .map(|l| {
            let v: Vec<f64> = l.split(',').map(|x| x.parse().expect("a number")).collect();
            [v[0], v[1], v[2], v[3]]
        })
        .collect();
    assert_eq!(v.len(), 200, "200 recorded viewports");
    v
}

fn table(path: &str) -> Vec<BTreeMap<String, String>> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|_| panic!("{path}"));
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
    lines
        .map(|l| header.iter().zip(l.split(',')).map(|(h, c)| (h.to_string(), c.to_string())).collect())
        .collect()
}

fn number(row: &BTreeMap<String, String>, key: &str) -> f64 {
    row[key].parse().unwrap_or_else(|_| panic!("{key} of {row:?}"))
}

struct Reference {
    gate_ranges: f64,
    gate_bytes: f64,
    same_gap_ranges: [f64; 3],
    same_gap_bytes: [f64; 3],
}

fn reference_of(entry: &str, docs: &str) -> Reference {
    let accounting = table(&format!("{docs}/index-accounting.csv"));
    let row = accounting.iter().find(|r| r["entry"] == entry).expect("the accounting row");
    let (fixed_ranges, fixed_bytes) = (number(row, "fixed_ranges"), number(row, "fixed_bytes"));
    let alts = table(&format!("{docs}/leaf-gate-alts.csv"));
    let least = |gap: &str, key: &str, add: f64| {
        alts.iter()
            .filter(|a| a["entry"] == entry && a["kind"] == "index" && a["gap_kib"] == gap)
            .map(|a| number(a, key) + add)
            .fold(f64::INFINITY, f64::min)
    };
    let per_gap = |key: &str, add: f64| GAPS_KIB.map(|g| least(&g.to_string(), key, add));
    Reference {
        gate_ranges: number(row, "new_best_alt_ranges"),
        gate_bytes: number(row, "new_best_alt_bytes"),
        same_gap_ranges: per_gap("mid_ranges", fixed_ranges),
        same_gap_bytes: per_gap("mid_bytes", fixed_bytes),
    }
}

fn judge(ranges: f64, bytes: f64, alt_ranges: f64, alt_bytes: f64) -> [u8; 4] {
    const BYTES_FACTOR: f64 = 1.25;
    const RANGES_MODEL_ERROR: f64 = 0.039;
    const BYTES_MODEL_ERROR: f64 = 0.023;
    let ranges_ok = ranges <= alt_ranges;
    let bytes_ok = bytes <= BYTES_FACTOR * alt_bytes;
    let ranges_margin = ranges * (1.0 + RANGES_MODEL_ERROR) <= alt_ranges;
    let bytes_margin = bytes * (1.0 + BYTES_MODEL_ERROR) <= BYTES_FACTOR * alt_bytes;
    [u8::from(ranges_ok), u8::from(bytes_ok), u8::from(ranges_margin), u8::from(bytes_margin)]
}

fn emit_row(
    entry: &str,
    reference: &Reference,
    candidate: &str,
    sub: u64,
    gap_index: usize,
    hot: Stats,
    s: Stats,
) {
    let gap = GAPS_KIB[gap_index];
    let at_gate = judge(s.mid_ranges, s.mid_bytes, reference.gate_ranges, reference.gate_bytes);
    let same = judge(
        s.mid_ranges,
        s.mid_bytes,
        reference.same_gap_ranges[gap_index],
        reference.same_gap_bytes[gap_index],
    );
    println!(
        "{entry},{candidate},{sub},{gap},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        s.mid_ranges,
        s.mid_bytes,
        hot.mid_bytes,
        reference.gate_ranges,
        reference.gate_bytes,
        at_gate[0],
        at_gate[1],
        at_gate[2],
        at_gate[3],
        reference.same_gap_ranges[gap_index],
        reference.same_gap_bytes[gap_index],
        same[0],
        same[1],
        same[2],
        same[3],
    );
}

fn sweep(entry: &str, dump: &str, vp: &str, dir: &str, docs: &str) {
    const SUB_KIB: [u64; 6] = [4, 8, 16, 32, 64, 128];
    let w = world_of(entry, dump);
    let rects = rects_of(vp);
    let other = other_of(&format!("{dir}/{entry}.plain.other.csv"));
    let reference = reference_of(entry, docs);
    let blocks = blocks_of(&format!("{dir}/{entry}.blocks.csv"));
    let shipped = |i: usize| -> Vec<(u64, u64)> {
        blocks.iter().filter(|b| overlaps(&b.bounds, &rects[i])).map(|b| (b.offset, b.len)).collect()
    };
    for (gi, gap) in GAPS_KIB.into_iter().enumerate() {
        emit_row(
            entry,
            &reference,
            "shipped-model",
            0,
            gi,
            stats(gap, None, &shipped),
            stats(gap, Some(&other), &shipped),
        );
    }
    for order in [Order::Hilbert, Order::Str, Order::Whole] {
        let sizes: &[u64] = if order == Order::Whole { &[0] } else { &SUB_KIB };
        for &kib in sizes {
            let leaves = layout_of(&w, kib * 1024, order, other.region_start);
            let reads = |i: usize| reads_of(&leaves, order, &rects[i]);
            for (gi, gap) in GAPS_KIB.into_iter().enumerate() {
                emit_row(
                    entry,
                    &reference,
                    order.name(),
                    kib,
                    gi,
                    stats(gap, None, &reads),
                    stats(gap, Some(&other), &reads),
                );
            }
        }
    }
}

struct Placed {
    bounds: [f64; 4],
    table_offset: u64,
    table_len: u64,
    runs: Vec<Run>,
}

fn hot_buckets(w: &World) -> Vec<Vec<u32>> {
    let mut buckets: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for e in 0..w.items.len() {
        if hot_size(&w.geoms[e]).is_some() {
            buckets.entry(w.hot_leaf_of[e]).or_default().push(e as u32);
        }
    }
    buckets
        .into_values()
        .map(|mut members| {
            members.sort_unstable_by_key(|&e| w.rank[e as usize]);
            members
        })
        .collect()
}

fn density_target(density: f64, median: f64) -> u64 {
    (8192.0 * median / density).clamp(4096.0, 16384.0) as u64
}

fn placed_of(
    w: &World,
    sub_kib: u64,
    tables_together: bool,
    across_leaves: bool,
    by_density: bool,
    region_start: u64,
) -> Vec<Placed> {
    const HEADER: u64 = 8;
    const ENTRY: u64 = 56;
    let size_of = |e: u32| hot_size(&w.geoms[e as usize]).unwrap_or(0);
    let stored_len =
        |run: &[u32]| -> u64 { 32 + 8 * run.len() as u64 + run.iter().map(|&e| size_of(e)).sum::<u64>() };
    let buckets = hot_buckets(w);
    let bounds_of = |members: &[u32]| {
        members
            .iter()
            .map(|&e| w.items.bbox[e as usize])
            .reduce(|x, y| union(&x, &y))
            .expect("a run has entities")
    };
    let densities: Vec<f64> = buckets
        .iter()
        .map(|m| {
            let b = bounds_of(m);
            let area = ((b[2] - b[0]) * (b[3] - b[1])).max(f64::MIN_POSITIVE);
            m.iter().map(|&e| size_of(e)).sum::<u64>() as f64 / area
        })
        .collect();
    let median = {
        let mut sorted = densities.clone();
        sorted.sort_unstable_by(f64::total_cmp);
        sorted[sorted.len() / 2]
    };
    let mut leaves: Vec<Placed> = buckets
        .iter()
        .zip(&densities)
        .map(|(members, &density)| {
            let target = if by_density { density_target(density, median) } else { sub_kib * 1024 };
            let cuts = cut(&members.iter().map(|&e| size_of(e)).collect::<Vec<_>>(), target);
            let runs: Vec<Run> = cuts
                .iter()
                .map(|&(a, b, _)| Run {
                    bounds: bounds_of(&members[a..b]),
                    offset: 0,
                    len: stored_len(&members[a..b]),
                })
                .collect();
            let bounds = runs.iter().map(|r| r.bounds).reduce(|x, y| union(&x, &y)).expect("a leaf has runs");
            let table_len = HEADER + ENTRY * runs.len() as u64;
            Placed { bounds, table_offset: 0, table_len, runs }
        })
        .collect();
    let per_leaf_end = |leaves: &[Placed]| -> Vec<u64> {
        let mut at = region_start;
        leaves
            .iter()
            .map(|l| {
                let start = at;
                at += l.table_len + l.runs.iter().map(|r| r.len).sum::<u64>();
                start
            })
            .collect()
    };
    let leaf_starts = per_leaf_end(&leaves);
    let all_end = leaf_starts.last().map_or(region_start, |&s| {
        let l = &leaves[leaves.len() - 1];
        s + l.table_len + l.runs.iter().map(|r| r.len).sum::<u64>()
    });
    let mut order: Vec<(usize, usize)> =
        leaves.iter().enumerate().flat_map(|(i, l)| (0..l.runs.len()).map(move |j| (i, j))).collect();
    if across_leaves {
        let key = |&(i, j): &(usize, usize)| {
            let b = leaves[i].runs[j].bounds;
            let (ix, iy) = w.items.cell_of([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], 16);
            hilbert(16, ix, iy)
        };
        order.sort_by_cached_key(key);
    }
    if tables_together {
        let mut at = region_start;
        for l in leaves.iter_mut() {
            l.table_offset = at;
            at += l.table_len;
        }
        for (i, j) in order {
            leaves[i].runs[j].offset = at;
            at += leaves[i].runs[j].len;
        }
    } else if across_leaves {
        for (l, &start) in leaves.iter_mut().zip(&leaf_starts) {
            l.table_offset = start;
        }
        let mut at = all_end;
        for (i, j) in order {
            leaves[i].runs[j].offset = at;
            at += leaves[i].runs[j].len;
        }
    } else {
        for (l, &start) in leaves.iter_mut().zip(&leaf_starts) {
            l.table_offset = start;
            let mut at = start + l.table_len;
            for r in l.runs.iter_mut() {
                r.offset = at;
                at += r.len;
            }
        }
    }
    leaves
}

fn placed_reads(leaves: &[Placed], rect: &[f64; 4]) -> [Vec<(u64, u64)>; 2] {
    let mut tables = Vec::new();
    let mut runs = Vec::new();
    for l in leaves.iter().filter(|l| overlaps(&l.bounds, rect)) {
        tables.push((l.table_offset, l.table_len));
        runs.extend(l.runs.iter().filter(|r| overlaps(&r.bounds, rect)).map(|r| (r.offset, r.len)));
    }
    [tables, runs]
}

fn candidates() -> Vec<(String, u64, [bool; 3])> {
    let mut v = Vec::new();
    for sub in [4u64, 8, 16] {
        for flags in [[true, false, false], [false, true, false], [true, true, false]] {
            v.push((candidate_name(flags), sub, flags));
        }
    }
    for flags in [[false, false, true], [true, false, true], [false, true, true], [true, true, true]] {
        v.push((candidate_name(flags), 0, flags));
    }
    v
}

fn candidate_name(flags: [bool; 3]) -> String {
    ["tables-one-read", "runs-across-leaves", "density-run-size"]
        .iter()
        .zip(flags)
        .filter(|(_, on)| *on)
        .map(|(n, _)| *n)
        .collect::<Vec<_>>()
        .join("+")
}

fn last_sweep(entry: &str, dump: &str, vp: &str, dir: &str, docs: &str) {
    let w = world_of(entry, dump);
    let rects = rects_of(vp);
    let other = other_of(&format!("{dir}/{entry}.plain.other.csv"));
    let reference = reference_of(entry, docs);
    let blocks = blocks_of(&format!("{dir}/{entry}.blocks.csv"));
    let shipped = |i: usize| -> Vec<(u64, u64)> {
        blocks.iter().filter(|b| overlaps(&b.bounds, &rects[i])).map(|b| (b.offset, b.len)).collect()
    };
    for (gi, gap) in GAPS_KIB.into_iter().enumerate() {
        emit_row(
            entry,
            &reference,
            "shipped-model",
            0,
            gi,
            stats(gap, None, &shipped),
            stats(gap, Some(&other), &shipped),
        );
    }
    for kib in [4u64, 8] {
        let leaves = layout_of(&w, kib * 1024, Order::Hilbert, other.region_start);
        let reads = |i: usize| reads_of(&leaves, Order::Hilbert, &rects[i]);
        let replay = placed_of(&w, kib, false, false, false, other.region_start);
        let replayed = |i: usize| {
            let [mut t, r] = placed_reads(&replay, &rects[i]);
            t.extend(r);
            t
        };
        for i in 0..200 {
            let mut a = reads(i);
            let mut b = replayed(i);
            a.sort_unstable();
            b.sort_unstable();
            assert_eq!(
                a, b,
                "{entry}: the new placement with every idea off is the 518 layout, viewport {i}"
            );
        }
        for (gi, gap) in GAPS_KIB.into_iter().enumerate() {
            emit_row(
                entry,
                &reference,
                "hilbert",
                kib,
                gi,
                stats(gap, None, &reads),
                stats(gap, Some(&other), &reads),
            );
        }
    }
    for (name, sub, flags) in candidates() {
        let leaves = placed_of(&w, sub, flags[0], flags[1], flags[2], other.region_start);
        let reads = |i: usize| {
            let [mut t, r] = placed_reads(&leaves, &rects[i]);
            t.extend(r);
            t
        };
        for (gi, gap) in GAPS_KIB.into_iter().enumerate() {
            emit_row(
                entry,
                &reference,
                &name,
                sub,
                gi,
                stats(gap, None, &reads),
                stats(gap, Some(&other), &reads),
            );
        }
    }
}

fn classes(entry: &str, dump: &str, vp: &str, dir: &str) {
    const SUB_KIB: u64 = 8;
    let w = world_of(entry, dump);
    let rects = rects_of(vp);
    let other = other_of(&format!("{dir}/{entry}.plain.other.csv"));
    let leaves = placed_of(&w, SUB_KIB, false, false, false, other.region_start);
    for gap in GAPS_KIB {
        let g = gap * 1024;
        let mut sums = [0.0f64; 11];
        let mut n = 0.0;
        for i in (0..200).filter(|i| i % 4 == 2) {
            let [t, r] = placed_reads(&leaves, &rects[i]);
            let o = &other.reads[i];
            let join = |parts: &[&[(u64, u64)]]| -> Vec<(u64, u64)> { parts.concat() };
            let ranges = |reads: &[(u64, u64)]| merge(reads, g).0 as f64;
            let touched = leaves.iter().filter(|l| overlaps(&l.bounds, &rects[i])).count() as f64;
            let row = [
                touched,
                t.len() as f64,
                r.len() as f64,
                o.len() as f64,
                ranges(&join(&[&t, &r, o])),
                ranges(&join(&[&r, o])),
                ranges(&join(&[&t, o])),
                ranges(&join(&[&t, &r])),
                ranges(&t),
                ranges(&r),
                ranges(o),
            ];
            for (s, v) in sums.iter_mut().zip(row) {
                *s += v;
            }
            n += 1.0;
        }
        let m: Vec<f64> = sums.iter().map(|s| s / n).collect();
        println!(
            "{entry},{gap},{SUB_KIB},{},{},{},{},{},{},{},{},{},{},{},{}",
            m[0],
            m[1],
            m[2],
            m[3],
            m[4],
            m[5],
            m[6],
            m[7],
            m[8],
            m[9],
            m[10],
            m[4] / m[0]
        );
    }
}

fn summary(csv: &str) {
    const ENTRIES: [&str; 7] = [
        "architectural-1e5",
        "architectural-1e6",
        "mep-1e5",
        "industrial-1e5",
        "huge-coordinate-1e5",
        "spline-heavy-1e5",
        "spline-heavy-1e6",
    ];
    let text = std::fs::read_to_string(csv).expect("the sweep csv");
    let mut points: BTreeMap<(String, u64, u64), [u32; 7]> = BTreeMap::new();
    for l in text.lines().skip(1) {
        let c: Vec<&str> = l.split(',').collect();
        if !ENTRIES.contains(&c[0]) {
            continue;
        }
        let key = (c[1].to_string(), c[2].parse().expect("sub"), c[3].parse().expect("gap"));
        let flag = |i: usize| -> u32 { c[i].parse().expect("flag") };
        let e = points.entry(key).or_default();
        e[0] += 1;
        e[1] += flag(9);
        e[2] += flag(10);
        e[3] += flag(9) & flag(10);
        e[4] += flag(11) & flag(12);
        e[5] += flag(15) & flag(16);
        e[6] += flag(17) & flag(18);
    }
    println!(
        "candidate,sub_kib,gap_kib,entries,ranges_pass,bytes_pass,both_pass,both_pass_margin,both_pass_same_gap,both_pass_same_gap_margin"
    );
    for ((o, s, g), v) in points {
        let ranges = v[1];
        let bytes = v[2];
        println!("{o},{s},{g},{},{ranges},{bytes},{},{},{},{}", v[0], v[3], v[4], v[5], v[6]);
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("sweep") => sweep(&a[2], &a[3], &a[4], &a[5], &a[6]),
        Some("last") => last_sweep(&a[2], &a[3], &a[4], &a[5], &a[6]),
        Some("classes") => classes(&a[2], &a[3], &a[4], &a[5]),
        Some("classes-header") => println!(
            "entry,gap_kib,sub_kib,touched_leaves,table_reads,run_reads,other_reads,ranges_all,ranges_without_tables,ranges_without_runs,ranges_without_other,ranges_tables_only,ranges_runs_only,ranges_other_only,ranges_per_touched_leaf"
        ),
        Some("summary") => summary(&a[2]),
        Some("header") => println!(
            "entry,candidate,sub_kib,gap_kib,mid_ranges,mid_bytes,hot_only_mid_bytes,gate_alt_ranges,gate_alt_bytes,ranges_ok,bytes_ok,ranges_margin,bytes_margin,same_gap_alt_ranges,same_gap_alt_bytes,same_gap_ranges_ok,same_gap_bytes_ok,same_gap_ranges_margin,same_gap_bytes_margin"
        ),
        _ => panic!("measure header | sweep | last | classes | classes-header | summary"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_closes_before_the_entity_that_would_pass_the_target() {
        assert_eq!(cut(&[40, 40, 40], 64), vec![(0, 1, 40), (1, 2, 40), (2, 3, 40)]);
        assert_eq!(cut(&[40, 40, 40], 100), vec![(0, 2, 80), (2, 3, 40)]);
    }

    #[test]
    fn the_density_target_is_the_median_ratio_held_between_4_and_16_kib() {
        assert_eq!(density_target(1.0, 1.0), 8192);
        assert_eq!(density_target(100.0, 1.0), 4096);
        assert_eq!(density_target(0.001, 1.0), 16384);
        assert_eq!(density_target(2.0, 1.0), 4096);
        assert_eq!(density_target(0.5, 1.0), 16384);
    }

    #[test]
    fn a_candidate_is_named_by_the_ideas_it_switches_on() {
        assert_eq!(candidate_name([true, false, false]), "tables-one-read");
        assert_eq!(candidate_name([true, true, true]), "tables-one-read+runs-across-leaves+density-run-size");
        assert_eq!(candidates().len(), 9 + 4);
    }

    #[test]
    fn the_margin_needs_the_model_error_on_top_of_the_plain_pass() {
        assert_eq!(judge(4.0, 125.0, 4.0, 100.0), [1, 1, 0, 0]);
        assert_eq!(judge(3.0, 100.0, 4.0, 100.0), [1, 1, 1, 1]);
        assert_eq!(judge(4.1, 126.0, 4.0, 100.0), [0, 0, 0, 0]);
    }
}
