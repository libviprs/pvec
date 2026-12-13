#![allow(missing_docs)]

use pvec_bench::layout_bench::{HEADER, Row, parse_rows};
use pvec_bench::shape::{self, Shape};
use pvec_bench::{Spec, viewports};
use pvec_container::compress::{Codec, compress};
use pvec_container::identity::{IDS_PER_PAGE, IdentityTable, Keyed, Previous, carry};
use pvec_container::writer::WriterOptions;
use pvec_entity::EntityId;
use std::fs;
use std::path::PathBuf;

const COMMITTED: &str = "../../docs/bench/identity-counts.csv";
const PAGE_ENTRIES: [&str; 6] = [
    "architectural-1e5",
    "mep-1e5",
    "industrial-1e5",
    "spline-heavy-1e5",
    "architectural-1e6",
    "spline-heavy-1e6",
];
const CHAINS: [(&str, usize); 3] = [("two-revisions", 1), ("revision-chain", 1), ("revision-chain", 2)];
const SIDES: [(&str, f64); 4] =
    [("side_0.5", 0.5), ("side_0.25", 0.25), ("side_0.125", 0.125), ("side_0.03125", 0.03125)];
const THRESHOLD: f64 = 0.25;

fn row(table: &str, entry: &str, arm: &str, param: &str, metric: &str, value: f64, note: &str) -> String {
    Row {
        table: table.into(),
        entry: entry.into(),
        platform: "count".into(),
        arm: arm.into(),
        param: param.into(),
        metric: metric.into(),
        value: Some(value),
        note: note.into(),
    }
    .line()
}

