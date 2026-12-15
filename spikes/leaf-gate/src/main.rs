#![allow(missing_docs)]

use pvec_fixtures::{Geom, dump::load};
use spatial_index_spike::buckets::Buckets;
use spatial_index_spike::cells::Cells;
use spatial_index_spike::curve::hilbert;
use spatial_index_spike::quadtree::Quadtree;
use spatial_index_spike::rtree::RTree;
use spatial_index_spike::{Items, Model, items_of, merge, overlaps};
use std::collections::BTreeMap;

const GAPS_KIB: [u64; 3] = [64, 128, 256];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Order {
    Id,
    Hilbert,
    Str,
}

impl Order {
    fn name(self) -> &'static str {
        match self {
            Order::Id => "id",
            Order::Hilbert => "hilbert",
            Order::Str => "str",
        }
    }
}

#[derive(Clone, Copy)]
struct Cfg {
    typed: bool,
    writer_size: bool,
    header: u64,
    entry: u64,
    probe: u64,
    order: Order,
}

const WRITER: Cfg =
    Cfg { typed: true, writer_size: true, header: 8, entry: 56, probe: 4096, order: Order::Id };

struct World {
    items: Items,
    geoms: Vec<Geom>,
    rank: Vec<u32>,
    leaf_of: Vec<u32>,
    hot_leaf_of: Vec<u32>,
    leaf_bounds: Vec<[f64; 4]>,
}

