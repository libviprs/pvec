#![allow(missing_docs)]

use pvec_bench::layout_bench::{HEADER, Row};
use pvec_bench::shape::{LEAF_ORDER, LEAF_SUBBLOCK_BYTES};
use pvec_bench::{bounds, build_with, viewports};
use pvec_container::compress::CodecPolicy;
use pvec_container::directory::BlockKind;
use pvec_container::source::{BlockSource, MemorySource, ReadAt, ReadAtSource, Recording, SourceError};
use pvec_container::subblocks::LEAF_SUBBLOCKS_KIND;
use pvec_container::writer::WriterOptions;
use pvec_container::{BlockId, ContainerReader, ReaderConfig};
use pvec_stream::{Aabb, SpatialDirectory, StraddlerIndex, ViewportConfig, ViewportQuery};
use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

struct FileAt(fs::File);

impl ReadAt for FileAt {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> Result<usize, SourceError> {
        self.0.read_at(buf, offset).map_err(|e| SourceError::Io(e.to_string()))
    }
}

fn file_of(out: &Path, entry: &str) -> PathBuf {
    out.join(format!("{entry}.subblocks.pvec"))
}

fn reads_of<P: BlockSource, S: BlockSource>(
    plain: &ContainerReader<P>,
    r: &ContainerReader<Recording<S>>,
    window: [f64; 4],
) -> (Vec<(u64, u64)>, u64) {
    let directory: Vec<BlockId> = (0..r.entries().len())
        .filter(|i| r.entries()[*i].block_kind() == Some(BlockKind::SpatialDirectory))
        .map(|i| BlockId(i as u32))
        .collect();
    r.read_blocks(&directory).expect("the directory");
    let dir = SpatialDirectory::open(plain).expect("directory").expect("a file with leaves has a directory");
    assert!(
        StraddlerIndex::open(plain).expect("straddler index").is_none(),
        "straddler lists are not supported"
    );
    let win = Aabb::new([window[0], window[1]], [window[2], window[3]]).expect("a window");
    let scale = 1000.0 / (window[2] - window[0]).max(0.000_001);
    let plan = ViewportQuery::new(win, scale)
        .plan(&dir, plain, &ViewportConfig { prefetch_margin_px: 0.0, ..ViewportConfig::default() })
        .expect("plan");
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
    let mut payload = 0u64;
    for id in leaves {
        let table = r.subblock_table(id).expect("the table");
        for (i, part) in table.entries.iter().enumerate() {
            let (b, w) = (&part.bounds, window);
            if b.min[0] <= w[2] && b.max[0] >= w[0] && b.min[1] <= w[3] && b.max[1] >= w[1] {
                r.read_subblock(id, &table, i).expect("a sub-block");
                payload += u64::from(part.stored_length);
            }
        }
    }
    pvec_bench::read_advanced(r, &plan.advanced_chunks).expect("advanced chunks");
    (r.source().requests().iter().map(|q| (q.offset, u64::from(q.len))).collect(), payload)
}

