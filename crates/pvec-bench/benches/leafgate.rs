#![allow(missing_docs)]

use pvec_bench::dump::dump;
use pvec_bench::shape::from_artifact;
use pvec_bench::{bounds, build_with, read_advanced, viewports};
use pvec_container::compress::CodecPolicy;
use pvec_container::directory::BlockKind;
use pvec_container::source::{MemorySource, ReadAt, ReadAtSource, Recording, SourceError};
use pvec_container::subblocks::LEAF_SUBBLOCKS_KIND;
use pvec_container::writer::WriterOptions;
use pvec_container::{BlockId, ContainerReader, ReaderConfig};
use pvec_stream::{Aabb, SpatialDirectory, StraddlerIndex, ViewportConfig, ViewportQuery};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

struct FileAt(fs::File);

impl ReadAt for FileAt {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> Result<usize, SourceError> {
        self.0.read_at(buf, offset).map_err(|e| SourceError::Io(e.to_string()))
    }
}

fn file_of(out: &Path, entry: &str, layout: &str) -> PathBuf {
    match layout {
        "plain" => out.join(format!("{entry}.pvec")),
        sb => out.join(format!("{entry}.{sb}.pvec")),
    }
}

fn reads_cmd(entry: &str, out: &Path, platform: &str, layout: &str) {
    const GAPS_KIB: [u64; 3] = [64, 128, 256];
    fn merge(reads: &[(u64, u64)], gap: u64) -> (usize, u64) {
        let mut v: Vec<(u64, u64)> = reads.iter().map(|&(s, n)| (s, s + n)).collect();
        v.sort_unstable();
        let mut out: Vec<(u64, u64)> = Vec::new();
        for (s, e) in v {
            match out.last_mut() {
                Some(l) if s <= l.1 + gap => l.1 = l.1.max(e),
                _ => out.push((s, e)),
            }
        }
        (out.len(), out.iter().map(|r| r.1 - r.0).sum())
    }

    fn class_of(spans: &[(u64, u64, String)], offset: u64) -> String {
        let at = spans.partition_point(|s| s.0 <= offset);
        match at.checked_sub(1).map(|i| &spans[i]) {
            Some((start, end, name)) if offset < *end => {
                if name == "subblocks" {
                    if offset == *start { "table".into() } else { "subblock".into() }
                } else {
                    name.clone()
                }
            }
            _ => "open".into(),
        }
    }

    fn spans_of<S: pvec_container::source::BlockSource>(r: &ContainerReader<S>) -> Vec<(u64, u64, String)> {
        let mut v: Vec<(u64, u64, String)> = r
            .entries()
            .iter()
            .map(|e| {
                let name = if e.kind == LEAF_SUBBLOCKS_KIND {
                    "subblocks".to_string()
                } else {
                    match e.block_kind() {
                        Some(k) => format!("{k:?}").to_lowercase(),
                        None => format!("kind{}", e.kind),
                    }
                };
                (e.offset, e.offset + u64::from(e.stored_length), name)
            })
            .collect();
        v.sort_unstable();
        v
    }

    fn viewport_reads(
        plain: &ContainerReader<MemorySource<Vec<u8>>>,
        file: &Path,
        sub: bool,
        window: [f64; 4],
    ) -> Vec<(u64, u64)> {
        let f = fs::File::open(file).expect("open");
        let len = f.metadata().expect("metadata").len();
        let r =
            ContainerReader::open(Recording::new(ReadAtSource::new(FileAt(f), len)), ReaderConfig::default())
                .expect("opens");
        let win = Aabb::new([window[0], window[1]], [window[2], window[3]]).expect("a window");
        let scale = 1000.0 / (window[2] - window[0]).max(0.000_001);
        let config = ViewportConfig { prefetch_margin_px: 0.0, ..ViewportConfig::default() };
        if !sub {
            let dir = SpatialDirectory::open(&r).expect("directory").expect("a directory");
            let long = StraddlerIndex::open(&r).expect("straddler index");
            let plan = ViewportQuery::new(win, scale).plan(&dir, &r, &config).expect("plan");
            let mut ids = plan.block_ids();
            if let Some(ix) = &long {
                let mut payload: Vec<BlockId> =
                    ix.query(&r, &win).expect("straddlers").iter().map(|h| h.payload.block_id).collect();
                payload.sort();
                payload.dedup();
                ids.extend(payload);
            }
            r.read_blocks(&ids).expect("blocks");
            read_advanced(&r, &plan.advanced_chunks).expect("advanced chunks");
        } else {
            let directory: Vec<BlockId> = (0..r.entries().len())
                .filter(|i| r.entries()[*i].block_kind() == Some(BlockKind::SpatialDirectory))
                .map(|i| BlockId(i as u32))
                .collect();
            r.read_blocks(&directory).expect("the directory");
            let dir = SpatialDirectory::open(plain).expect("directory").expect("a directory");
            let plan = ViewportQuery::new(win, scale).plan(&dir, plain, &config).expect("plan");
            let in_file = |kind: u16, subtype: u16, cell: u32| {
                r.entries()
                    .iter()
                    .position(|e| e.kind == kind && e.subtype == subtype && e.cell == cell)
                    .map(|i| BlockId(i as u32))
                    .unwrap_or_else(|| panic!("no block of kind {kind} subtype {subtype} cell {cell}"))
            };
            let mut whole = Vec::new();
            let mut leaves = Vec::new();
            for id in plan.block_ids() {
                let e = plain.entries()[id.0 as usize];
                if e.block_kind() == Some(BlockKind::Hot) {
                    leaves.push(in_file(LEAF_SUBBLOCKS_KIND, e.subtype, e.cell));
                } else {
                    whole.push(in_file(e.kind, e.subtype, e.cell));
                }
            }
            r.read_blocks(&whole).expect("blocks");
            for id in leaves {
                let table = r.subblock_table(id).expect("the table");
                for (i, part) in table.entries.iter().enumerate() {
                    let (b, w) = (&part.bounds, window);
                    if b.min[0] <= w[2] && b.max[0] >= w[0] && b.min[1] <= w[3] && b.max[1] >= w[1] {
                        r.read_subblock(id, &table, i).expect("a sub-block");
                    }
                }
            }
            read_advanced(&r, &plan.advanced_chunks).expect("advanced chunks");
        }
        r.source().requests().iter().map(|q| (q.offset, u64::from(q.len))).collect()
    }

    let plain_bytes = fs::read(file_of(out, entry, "plain")).expect("plain");
    let wins = viewports(entry, bounds(&plain_bytes).expect("bounds"));
    let plain =
        ContainerReader::open(MemorySource::new(plain_bytes), ReaderConfig::default()).expect("opens");
    let file = file_of(out, entry, layout);
    let sub = layout != "plain";
    let spans = {
        let bytes = fs::read(&file).expect("file");
        let r = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).expect("opens");
        spans_of(&r)
    };
    let all: Vec<Vec<(u64, u64)>> = wins.iter().map(|w| viewport_reads(&plain, &file, sub, *w)).collect();
    let mut classes: BTreeMap<(String, bool), (u64, u64)> = BTreeMap::new();
    let mut other: Vec<Vec<(u64, u64)>> = Vec::new();
    for (i, reads) in all.iter().enumerate() {
        let mut rest = Vec::new();
        for &(s, n) in reads {
            let c = class_of(&spans, s);
            for scope in [false, true] {
                if scope && i % 4 != 2 {
                    continue;
                }
                let e = classes.entry((c.clone(), scope)).or_default();
                e.0 += 1;
                e.1 += n;
            }
            if c != "table" && c != "subblock" && c != "hot" {
                rest.push((s, n));
            }
        }
        other.push(rest);
    }
    for ((class, mid), (n, bytes)) in &classes {
        let scope = if *mid { "mid" } else { "all" };
        println!("{entry},{platform},{layout},{class},{scope},{n},{bytes}");
    }
    let region_names = ["hot", "subblocks"];
    let region = spans
        .iter()
        .filter(|s| region_names.contains(&s.2.as_str()))
        .fold((u64::MAX, 0u64), |a, s| (a.0.min(s.0), a.1.max(s.1)));
    let mut other_rows = format!("vp,offset,len\nregion,{},{}\n", region.0, region.1);
    for (i, rest) in other.iter().enumerate() {
        for (s, n) in rest {
            other_rows.push_str(&format!("{i},{s},{n}\n"));
        }
    }
    for gap in GAPS_KIB {
        let (mut mid_r, mut mid_b, mut mid_n, mut all_r, mut all_b) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, reads) in all.iter().enumerate() {
            let (r, b) = merge(reads, gap * 1024);
            all_r += r as f64;
            all_b += b as f64;
            if i % 4 == 2 {
                mid_r += r as f64;
                mid_b += b as f64;
                mid_n += 1.0;
            }
        }
        println!("{entry},{platform},{layout},{gap},mid,{},{}", mid_r / mid_n, mid_b / mid_n);
        println!("{entry},{platform},{layout},{gap},all,{all_r},{all_b}");
    }
    fs::write(out.join(format!("{entry}.{layout}.other.csv")), other_rows).expect("other rows");
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).filter(|a| a != "--bench").collect();
    match a.first().map(String::as_str) {
        Some("header") => {
            println!("entry,platform,layout,gap_kib,scope,ranges,bytes");
            println!("entry,platform,layout,class,scope,requests,bytes");
        }
        Some("prepare") => {
            let (entry, out) = (a[1].as_str(), PathBuf::from(&a[2]));
            let options = WriterOptions { codecs: CodecPolicy::NONE, ..WriterOptions::default() };
            let raw = build_with(entry, options).unwrap_or_else(|e| panic!("{e}"));
            fs::write(file_of(&out, entry, "plain"), &raw).expect("write plain");
            let shapes = from_artifact(&raw).expect("shapes");
            fs::write(out.join(format!("{entry}.shapes")), dump(&shapes, bounds(&raw).expect("bounds")))
                .expect("write dump");
        }
        Some("write") => {
            let (entry, out, kib) = (a[1].as_str(), PathBuf::from(&a[2]), a[3].as_str());
            let env = "PVEC_BENCH_LEAF_SUBBLOCK_BYTES";
            let want = format!("{}", kib.parse::<u32>().expect("kib") * 1024);
            assert_eq!(std::env::var(env).ok().as_deref(), Some(want.as_str()), "{env} must be {want}");
            let options = WriterOptions { codecs: CodecPolicy::NONE, ..WriterOptions::default() };
            let bytes = build_with(entry, options).unwrap_or_else(|e| panic!("{e}"));
            let r = ContainerReader::open(MemorySource::new(bytes.as_slice()), ReaderConfig::default())
                .expect("opens");
            assert!(!r.leaf_subblock_blocks().is_empty(), "{entry}: no block of kind 18");
            fs::write(file_of(&out, entry, &format!("sb{kib}")), &bytes).expect("write");
        }
        Some("blocks") => {
            let (entry, out) = (a[1].as_str(), PathBuf::from(&a[2]));
            let layout = a.get(3).map_or("plain", String::as_str);
            let bytes = fs::read(file_of(&out, entry, layout)).expect("the file");
            let r = ContainerReader::open(MemorySource::new(bytes.as_slice()), ReaderConfig::default())
                .expect("opens");
            println!("entry,cell,subtype,count,stored_length,offset,min_x,min_y,max_x,max_y");
            for e in r
                .entries()
                .iter()
                .filter(|e| e.block_kind() == Some(BlockKind::Hot) || e.kind == LEAF_SUBBLOCKS_KIND)
            {
                let b = e.bounds.map_or([0.0; 4], |b| [b.min[0], b.min[1], b.max[0], b.max[1]]);
                println!(
                    "{entry},{},{},{},{},{},{},{},{},{}",
                    e.cell, e.subtype, e.count, e.stored_length, e.offset, b[0], b[1], b[2], b[3]
                );
            }
        }
        Some("reads") => reads_cmd(&a[1], &PathBuf::from(&a[2]), &a[3], &a[4]),
        _ => eprintln!(
            "usage: leafgate header | prepare ENTRY OUT | write ENTRY OUT KIB | blocks ENTRY OUT [LAYOUT] | reads ENTRY OUT PLATFORM LAYOUT"
        ),
    }
}
