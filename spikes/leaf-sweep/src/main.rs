//! E3.4 step 1 (pvec#344): the leaf size, sub-block, codec, coalescing and directory sweep, on bytes and ranges.
//!
//!   measure header
//!   measure arms ENTRY DUMP VIEWPORTS PLATFORM [timed]   one CSV row per arm, on the shape dump of a corpus entry
//!   measure pareto CSV                              the Pareto tables as markdown
//!
//! The model is the layout benchmark's (spikes/spatial-index): entities in Hilbert order, 8 bytes per f64 and 5 of
//! framing, a cold reader per viewport. Payload bytes are built for real (the dump's numbers in the model's layout),
//! so the codecs see the data they would see, one block at a time. Decode time is measured only with `timed` (the bench
//! queue job pvec-e344-sweep): every block a viewport touches is decoded with the pure-Rust decoders (lz4_flex, miniz_oxide,
//! ruzstd), best of 3, and decode_s is the mean over the 200 viewports of the decode seconds of the blocks each touches.
//! Without `timed` the decode_s column is empty. Nothing is written to disk but the rows.
#![allow(missing_docs)]

use pvec_fixtures::{Geom, dump::load};
use spatial_index_spike::{curve::hilbert, items_of, overlaps, size_model};

const LEAVES: [usize; 4] = [4096, 8192, 16384, 32768];
/// Decoded KiB of a sub-block; 0 is one block per leaf, today's layout.
const SUBS: [usize; 4] = [0, 64, 128, 256];
const CODECS: [&str; 4] = ["lz4", "deflate6", "zstd3", "zstd9"];
const GAPS_KIB: [u64; 2] = [64, 256];
const CAPS_MIB: [u64; 2] = [4, 16];
const DIRS: [&str; 2] = ["whole", "paged"];
/// (name, Mbit/s, round trip in ms): the three links of #334.
const LINKS: [(&str, f64, f64); 3] = [("5", 5.0, 100.0), ("25", 25.0, 50.0), ("100", 100.0, 20.0)];
const HEADER: &str = "entry,platform,leaf,sub_kib,codec,gap_kib,cap_mib,dir,shipped,vp_bytes_total,vp_bytes_p95,vp_ranges_total,vp_ranges_p95,vp_rounds_mean,decoded_peak,decoded_total,open_bytes,tier0_bytes,first_paint_bytes,tier0_s_5,tier0_s_25,tier0_s_100,refine_s_5,refine_s_25,refine_s_100,file_bytes,decode_s,decoded_p95";
/// Bytes of one directory entry (bounds, offset, length) at every level, and of the file header.
const ENTRY: u64 = 48;
const FILE_HEADER: u64 = 64;
const FANOUT: usize = 32;
/// Requests in flight at once on a link.
const PARALLEL: u64 = 6;
/// Bytes per entity of a Tier 0 record in the model: id and four f32 bounds.
const TIER0_RECORD: usize = 20;

fn payload(g: &Geom, out: &mut Vec<f64>) {
    match g {
        Geom::Line { a, b } => out.extend([a[0], a[1], b[0], b[1]]),
        Geom::Circle { c, r } => out.extend([c[0], c[1], *r]),
        Geom::Arc { c, r, a0, a1 } => out.extend([c[0], c[1], *r, *a0, *a1]),
        Geom::Ellipse { c, a, b, rot, t0, t1 } => out.extend([c[0], c[1], *a, *b, *rot, *t0, *t1]),
        Geom::Polyline { pts } => out.extend(pts.iter().flatten()),
        Geom::Spline { cps, knots, weights, .. } => {
            out.extend(cps.iter().flatten());
            out.extend(knots);
            out.extend(weights.iter().flatten());
        }
        Geom::Composite { parts } => parts.iter().for_each(|p| payload(p, out)),
    }
}