fn merged(reads: &[(u64, u64)], gap: u64) -> (usize, u64) {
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

fn main() {
    let a: Vec<String> = std::env::args().skip(1).filter(|a| a != "--bench").collect();
    match a.first().map(String::as_str) {
        Some("header") => println!("{HEADER}"),
        Some("prepare") => {
            let (entry, out) = (a[1].as_str(), PathBuf::from(&a[2]));
            let option_env = "PVEC_BENCH_LEAF_SUBBLOCK_BYTES";
            assert!(
                std::env::var(option_env).is_ok_and(|v| v.parse::<u32>().is_ok()),
                "{option_env} names the target"
            );
            let options = WriterOptions { codecs: CodecPolicy::NONE, ..WriterOptions::default() };
            let bytes = build_with(entry, options).unwrap_or_else(|e| panic!("{e}"));
            let r = ContainerReader::open(MemorySource::new(bytes.as_slice()), ReaderConfig::default())
                .expect("opens");
            assert!(!r.leaf_subblock_blocks().is_empty(), "{entry}: the option wrote no block of kind 18");
            fs::write(file_of(&out, entry), &bytes).expect("write");
        }
        Some("shipped") => {
            let (entry, out, platform) = (a[1].as_str(), PathBuf::from(&a[2]), a[3].as_str());
            let file = file_of(&out, entry);
            let bytes = fs::read(&file).expect("the file");
            let plain = fs::read(out.join(format!("{entry}.pvec"))).expect("the file layout prepare wrote");
            let wins = viewports(entry, bounds(&plain).expect("bounds"));
            let plain_reader =
                ContainerReader::open(MemorySource::new(plain), ReaderConfig::default()).expect("opens");
            let reader = ContainerReader::open(MemorySource::new(bytes.as_slice()), ReaderConfig::default())
                .expect("opens");
            let blocks = reader.leaf_subblock_blocks().len();
            let viewport_reads = |window: [f64; 4]| -> Vec<(u64, u64)> {
                let f = fs::File::open(&file).expect("open");
                let len = f.metadata().expect("metadata").len();
                let r = ContainerReader::open(
                    Recording::new(ReadAtSource::new(FileAt(f), len)),
                    ReaderConfig::default(),
                )
                .expect("opens");
                reads_of(&plain_reader, &r, window).0
            };
            let merge = |reads: &[(u64, u64)]| -> (usize, u64) {
                let merge_gap: u64 = 64 * 1024;
                let mut v: Vec<(u64, u64)> = reads.iter().map(|&(s, n)| (s, s + n)).collect();
                v.sort_unstable();
                let mut out: Vec<(u64, u64)> = Vec::new();
                for (s, e) in v {
                    match out.last_mut() {
                        Some(l) if s <= l.1 + merge_gap => l.1 = l.1.max(e),
                        _ => out.push((s, e)),
                    }
                }
                (out.len(), out.iter().map(|r| r.1 - r.0).sum())
            };
            let mut best = f64::INFINITY;
            let (mut mid_r, mut mid_b, mut mid_n, mut all_r, mut all_b) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for pass in 0..3 {
                let started = Instant::now();
                let merged: Vec<(usize, u64)> = wins.iter().map(|w| merge(&viewport_reads(*w))).collect();
                best = best.min(started.elapsed().as_secs_f64());
                if pass == 0 {
                    for (i, (r, b)) in merged.iter().enumerate() {
                        all_r += *r as f64;
                        all_b += *b as f64;
                        if i % 4 == 2 {
                            mid_r += *r as f64;
                            mid_b += *b as f64;
                            mid_n += 1.0;
                        }
                    }
                }
            }
            let note = "measured on the real reader over a file written with the leaf_subblock_bytes option; sub-blocks read through subblock_table and read_subblock; reads at most 64 KiB apart merged; the open and the directory included";
            let row = |table: &str, param: &str, metric: &str, value: f64, note: &str| {
                let r = Row {
                    table: table.into(),
                    entry: entry.into(),
                    platform: platform.into(),
                    arm: "shipped".into(),
                    param: param.into(),
                    metric: metric.into(),
                    value: Some(value),
                    note: note.into(),
                };
                println!("{}", r.line());
            };
            row("index", "mid", "ranges_mean", mid_r / mid_n, note);
            row("index", "mid", "bytes_mean", mid_b / mid_n, note);
            row("index", "all", "ranges_total", all_r, note);
            row("index", "all", "bytes_total", all_b, note);
            row(
                "index",
                "all",
                "viewport_s_best_of_3",
                best,
                "wall time of the 200 viewports, cold reader each, page cache warm",
            );
            row("block", "", "bytes_total", all_b, note);
            row("block", "", "subblock_blocks", blocks as f64, "blocks of kind 18 in the file");
        }
        Some("sweep") => {
            let (entry, platform) = (a[1].as_str(), a[2].as_str());
            let deflate = a.get(3).is_some_and(|f| f == "deflate");
            let orders = ["id", "hilbert", "str"];
            let options = || WriterOptions {
                codecs: if deflate { CodecPolicy::default() } else { CodecPolicy::NONE },
                ..WriterOptions::default()
            };
            for (order, name) in orders.iter().enumerate() {
                LEAF_ORDER.store(order as u8, Ordering::Relaxed);
                LEAF_SUBBLOCK_BYTES.store(0, Ordering::Relaxed);
                let plain_bytes = build_with(entry, options()).unwrap_or_else(|e| panic!("{e}"));
                let wins = viewports(entry, bounds(&plain_bytes).expect("bounds"));
                let plain = ContainerReader::open(MemorySource::new(plain_bytes), ReaderConfig::default())
                    .expect("opens");
                for kib in [16u32, 32, 64, 128] {
                    LEAF_SUBBLOCK_BYTES.store(kib * 1024, Ordering::Relaxed);
                    let bytes = build_with(entry, options()).unwrap_or_else(|e| panic!("{e}"));
                    let per_window: Vec<(Vec<(u64, u64)>, u64)> = wins
                        .iter()
                        .map(|w| {
                            let r = ContainerReader::open(
                                Recording::new(MemorySource::new(bytes.as_slice())),
                                ReaderConfig::default(),
                            )
                            .expect("opens");
                            reads_of(&plain, &r, *w)
                        })
                        .collect();
                    let codec = if deflate { "deflate6" } else { "none" };
                    for gap_kib in [64u64, 128, 256] {
                        let (mut mid_r, mut mid_b, mut mid_n, mut all_r, mut all_b) =
                            (0.0, 0.0, 0.0, 0.0, 0.0);
                        for (i, (reads, _)) in per_window.iter().enumerate() {
                            let (nr, nb) = merged(reads, gap_kib * 1024);
                            all_r += nr as f64;
                            all_b += nb as f64;
                            if i % 4 == 2 {
                                mid_r += nr as f64;
                                mid_b += nb as f64;
                                mid_n += 1.0;
                            }
                        }
                        let param = format!("{codec}-sub{kib}-gap{gap_kib}");
                        let note = "count-only: exact bytes and ranges on the real reader";
                        for (m, v, t) in [
                            ("ranges_mean", mid_r / mid_n, "mid"),
                            ("bytes_mean", mid_b / mid_n, "mid"),
                            ("ranges_total", all_r, "all"),
                            ("bytes_total", all_b, "all"),
                        ] {
                            let row = Row {
                                table: "sweep".into(),
                                entry: entry.into(),
                                platform: platform.into(),
                                arm: format!("pack-{name}"),
                                param: format!("{param}-{t}"),
                                metric: m.into(),
                                value: Some(v),
                                note: note.into(),
                            };
                            println!("{}", row.line());
                        }
                    }
                    let payload: u64 = per_window.iter().map(|p| p.1).sum();
                    let raw: u64 = per_window.iter().map(|p| p.0.iter().map(|q| q.1).sum::<u64>()).sum();
                    for (m, v) in [("payload_bytes_total", payload), ("other_bytes_total", raw - payload)] {
                        let row = Row {
                            table: "reconcile".into(),
                            entry: entry.into(),
                            platform: platform.into(),
                            arm: format!("pack-{name}"),
                            param: format!("{}-sub{kib}", if deflate { "deflate6" } else { "none" }),
                            metric: m.into(),
                            value: Some(v as f64),
                            note: "sub-block stored bytes read, against every other byte read (tables, whole blocks, advanced chunks, directory), before merging".into(),
                        };
                        println!("{}", row.line());
                    }
                }
            }
            LEAF_ORDER.store(0, Ordering::Relaxed);
            LEAF_SUBBLOCK_BYTES.store(0, Ordering::Relaxed);
        }
        _ => eprintln!(
            "usage: rejudge prepare ENTRY OUT | shipped ENTRY OUT PLATFORM | sweep ENTRY PLATFORM [deflate] | header"
        ),
    }
}