fn leb(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn zigzag(d: i64) -> u64 {
    ((d << 1) ^ (d >> 63)) as u64
}

fn digest(s: &Shape) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.capability().bytes().chain(s.bounds().iter().flat_map(|v| v.to_bits().to_le_bytes())) {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn pages(t: &IdentityTable) -> Vec<(Vec<u64>, Vec<u32>)> {
    let n = t.len() as u32;
    (0..n.div_ceil(IDS_PER_PAGE))
        .map(|p| {
            let range = p * IDS_PER_PAGE..((p + 1) * IDS_PER_PAGE).min(n);
            let ids = range.clone().map(|i| t.stable_id(EntityId::new(i).unwrap()).unwrap().get()).collect();
            let at = range.map(|i| t.changed_at(EntityId::new(i).unwrap()).unwrap()).collect();
            (ids, at)
        })
        .collect()
}

fn raw(ids: &[u64], at: &[u32]) -> Vec<u8> {
    let mut b: Vec<u8> = ids.iter().flat_map(|i| i.to_le_bytes()).collect();
    b.extend(at.iter().flat_map(|c| c.to_le_bytes()));
    b
}

fn runs(values: impl Iterator<Item = u64>, out: &mut Vec<u8>) {
    let mut prev = 0u64;
    let mut run: Option<(i64, u64)> = None;
    for v in values {
        let d = v.wrapping_sub(prev) as i64;
        prev = v;
        run = match run {
            Some((rd, n)) if rd == d => Some((rd, n + 1)),
            Some((rd, n)) => {
                leb(zigzag(rd), out);
                leb(n, out);
                Some((d, 1))
            }
            None => Some((d, 1)),
        };
    }
    if let Some((rd, n)) = run {
        leb(zigzag(rd), out);
        leb(n, out);
    }
}

fn delta(ids: &[u64], at: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    runs(ids.iter().copied(), &mut b);
    runs(at.iter().map(|c| u64::from(*c)), &mut b);
    b
}

fn byte_rows() -> Vec<String> {
    let mut out = Vec::new();
    for (name, last) in CHAINS {
        let spec = Spec::named(name).unwrap();
        let revisions = spec.revisions().unwrap();
        let label = format!("{name}@r{last}");
        let mut previous: Option<(IdentityTable, Vec<u8>)> = None;
        for (i, r) in revisions.iter().enumerate().take(last + 1) {
            let keys: Vec<[u8; 8]> = r.keys.iter().map(|k| k.to_le_bytes()).collect();
            let entities: Vec<Keyed<'_>> =
                keys.iter().zip(&r.shapes).map(|(k, s)| Keyed { key: k, digest: digest(s) }).collect();
            let carried = match &previous {
                None => carry(5, name.as_bytes(), None, &entities),
                Some((t, m)) => carry(
                    5,
                    b"",
                    Some(Previous { header: &t.header, artifact_digest: [i as u8; 32], map: m }),
                    &entities,
                ),
            }
            .unwrap();
            if i == last {
                let n = carried.0.len() as f64;
                let (mut codec0, mut deflate, mut delta_only, mut delta_deflate) =
                    (0usize, 0usize, 0usize, 0usize);
                for (ids, at) in pages(&carried.0) {
                    let r = raw(&ids, &at);
                    let d = delta(&ids, &at);
                    codec0 += r.len();
                    deflate += compress(Codec::Deflate, &r).len().min(r.len());
                    delta_only += d.len();
                    delta_deflate += compress(Codec::Deflate, &d).len().min(d.len());
                }
                let artifact = spec.revision_artifact(i, r, WriterOptions::default()).unwrap().len() as f64;
                let note = "id pages of this revision as stored; ids and changed_at of the carried table";
                for (arm, bytes) in [
                    ("codec0", codec0),
                    ("deflate", deflate),
                    ("delta", delta_only),
                    ("delta_deflate", delta_deflate),
                ] {
                    out.push(row(
                        "identity",
                        &label,
                        arm,
                        "",
                        "page_bytes_per_entity",
                        bytes as f64 / n,
                        note,
                    ));
                    out.push(row(
                        "identity",
                        &label,
                        arm,
                        "",
                        "share_of_artifact",
                        bytes as f64 / artifact,
                        note,
                    ));
                }
                out.push(row("identity", &label, "", "", "entities", n, ""));
                out.push(row(
                    "identity",
                    &label,
                    "",
                    "",
                    "artifact_bytes_per_entity",
                    artifact / n,
                    "the writer defaults, identity off",
                ));
                let retained = carried.0.len()
                    - (0..carried.0.len() as u32)
                        .filter(|e| carried.0.changed_at(EntityId::new(*e).unwrap()) == Some(i as u32))
                        .count();
                out.push(row(
                    "identity",
                    &label,
                    "",
                    "",
                    "unchanged_since_first_share",
                    retained as f64 / n,
                    "entities whose changed_at is older than this revision",
                ));
            }
            previous = Some(carried);
        }
    }
    out
}

fn hilbert(mut x: u32, mut y: u32) -> u64 {
    let n = 1u32 << 16;
    let mut d = 0u64;
    let mut s = n / 2;
    while s > 0 {
        let rx = u32::from(x & s > 0);
        let ry = u32::from(y & s > 0);
        d += u64::from(s) * u64::from(s) * u64::from((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                x = n - 1 - x;
                y = n - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    d
}

fn hilbert_ranks(boxes: &[[f64; 4]], all: [f64; 4]) -> Vec<u32> {
    let (w, h) = ((all[2] - all[0]).max(0.000000001), (all[3] - all[1]).max(0.000000001));
    let cell = |v: f64, lo: f64, span: f64| (((v - lo) / span) * 65535.0).clamp(0.0, 65535.0) as u32;
    let mut keyed: Vec<(u64, u32)> = boxes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            (hilbert(cell(cx, all[0], w), cell(cy, all[1], h)), i as u32)
        })
        .collect();
    keyed.sort_unstable();
    let mut rank = vec![0u32; boxes.len()];
    for (r, (_, i)) in keyed.iter().enumerate() {
        rank[*i as usize] = r as u32;
    }
    rank
}

fn page_rows(entry: &str) -> Vec<String> {
    let shapes = Spec::named(entry).unwrap().shapes();
    let boxes: Vec<[f64; 4]> = shapes.iter().map(Shape::bounds).collect();
    let all = shape::summarise(&shapes).1;
    let wins = viewports(entry, all);
    let n = boxes.len();
    let total = n.div_ceil(IDS_PER_PAGE as usize);
    let ranks = hilbert_ranks(&boxes, all);
    let mut out = vec![row("identity", entry, "", "", "id_pages", total as f64, "one page per 32768 ids")];
    for (arm, order) in [("entity_order", None), ("hilbert_order", Some(&ranks))] {
        let mut by_side: Vec<Vec<(f64, f64)>> = vec![Vec::new(); SIDES.len()];
        let mut whole = (0.0, 0.0);
        for (v, w) in wins.iter().enumerate() {
            let mut seen = vec![false; total];
            let mut hit = 0usize;
            for (i, b) in boxes.iter().enumerate() {
                if b[0] <= w[2] && b[2] >= w[0] && b[1] <= w[3] && b[3] >= w[1] {
                    hit += 1;
                    let id = order.map_or(i, |r| r[i] as usize);
                    seen[id / IDS_PER_PAGE as usize] = true;
                }
            }
            let touched = seen.iter().filter(|s| **s).count() as f64;
            if v == 0 {
                whole = (touched, hit as f64);
            } else {
                by_side[v % SIDES.len()].push((touched, hit as f64));
            }
        }
        out.push(row(
            "identity",
            entry,
            arm,
            "whole",
            "pages_touched",
            whole.0,
            "the cold open, the whole drawing selected",
        ));
        let mut every = Vec::new();
        for (k, (label, _)) in SIDES.iter().enumerate() {
            let s = &by_side[k];
            let len = s.len() as f64;
            let mean = s.iter().map(|x| x.0).sum::<f64>() / len;
            let max = s.iter().map(|x| x.0).fold(0.0, f64::max);
            let ents = s.iter().map(|x| x.1).sum::<f64>() / len;
            let note = "entities whose bounds meet the box; a page is touched when any of them is on it";
            out.push(row("identity", entry, arm, label, "viewports", len, note));
            out.push(row("identity", entry, arm, label, "entities_selected_mean", ents, note));
            out.push(row("identity", entry, arm, label, "pages_touched_mean", mean, note));
            out.push(row("identity", entry, arm, label, "pages_touched_max", max, note));
            out.push(row("identity", entry, arm, label, "pages_fraction_mean", mean / total as f64, note));
            out.push(row(
                "identity",
                entry,
                arm,
                label,
                "over_25_percent",
                f64::from(mean / total as f64 > THRESHOLD),
                "1 when the mean fraction of the id pages touched is above 0.25",
            ));
            every.extend(s.iter().map(|x| x.0));
        }
        let mean = every.iter().sum::<f64>() / every.len() as f64;
        out.push(row(
            "identity",
            entry,
            arm,
            "all_boxes",
            "pages_fraction_mean",
            mean / total as f64,
            "mean over the 199 box selects of the recorded script",
        ));
        out.push(row(
            "identity",
            entry,
            arm,
            "all_boxes",
            "over_25_percent",
            f64::from(mean / total as f64 > THRESHOLD),
            "1 when the mean fraction of the id pages touched is above 0.25",
        ));
    }
    out
}

fn all_rows() -> String {
    let mut lines = vec![HEADER.to_string()];
    lines.extend(byte_rows());
    for e in PAGE_ENTRIES {
        lines.extend(page_rows(e));
    }
    lines.join("\n") + "\n"
}

fn committed() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(COMMITTED)
}

#[test]
fn the_identity_cost_rows_are_the_counted_rows_of_the_committed_corpora() {
    let fresh = all_rows();
    let rows = parse_rows(&fresh).expect("the rows parse");
    for e in PAGE_ENTRIES {
        let m = |arm: &str, metric: &str, param: &str| {
            rows.iter()
                .find(|r| r.entry == e && r.arm == arm && r.metric == metric && r.param == param)
                .and_then(|r| r.value)
                .unwrap_or_else(|| panic!("{e}: no {arm}/{param}/{metric}"))
        };
        let pages =
            rows.iter().find(|r| r.entry == e && r.metric == "id_pages").and_then(|r| r.value).unwrap();
        assert!(pages >= 1.0, "{e}");
        for arm in ["entity_order", "hilbert_order"] {
            let f = m(arm, "pages_fraction_mean", "all_boxes");
            assert!((0.0..=1.0).contains(&f), "{e}/{arm}: {f}");
            assert!(m(arm, "pages_touched_mean", "side_0.25") >= 1.0, "{e}/{arm}");
        }
    }
    for (name, last) in CHAINS {
        let label = format!("{name}@r{last}");
        let b = |arm: &str| {
            rows.iter()
                .find(|r| r.entry == label && r.arm == arm && r.metric == "page_bytes_per_entity")
                .and_then(|r| r.value)
                .unwrap()
        };
        assert!((b("codec0") - 12.0).abs() < 0.000000001, "{label}: codec 0 is 12 bytes an entity");
        assert!(b("deflate") <= b("codec0") && b("delta_deflate") <= b("delta"), "{label}");
        assert!(
            b("delta") < 1.0,
            "{label}: page encoding 1 with runs is under a byte an entity, got {}",
            b("delta")
        );
    }
    if std::env::var_os("PVEC_WRITE_IDENTITY_COUNTS").is_some() {
        fs::write(committed(), &fresh).expect("write the rows");
    }
    let on_disk = fs::read_to_string(committed()).expect("docs/bench/identity-counts.csv is committed");
    assert_eq!(on_disk, fresh, "the committed rows are the counted rows");
}