fn union(a: &[f64; 4], b: &[f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn compress_bytes(codec: &str, data: &[u8]) -> Vec<u8> {
    match codec {
        "lz4" => lz4_flex::block::compress(data),
        "deflate6" => miniz_oxide::deflate::compress_to_vec(data, 6),
        "zstd3" => zstd::bulk::compress(data, 3).expect("zstd"),
        _ => zstd::bulk::compress(data, 9).expect("zstd"),
    }
}

fn compress(codec: &str, data: &[u8]) -> u64 {
    compress_bytes(codec, data).len() as u64
}

/// The pure-Rust decoders: the inverse of `compress_bytes` for a block of `raw` bytes.
fn decompress(codec: &str, data: &[u8], raw: usize) -> Vec<u8> {
    use std::io::Read;
    match codec {
        "lz4" => lz4_flex::block::decompress(data, raw).expect("lz4"),
        "deflate6" => miniz_oxide::inflate::decompress_to_vec(data).expect("inflate"),
        _ => {
            let mut out = Vec::with_capacity(raw);
            ruzstd::decoding::StreamingDecoder::new(data)
                .expect("zstd frame")
                .read_to_end(&mut out)
                .expect("zstd");
            out
        }
    }
}

/// Ranges whose gap is at most `gap` merge while the request stays within `cap`; one longer than `cap` is split.
/// Returns (requests, bytes read).
fn merge(mut v: Vec<(u64, u64)>, gap: u64, cap: u64) -> (u64, u64) {
    v.sort_unstable();
    let (mut n, mut bytes) = (0u64, 0u64);
    let mut cur: Option<(u64, u64)> = None;
    let close = |c: (u64, u64), n: &mut u64, bytes: &mut u64| {
        *n += (c.1 - c.0).div_ceil(cap).max(1);
        *bytes += c.1 - c.0;
    };
    for (s, len) in v {
        let e = s + len;
        cur = match cur {
            Some(c) if s <= c.1 + gap && e.max(c.1) - c.0 <= cap => Some((c.0, c.1.max(e))),
            Some(c) => {
                close(c, &mut n, &mut bytes);
                Some((s, e))
            }
            None => Some((s, e)),
        };
    }
    if let Some(c) = cur {
        close(c, &mut n, &mut bytes);
    }
    (n, bytes)
}

fn p95(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[(v.len() * 95).div_ceil(100) - 1]
}

fn arms(entry: &str, dump: &str, viewports: &str, platform: &str, timed: bool) {
    let d = load(entry, &std::fs::read(dump).expect("the dump")).unwrap_or_else(|e| panic!("{entry}: {e}"));
    let rects: Vec<[f64; 4]> = std::fs::read_to_string(viewports)
        .expect("viewports")
        .lines()
        .map(|l| {
            let v: Vec<f64> = l.split(',').map(|x| x.parse().expect("a number")).collect();
            [v[0], v[1], v[2], v[3]]
        })
        .collect();
    assert_eq!(rects.len(), 200, "200 recorded viewports");
    let items = items_of(&d);
    let n = items.len();
    let mut keyed: Vec<(u64, u32)> = (0..n as u32)
        .map(|i| {
            let (ix, iy) = items.cell_of(items.center(i as usize), 16);
            (hilbert(16, ix, iy), i)
        })
        .collect();
    keyed.sort_unstable();
    let order: Vec<usize> = keyed.iter().map(|k| k.1 as usize).collect();
    let bbox: Vec<[f64; 4]> = order.iter().map(|&e| items.bbox[e]).collect();
    // The payload of every entity in file order: tag, id, the numbers, zero padding up to the model's size.
    let (mut raw, mut off) = (Vec::new(), vec![0usize]);
    for &e in &order {
        let mut f = Vec::new();
        payload(&d.entities[e].geom, &mut f);
        let want = size_model(&d.entities[e].geom) as usize;
        raw.push(d.entities[e].geom.tag());
        raw.extend((e as u32).to_le_bytes());
        f.iter().for_each(|x| raw.extend(x.to_le_bytes()));
        raw.resize(off[off.len() - 1] + want, 0);
        off.push(raw.len());
    }
    for &leaf in &LEAVES {
        let leaves: Vec<(usize, usize)> = (0..n).step_by(leaf).map(|a| (a, (a + leaf).min(n))).collect();
        let mut levels: Vec<Vec<[f64; 4]>> = vec![
            leaves
                .iter()
                .map(|&(a, b)| bbox[a..b].iter().copied().reduce(|x, y| union(&x, &y)).unwrap())
                .collect(),
        ];
        while levels.last().unwrap().len() > 1 {
            let next = levels
                .last()
                .unwrap()
                .chunks(FANOUT)
                .map(|c| c.iter().copied().reduce(|x, y| union(&x, &y)).unwrap())
                .collect();
            levels.push(next);
        }
        let depth = levels.len();
        let dir_bytes: u64 = levels.iter().map(|l| l.len() as u64 * ENTRY).sum();
        // Tier 0, compressed per leaf with deflate 6 (the shipped policy), whatever the exact payload does.
        let (mut t0_bytes, mut t0_raw) = (0u64, Vec::new());
        for &(a, b) in &leaves {
            t0_raw.clear();
            for (k, bb) in bbox[a..b].iter().enumerate() {
                t0_raw.extend(((a + k) as u32).to_le_bytes());
                bb.iter().for_each(|x| t0_raw.extend((*x as f32).to_le_bytes()));
            }
            debug_assert_eq!(t0_raw.len(), (b - a) * TIER0_RECORD);
            t0_bytes += compress("deflate6", &t0_raw);
        }
        for &sub in &SUBS {
            // Blocks: a leaf, or its entities in Hilbert order cut into runs of at most `sub` KiB decoded.
            let mut blocks: Vec<(usize, usize, usize)> = Vec::new(); // (first, end, leaf)
            for (li, &(a, b)) in leaves.iter().enumerate() {
                if sub == 0 {
                    blocks.push((a, b, li));
                    continue;
                }
                let mut s = a;
                for k in a..b {
                    if k > s && off[k + 1] - off[s] > sub * 1024 {
                        blocks.push((s, k, li));
                        s = k;
                    }
                }
                blocks.push((s, b, li));
            }
            let bbs: Vec<[f64; 4]> = blocks
                .iter()
                .map(|&(a, b, _)| bbox[a..b].iter().copied().reduce(|x, y| union(&x, &y)).unwrap())
                .collect();
            let rawlen: Vec<u64> = blocks.iter().map(|&(a, b, _)| (off[b] - off[a]) as u64).collect();
            // Per-leaf sub-block tables (none when there are no sub-blocks), in leaf order.
            let mut tab_off = vec![0u64; leaves.len() + 1];
            if sub > 0 {
                for &(_, _, li) in &blocks {
                    tab_off[li + 1] += ENTRY;
                }
            }
            for i in 0..leaves.len() {
                tab_off[i + 1] += tab_off[i];
            }
            let tables = tab_off[leaves.len()];
            // What each viewport touches, which no codec or request rule changes.
            #[allow(clippy::type_complexity)]
            let touched: Vec<(Vec<usize>, Vec<usize>, Vec<Vec<usize>>)> = rects
                .iter()
                .map(|r| {
                    let tl: Vec<usize> = (0..leaves.len()).filter(|&i| overlaps(&levels[0][i], r)).collect();
                    let tb: Vec<usize> = (0..blocks.len())
                        .filter(|&i| tl.binary_search(&blocks[i].2).is_ok() && overlaps(&bbs[i], r))
                        .collect();
                    // Directory pages (the children of one node) read top down: pages[l] at level l.
                    let pages: Vec<Vec<usize>> = (0..depth - 1)
                        .map(|l| {
                            (0..levels[l + 1].len()).filter(|&p| overlaps(&levels[l + 1][p], r)).collect()
                        })
                        .collect();
                    (tl, tb, pages)
                })
                .collect();
            let level_off: Vec<u64> = {
                let mut at = FILE_HEADER;
                let mut v = vec![0; depth];
                for l in (0..depth).rev() {
                    v[l] = at;
                    at += levels[l].len() as u64 * ENTRY;
                }
                v
            };
            // One thread per codec: each compresses every block alone, as the container does.
            let packed: Vec<Vec<Vec<u8>>> = std::thread::scope(|s| {
                let hs: Vec<_> = CODECS
                    .iter()
                    .map(|c| {
                        let (blocks, raw, off) = (&blocks, &raw, &off);
                        s.spawn(move || {
                            blocks
                                .iter()
                                .map(|&(a, b, _)| compress_bytes(c, &raw[off[a]..off[b]]))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().expect("codec thread")).collect()
            });
            let comp: Vec<Vec<u64>> =
                packed.iter().map(|p| p.iter().map(|b| b.len() as u64).collect()).collect();
            // Decode time, one thread, one codec at a time so nothing else runs beside the timing: best of 3 for each block
            // some viewport touches, then the mean over the viewports of the sum over the blocks it touches.
            let dsec: Vec<String> = (0..CODECS.len())
                .map(|ci| {
                    if !timed {
                        return String::new();
                    }
                    let mut dt = vec![0.0f64; blocks.len()];
                    for i in
                        (0..blocks.len()).filter(|&i| touched.iter().any(|t| t.1.binary_search(&i).is_ok()))
                    {
                        let want = &raw[off[blocks[i].0]..off[blocks[i].1]];
                        dt[i] = (0..3)
                            .map(|_| {
                                let t = std::time::Instant::now();
                                let out = decompress(CODECS[ci], &packed[ci][i], want.len());
                                let s = t.elapsed().as_secs_f64();
                                assert!(out == want, "{entry}: block {i} round-trips with {}", CODECS[ci]);
                                s
                            })
                            .fold(f64::MAX, f64::min);
                    }
                    let per_vp: f64 = touched.iter().map(|t| t.1.iter().map(|&i| dt[i]).sum::<f64>()).sum();
                    format!("{:.6}", per_vp / rects.len() as f64)
                })
                .collect();
            for (ci, codec) in CODECS.iter().enumerate() {
                let mut boff = vec![0u64; blocks.len() + 1];
                for i in 0..blocks.len() {
                    boff[i + 1] = boff[i] + comp[ci][i];
                }
                let file_bytes = FILE_HEADER + dir_bytes + tables + t0_bytes + boff[blocks.len()];
                for &gap in &GAPS_KIB {
                    for &cap in &CAPS_MIB {
                        for dir in DIRS {
                            let (gap_b, cap_b) = (gap << 10, cap << 20);
                            let (mut bytes, mut ranges, mut rounds) = (Vec::new(), Vec::new(), 0.0);
                            let (mut dpeak, mut dtotal, mut dvp) = (0u64, 0u64, Vec::new());
                            for (tl, tb, pages) in &touched {
                                let (pr, pb) =
                                    merge(tb.iter().map(|&i| (boff[i], comp[ci][i])).collect(), gap_b, cap_b);
                                let (tr, tby) = merge(
                                    tl.iter()
                                        .map(|&i| (tab_off[i], tab_off[i + 1] - tab_off[i]))
                                        .filter(|r| r.1 > 0)
                                        .collect(),
                                    gap_b,
                                    cap_b,
                                );
                                let (mut dr, mut db) = (0, 0);
                                if dir == "paged" {
                                    // The pages of the levels below the root (the root is read at open).
                                    let mut rs = Vec::new();
                                    for l in 0..depth - 1 {
                                        for &p in &pages[l] {
                                            let (a, b) =
                                                (p * FANOUT, ((p + 1) * FANOUT).min(levels[l].len()));
                                            rs.push((
                                                level_off[l] + a as u64 * ENTRY,
                                                (b - a) as u64 * ENTRY,
                                            ));
                                        }
                                    }
                                    (dr, db) = merge(rs, gap_b, cap_b);
                                }
                                let dec: u64 = tb.iter().map(|&i| rawlen[i]).sum();
                                dpeak = dpeak.max(dec);
                                dtotal += dec;
                                dvp.push(dec as f64);
                                bytes.push((pb + tby + db) as f64);
                                ranges.push((pr + tr + dr) as f64);
                                rounds += ((pr).div_ceil(PARALLEL)
                                    + u64::from(tr > 0)
                                    + if dir == "paged" { (depth - 1) as u64 } else { 0 })
                                    as f64;
                            }
                            let tot = |v: &[f64]| v.iter().sum::<f64>();
                            let (btot, rtot) = (tot(&bytes), tot(&ranges));
                            let (bp, rp) = (p95(&mut bytes.clone()), p95(&mut ranges.clone()));
                            let root = ENTRY;
                            let open = FILE_HEADER + if dir == "whole" { dir_bytes } else { root };
                            let open_rounds = if dir == "whole" { 3 } else { 1 + depth as u64 };
                            let t0_ranges = t0_bytes.div_ceil(cap_b).max(1);
                            let all_ranges = (boff[blocks.len()] + tables).div_ceil(cap_b).max(1);
                            let time = |bytes: u64, req: u64, mbit: f64, rtt: f64| {
                                (open_rounds + req.div_ceil(PARALLEL)) as f64 * rtt / 1000.0
                                    + bytes as f64 * 8.0 / (mbit * 1_000_000.0)
                            };
                            let mut cols = Vec::new();
                            for &(_, mbit, rtt) in &LINKS {
                                cols.push(time(open + t0_bytes, t0_ranges, mbit, rtt));
                            }
                            let mut refine = Vec::new();
                            for &(_, mbit, rtt) in &LINKS {
                                let paged_rest = if dir == "paged" { dir_bytes - root } else { 0 };
                                refine.push(time(
                                    open + paged_rest + t0_bytes + tables + boff[blocks.len()],
                                    t0_ranges + all_ranges,
                                    mbit,
                                    rtt,
                                ));
                            }
                            let shipped = leaf == 32768
                                && sub == 0
                                && *codec == "deflate6"
                                && gap == 64
                                && cap == 16
                                && dir == "whole";
                            println!(
                                "{entry},{platform},{leaf},{sub},{codec},{gap},{cap},{dir},{},{btot},{bp},{rtot},{rp},{:.3},{dpeak},{dtotal},{open},{t0_bytes},{},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{file_bytes},{},{}",
                                u8::from(shipped),
                                rounds / rects.len() as f64,
                                open + t0_bytes,
                                cols[0],
                                cols[1],
                                cols[2],
                                refine[0],
                                refine[1],
                                refine[2],
                                dsec[ci],
                                p95(&mut dvp)
                            );
                        }
                    }
                }
            }
        }
    }
}

fn pareto(csv: &str) {
    let text = std::fs::read_to_string(csv).expect("the csv");
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some(HEADER), "header");
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect()).collect();
    let mut entries: Vec<&str> = rows.iter().map(|r| r[0]).collect();
    entries.dedup();
    // Minimised: bytes and ranges of the 200 viewports, bytes before first paint, decoded peak.
    let key = |r: &Vec<&str>| [9usize, 11, 18, 27].map(|c| r[c].parse::<f64>().expect("a number"));
    let dominates = |a: [f64; 4], b: [f64; 4]| a.iter().zip(&b).all(|(x, y)| x <= y) && a != b;
    for e in entries {
        let mine: Vec<&Vec<&str>> = rows.iter().filter(|r| r[0] == e).collect();
        println!("### {e}\n");
        println!(
            "{} arms, {} non-dominated.\n",
            mine.len(),
            mine.iter().filter(|r| !mine.iter().any(|o| dominates(key(o), key(r)))).count()
        );
        println!(
            "| shipped | leaf | sub KiB | codec | gap KiB | cap MiB | dir | vp bytes (200) | vp ranges (200) | first paint bytes | decoded p95 of a viewport | tier0 s at 25 | refine s at 25 |"
        );
        println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
        let mut front: Vec<&&Vec<&str>> =
            mine.iter().filter(|r| r[8] == "1" || !mine.iter().any(|o| dominates(key(o), key(r)))).collect();
        front.sort_by(|a, b| key(a)[0].total_cmp(&key(b)[0]));
        for r in front {
            let dom = mine.iter().filter(|o| dominates(key(o), key(r))).count();
            let mark = if r[8] == "1" { format!("shipped ({dom} arms dominate it)") } else { String::new() };
            println!(
                "| {mark} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                r[2], r[3], r[4], r[5], r[6], r[7], r[9], r[11], r[18], r[27], r[20], r[23]
            );
        }
        println!();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("header") => println!("{HEADER}"),
        Some("arms") => arms(&a[2], &a[3], &a[4], &a[5], a.get(6).is_some_and(|t| t == "timed")),
        Some("pareto") => pareto(&a[2]),
        _ => panic!("measure header | arms ENTRY DUMP VIEWPORTS PLATFORM [timed] | pareto CSV"),
    }
}