fn union(a: &[f64; 4], b: &[f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn hot_kind(g: &Geom) -> Option<(u8, u64)> {
    match g {
        Geom::Line { .. } => Some((1, 12 + 8 * 4)),
        Geom::Polyline { pts } => Some((2, 16 + 16 * pts.len() as u64)),
        Geom::Circle { .. } | Geom::Arc { .. } => Some((3, 12 + 8 * 5)),
        Geom::Ellipse { .. } => Some((4, 12 + 8 * 7)),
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
    let mut leaf_of = vec![0u32; n];
    let mut hot_leaf_of = vec![u32::MAX; n];
    let mut hot_seen = 0usize;
    for (pos, k) in keyed.iter().enumerate() {
        rank[k.1 as usize] = pos as u32;
        leaf_of[k.1 as usize] = (pos / LEAF) as u32;
        if hot_kind(&geoms[k.1 as usize]).is_some() {
            hot_leaf_of[k.1 as usize] = (hot_seen / LEAF) as u32;
            hot_seen += 1;
        }
    }
    let mut leaf_bounds =
        vec![[f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY]; n.div_ceil(LEAF)];
    for (e, &l) in leaf_of.iter().enumerate() {
        leaf_bounds[l as usize] = union(&leaf_bounds[l as usize], &items.bbox[e]);
    }
    World { items, geoms, rank, leaf_of, hot_leaf_of, leaf_bounds }
}

struct Run {
    bounds: [f64; 4],
    offset: u64,
    len: u64,
}

struct Group {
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

fn gate_passes(shipped_ranges: f64, shipped_bytes: f64, best_ranges: f64, best_bytes: f64) -> (bool, bool) {
    const BYTES_FACTOR: f64 = 1.25;
    (shipped_ranges <= best_ranges, shipped_bytes <= BYTES_FACTOR * best_bytes)
}

fn layout_of(w: &World, target: u64, cfg: Cfg, region_start: u64) -> Vec<Group> {
    let mut buckets: BTreeMap<(u32, u8), Vec<u32>> = BTreeMap::new();
    for e in 0..w.items.len() {
        let (leaf, key) = if cfg.typed {
            match hot_kind(&w.geoms[e]) {
                Some((k, _)) => (w.hot_leaf_of[e], k),
                None => continue,
            }
        } else {
            (w.leaf_of[e], 0)
        };
        buckets.entry((leaf, key)).or_default().push(e as u32);
    }
    let size_of = |e: u32| -> u64 {
        if cfg.writer_size {
            hot_kind(&w.geoms[e as usize]).map_or(0, |k| k.1)
        } else {
            u64::from(w.items.size[e as usize])
        }
    };
    let center = |e: u32, axis: usize| w.items.center(e as usize)[axis];
    let stored_len = |run: &[u32]| -> u64 {
        let n = run.len() as u64;
        match hot_kind(&w.geoms[run[0] as usize]).map_or(0, |k| k.0) {
            2 => {
                let m: u64 =
                    run.iter()
                        .map(|&e| {
                            if let Geom::Polyline { pts } = &w.geoms[e as usize] {
                                pts.len() as u64
                            } else {
                                0
                            }
                        })
                        .sum();
                (36 + 12 * n).div_ceil(8) * 8 + 16 * m
            }
            1 => 32 + 8 * n + 8 * 4 * n,
            3 => 32 + 8 * n + 8 * 5 * n,
            _ => 32 + 8 * n + 8 * 7 * n,
        }
    };
    let mut groups = Vec::new();
    let mut cursor = region_start;
    for (_, mut members) in buckets {
        match cfg.order {
            Order::Id => members.sort_unstable(),
            Order::Hilbert => members.sort_unstable_by_key(|&e| w.rank[e as usize]),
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
        let sizes: Vec<u64> = members.iter().map(|&e| size_of(e)).collect();
        let cuts = cut(&sizes, target);
        let table_len = cfg.header + cfg.entry * cuts.len() as u64;
        let mut at = cursor + table_len;
        let mut runs = Vec::with_capacity(cuts.len());
        for (a, b, cut_len) in cuts {
            let len = if cfg.writer_size { stored_len(&members[a..b]) } else { cut_len };
            let bounds = members[a..b]
                .iter()
                .map(|&e| w.items.bbox[e as usize])
                .reduce(|x, y| union(&x, &y))
                .expect("a run has entities");
            runs.push(Run { bounds, offset: at, len });
            at += len;
        }
        let bounds = runs.iter().map(|r| r.bounds).reduce(|x, y| union(&x, &y)).expect("a group has runs");
        groups.push(Group { bounds, base: cursor, table_len, total_len: at - cursor, runs });
        cursor = at;
    }
    groups
}

fn reads_of(groups: &[Group], cfg: Cfg, rect: &[f64; 4]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    for g in groups.iter().filter(|g| overlaps(&g.bounds, rect)) {
        if cfg.probe > 0 {
            out.push((g.base, g.total_len.min(cfg.probe)));
            if g.table_len > cfg.probe {
                out.push((g.base, g.table_len));
            }
        } else {
            out.push((g.base, g.table_len));
        }
        for r in g.runs.iter().filter(|r| overlaps(&r.bounds, rect)) {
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
    let text = std::fs::read_to_string(path).expect("the blocks file");
    let mut v: Vec<Block> = text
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
        .collect();
    v.sort_by_key(|b| b.offset);
    v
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
    all_ranges: f64,
    all_bytes: f64,
}

fn stats(gap_kib: u64, other: Option<&Other>, reads: &dyn Fn(usize) -> Vec<(u64, u64)>) -> Stats {
    let mut s = Stats::default();
    let mut mid_n = 0.0;
    for i in 0..200 {
        let mut all = reads(i);
        if let Some(o) = other {
            all.extend(&o.reads[i]);
        }
        let (n, b) = merge(&all, gap_kib * 1024);
        let (nr, nb) = (n as f64, b as f64);
        s.all_ranges += nr;
        s.all_bytes += nb;
        if i % 4 == 2 {
            s.mid_ranges += nr;
            s.mid_bytes += nb;
            mid_n += 1.0;
        }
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

type ArmStats = (String, [Stats; 3]);

struct Alternatives {
    index: Vec<ArmStats>,
    block: Vec<ArmStats>,
}

fn alternatives(items: &Items, rects: &[[f64; 4]]) -> Alternatives {
    let total: u64 = items.size.iter().map(|&s| u64::from(s)).sum();
    let mean = (total as f64 / items.len() as f64).max(1.0);
    type Candidate = (bool, String, Box<dyn Model>);
    let mut models: Vec<Candidate> = vec![
        (false, "quadtree".into(), Box::new(Quadtree::build(items, 10))),
        (false, "rtree-512-64".into(), Box::new(RTree::build(items, 512, 64))),
        (false, "rtree-64-32".into(), Box::new(RTree::build(items, 64, 32))),
        (false, "cells-ref12".into(), Box::new(Cells::build(items, 10, false))),
        (false, "cells-ref28".into(), Box::new(Cells::build(items, 10, true))),
        (false, "buckets-7".into(), Box::new(Buckets::build(items, 7))),
        (false, "buckets-8".into(), Box::new(Buckets::build(items, 8))),
    ];
    for kib in [16usize, 64, 256, 1024] {
        let cap = ((kib * 1024) as f64 / mean).round().max(1.0) as usize;
        models.push((true, format!("rtree-{kib}"), Box::new(RTree::build(items, cap, 64))));
    }
    let mut out = Alternatives { index: Vec::new(), block: Vec::new() };
    for (block, name, m) in models {
        let plans: Vec<Vec<(u64, u64)>> = rects.iter().map(|r| m.query(items, r).all_reads()).collect();
        let per_gap = GAPS_KIB.map(|g| stats(g, None, &|i| plans[i].clone()));
        if block {
            out.block.push((name, per_gap));
        } else {
            out.index.push((name, per_gap));
        }
    }
    out
}

fn alts_cmd(entry: &str, dump: &str, vp: &str, platform: &str) {
    let w = world_of(entry, dump);
    let a = alternatives(&w.items, &rects_of(vp));
    for (kind, list) in [("index", &a.index), ("block", &a.block)] {
        for (name, m) in list {
            for (g, s) in GAPS_KIB.iter().zip(m) {
                println!(
                    "{entry},{platform},{kind},{name},{g},{},{},{},{}",
                    s.mid_ranges, s.mid_bytes, s.all_ranges, s.all_bytes
                );
            }
        }
    }
}

fn row(entry: &str, layout: &str, variant: &str, gap: u64, s: Stats, real: Option<Stats>) {
    let r = real.map_or(",,,".to_string(), |r| {
        format!("{},{},{},{}", r.mid_ranges, r.mid_bytes, r.all_ranges, r.all_bytes)
    });
    println!(
        "{entry},{layout},{variant},{gap},{},{},{},{},{r}",
        s.mid_ranges, s.mid_bytes, s.all_ranges, s.all_bytes
    );
}

fn real_stats(path: &str) -> Option<Stats> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut s = Stats::default();
    for l in text.lines() {
        let c: Vec<&str> = l.split(',').collect();
        if c.len() != 7 || c[3] != "64" {
            continue;
        }
        let (r, b): (f64, f64) = (c[5].parse().expect("ranges"), c[6].parse().expect("bytes"));
        if c[4] == "mid" {
            s.mid_ranges = r;
            s.mid_bytes = b;
        } else {
            s.all_ranges = r;
            s.all_bytes = b;
        }
    }
    Some(s)
}

fn reconcile(entry: &str, dump: &str, vp: &str, dir: &str) {
    let w = world_of(entry, dump);
    let rects = rects_of(vp);
    let gap = 64;
    let blocks = blocks_of(&format!("{dir}/{entry}.blocks.csv"));
    let plain_other = other_of(&format!("{dir}/{entry}.plain.other.csv"));
    let real = |layout: &str| real_stats(&format!("{dir}/{entry}.{layout}.rows.csv"));
    let mut leaf_sizes = vec![0u64; w.leaf_bounds.len()];
    for e in 0..w.items.len() {
        leaf_sizes[w.leaf_of[e] as usize] += u64::from(w.items.size[e]);
    }
    let leaf_reads = |i: usize| -> Vec<(u64, u64)> {
        let mut at = 0u64;
        let mut out = Vec::new();
        for (leaf, s) in leaf_sizes.iter().enumerate() {
            if overlaps(&w.leaf_bounds[leaf], &rects[i]) {
                out.push((at, *s));
            }
            at += s;
        }
        out
    };
    let block_reads = |i: usize| -> Vec<(u64, u64)> {
        blocks.iter().filter(|b| overlaps(&b.bounds, &rects[i])).map(|b| (b.offset, b.len)).collect()
    };
    row(entry, "plain", "adr-leaf-raw", gap, stats(gap, None, &leaf_reads), None);
    row(entry, "plain", "real-blocks", gap, stats(gap, None, &block_reads), None);
    row(
        entry,
        "plain",
        "real-blocks-plus-other",
        gap,
        stats(gap, Some(&plain_other), &block_reads),
        real("plain"),
    );
    let adr = Cfg { typed: false, writer_size: false, header: 0, entry: 48, probe: 0, order: Order::Hilbert };
    let typed_hilbert = Cfg { order: Order::Hilbert, ..WRITER };
    for kib in [16u64, 32, 64, 128] {
        let layout = format!("sb{kib}");
        let other = other_of(&format!("{dir}/{entry}.{layout}.other.csv"));
        let t = kib * 1024;
        let la = layout_of(&w, t, adr, 0);
        let lh = layout_of(&w, t, typed_hilbert, other.region_start);
        let li = layout_of(&w, t, WRITER, other.region_start);
        row(
            entry,
            &layout,
            "adr-hilbert-mixed-raw",
            gap,
            stats(gap, None, &|i| reads_of(&la, adr, &rects[i])),
            None,
        );
        row(
            entry,
            &layout,
            "hilbert-typed",
            gap,
            stats(gap, None, &|i| reads_of(&lh, typed_hilbert, &rects[i])),
            None,
        );
        row(entry, &layout, "id-typed", gap, stats(gap, None, &|i| reads_of(&li, WRITER, &rects[i])), None);
        row(
            entry,
            &layout,
            "id-typed-plus-other",
            gap,
            stats(gap, Some(&other), &|i| reads_of(&li, WRITER, &rects[i])),
            real(&layout),
        );
    }
}

fn groups_cmd(entry: &str, dump: &str, dir: &str) {
    let w = world_of(entry, dump);
    let blocks = std::fs::read_to_string(format!("{dir}/{entry}.blocks.csv")).expect("blocks");
    let mut real: BTreeMap<(u32, u16), (u64, u64)> = BTreeMap::new();
    for l in blocks.lines().skip(1) {
        let c: Vec<&str> = l.split(',').collect();
        real.insert(
            (c[1].parse().expect("cell"), c[2].parse().expect("subtype")),
            (c[3].parse().expect("count"), c[4].parse().expect("len")),
        );
    }
    let mut model: BTreeMap<(u32, u16), (u64, u64)> = BTreeMap::new();
    for e in 0..w.items.len() {
        if let Some((k, s)) = hot_kind(&w.geoms[e]) {
            let x = model.entry((w.hot_leaf_of[e] + 1, u16::from(k))).or_default();
            x.0 += 1;
            x.1 += s;
        }
    }
    println!("entry,cell,subtype,real_count,model_count,real_len,model_len");
    let keys: std::collections::BTreeSet<_> = real.keys().chain(model.keys()).copied().collect();
    for k in keys {
        let (r, m) = (real.get(&k).copied().unwrap_or_default(), model.get(&k).copied().unwrap_or_default());
        println!("{entry},{},{},{},{},{},{}", k.0, k.1, r.0, m.0, r.1, m.1);
    }
}

fn sweep(entry: &str, dump: &str, vp: &str, dir: &str) {
    const SUB_KIB: [u64; 6] = [4, 8, 16, 32, 64, 128];
    let w = world_of(entry, dump);
    let rects = rects_of(vp);
    let alts = alternatives(&w.items, &rects);
    let best = |alts: &[ArmStats], gi: usize| -> (f64, f64) {
        (
            alts.iter().map(|a| a.1[gi].mid_ranges).fold(f64::INFINITY, f64::min),
            alts.iter().map(|a| a.1[gi].mid_bytes).fold(f64::INFINITY, f64::min),
        )
    };
    let block_best = alts.block.iter().map(|a| a.1[0].all_bytes).fold(f64::INFINITY, f64::min);
    let (br, bb) = best(&alts.index, 0);
    for order in [Order::Id, Order::Hilbert, Order::Str] {
        let cfg = Cfg { order, ..WRITER };
        for kib in SUB_KIB {
            let from = if [16, 32, 64, 128].contains(&kib) { format!("sb{kib}") } else { "sb16".to_string() };
            let other = other_of(&format!("{dir}/{entry}.{from}.other.csv"));
            let groups = layout_of(&w, kib * 1024, cfg, other.region_start);
            for (gi, gap) in GAPS_KIB.into_iter().enumerate() {
                let s = stats(gap, Some(&other), &|i| reads_of(&groups, cfg, &rects[i]));
                let (gr, gb) = best(&alts.index, gi);
                let block_over = if ["architectural-1e5", "architectural-1e6"].contains(&entry) {
                    format!("{:.4}", s.all_bytes / block_best - 1.0)
                } else {
                    String::new()
                };
                let at64 = gate_passes(s.mid_ranges, s.mid_bytes, br, bb);
                let same = gate_passes(s.mid_ranges, s.mid_bytes, gr, gb);
                println!(
                    "{entry},{},{kib},{gap},{},{},{},{},{br},{bb},{},{},{gr},{gb},{},{},{block_best},{block_over}",
                    order.name(),
                    s.mid_ranges,
                    s.mid_bytes,
                    s.all_ranges,
                    s.all_bytes,
                    u8::from(at64.0),
                    u8::from(at64.1),
                    u8::from(same.0),
                    u8::from(same.1),
                );
            }
        }
    }
}

fn summary(csv: &str) {
    const INDEX_ENTRIES: [&str; 7] = [
        "architectural-1e5",
        "architectural-1e6",
        "mep-1e5",
        "industrial-1e5",
        "huge-coordinate-1e5",
        "spline-heavy-1e5",
        "spline-heavy-1e6",
    ];
    const BLOCK_OFF_BEST: f64 = 0.10;
    let text = std::fs::read_to_string(csv).expect("the sweep csv");
    let mut points: BTreeMap<(String, u64, u64), [u32; 6]> = BTreeMap::new();
    for l in text.lines().skip(1) {
        let c: Vec<&str> = l.split(',').collect();
        if !INDEX_ENTRIES.contains(&c[0]) {
            continue;
        }
        let key = (c[1].to_string(), c[2].parse().expect("sub"), c[3].parse().expect("gap"));
        let p: Vec<u32> = [10usize, 11, 14, 15].iter().map(|&i| c[i].parse().expect("flag")).collect();
        let e = points.entry(key).or_default();
        e[0] += p[0];
        e[1] += p[1];
        e[2] += p[0] & p[1];
        e[3] += p[2] & p[3];
        e[4] += 1;
        if !c[17].is_empty() && c[17].parse::<f64>().expect("over") <= BLOCK_OFF_BEST {
            e[5] += 1;
        }
    }
    println!(
        "order,sub_kib,gap_kib,entries,ranges_pass,bytes_pass,both_pass,both_pass_same_gap,block_scales_within_10pct"
    );
    for ((o, s, g), v) in points {
        println!("{o},{s},{g},{},{},{},{},{},{}", v[4], v[0], v[1], v[2], v[3], v[5]);
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("alts") => alts_cmd(&a[2], &a[3], &a[4], &a[5]),
        Some("groups") => groups_cmd(&a[2], &a[3], &a[4]),
        Some("reconcile") => reconcile(&a[2], &a[3], &a[4], &a[5]),
        Some("sweep") => sweep(&a[2], &a[3], &a[4], &a[5]),
        Some("summary") => summary(&a[2]),
        Some("header") => {
            println!("entry,platform,kind,arm,gap_kib,mid_ranges,mid_bytes,all_ranges,all_bytes");
            println!(
                "entry,layout,variant,gap_kib,mid_ranges,mid_bytes,all_ranges,all_bytes,real_mid_ranges,real_mid_bytes,real_all_ranges,real_all_bytes"
            );
            println!(
                "entry,order,sub_kib,gap_kib,mid_ranges,mid_bytes,all_ranges,all_bytes,alt_mid_ranges,alt_mid_bytes,ranges_ok,bytes_ok,alt_gap_mid_ranges,alt_gap_mid_bytes,ranges_ok_same_gap,bytes_ok_same_gap,block_best_all_bytes,block_over_best"
            );
        }
        _ => panic!("measure header | alts | groups | reconcile | sweep | summary"),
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
    fn an_entity_larger_than_the_target_stands_alone() {
        assert_eq!(cut(&[10, 500, 10], 64), vec![(0, 1, 10), (1, 2, 500), (2, 3, 10)]);
    }

    #[test]
    fn the_gate_needs_no_more_ranges_and_at_most_a_quarter_more_bytes() {
        assert_eq!(gate_passes(4.0, 125.0, 4.0, 100.0), (true, true));
        assert_eq!(gate_passes(4.1, 126.0, 4.0, 100.0), (false, false));
    }
}
