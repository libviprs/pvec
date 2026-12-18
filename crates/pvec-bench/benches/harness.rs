#![allow(missing_docs)]

use pvec_bench::harness::{
    LoadRun, PIN_COLUMNS, Pins, aa_rules, export, fixture_digest, pin_csv, strip_pins,
};
use pvec_bench::layout_bench::{HEADER, Row};
use pvec_bench::{bounds, viewports};
use pvec_container::directory::BlockKind;
use pvec_container::source::{BlockSource, ReadAt, ReadAtSource, SourceError};
use pvec_container::{BlockId, ContainerReader, ReaderConfig};
use pvec_stream::{Aabb, SpatialDirectory, StraddlerIndex, ViewportConfig, ViewportQuery};
use std::fs;
use std::hint::black_box;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

struct FileAt(fs::File);

impl ReadAt for FileAt {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> Result<usize, SourceError> {
        self.0.read_at(buf, offset).map_err(|e| SourceError::Io(e.to_string()))
    }
}

struct Out<'a> {
    entry: &'a str,
    platform: &'a str,
}

impl Out<'_> {
    fn row(&self, table: &str, arm: &str, param: &str, metric: &str, value: f64, note: &str) {
        let r = Row {
            table: table.into(),
            entry: self.entry.into(),
            platform: self.platform.into(),
            arm: arm.into(),
            param: param.into(),
            metric: metric.into(),
            value: Some(value),
            note: note.into(),
        };
        println!("{}", r.line());
    }
}

fn artifact(dir: &Path, entry: &str) -> PathBuf {
    let file = dir.join(format!("{entry}.pvec"));
    if !file.exists() {
        fs::write(&file, pvec_bench::build(entry).unwrap_or_else(|e| panic!("{e}")))
            .expect("write the entry");
    }
    file
}

fn viewport<S: BlockSource>(r: &ContainerReader<S>, window: [f64; 4]) {
    let dir = SpatialDirectory::open(r).expect("directory");
    let long = StraddlerIndex::open(r).expect("straddler index");
    let (ids, chunks): (Vec<BlockId>, Vec<usize>) = match &dir {
        Some(dir) => {
            let win = Aabb::new([window[0], window[1]], [window[2], window[3]]).expect("a window");
            let scale = 1000.0 / (window[2] - window[0]).max(0.000_001);
            let plan = ViewportQuery::new(win, scale)
                .plan(dir, r, &ViewportConfig { prefetch_margin_px: 0.0, ..ViewportConfig::default() })
                .expect("plan");
            let mut ids = plan.block_ids();
            if let Some(ix) = &long {
                let mut payload: Vec<BlockId> =
                    ix.query(r, &win).expect("straddlers").iter().map(|h| h.payload.block_id).collect();
                payload.sort();
                payload.dedup();
                ids.extend(payload);
            }
            (ids, plan.advanced_chunks)
        }
        None => (
            r.entries()
                .iter()
                .enumerate()
                .filter(|(_, e)| e.block_kind() == Some(BlockKind::Hot))
                .map(|(i, _)| BlockId(i as u32))
                .collect(),
            (0..r.advanced_chunk_count().expect("chunks")).collect(),
        ),
    };
    let blocks = r.read_blocks(&ids).expect("blocks");
    black_box(blocks.len());
    black_box(pvec_bench::read_advanced(r, &chunks).expect("advanced chunks"));
}

fn memory(entry: &str, dir: &Path, platform: &str) {
    let o = Out { entry, platform };
    let file = artifact(dir, entry);
    let wins = viewports(entry, bounds(&fs::read(&file).expect("the file")).expect("bounds"));
    let f = fs::File::open(&file).expect("open");
    let len = f.metadata().expect("metadata").len();
    let r = ContainerReader::open(ReadAtSource::new(FileAt(f), len), ReaderConfig::default()).expect("opens");
    for w in &wins {
        viewport(&r, *w);
    }
    let note = "side by side, never summed: the accountant counts what the reader reserved, the cgroup what the container held";
    o.row("memory", "accountant", "", "peak_bytes", r.accountant().peak() as f64, note);
    let s = r.stats();
    for (metric, v) in [
        ("requests", s.requests),
        ("bytes_asked", s.bytes),
        ("cache_hits", s.cache_hits),
        ("cache_misses", s.cache_misses),
        ("evictions", s.evictions),
        ("stored_bytes", s.stored_bytes),
        ("decoded_bytes", s.decoded_bytes),
        ("copied_source", s.copied_source),
        ("copied_decode", s.copied_decode),
        ("buffers", s.buffers),
        ("recycled", s.recycled),
    ] {
        o.row(
            "memory",
            "reader-stats",
            "",
            metric,
            v as f64,
            "the reader's own counters over the 200 viewports on one warm reader",
        );
    }
    let cgroup = ["/sys/fs/cgroup/memory.peak", "/sys/fs/cgroup/memory/memory.max_usage_in_bytes"]
        .iter()
        .find_map(|p| fs::read_to_string(p).ok().and_then(|t| t.trim().parse::<u64>().ok()));
    match cgroup {
        Some(p) => o.row("memory", "cgroup", "", "peak_bytes", p as f64, note),
        None => eprintln!("no cgroup peak file in this container"),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).filter(|a| a != "--bench").collect();
    let read = |i: usize| fs::read_to_string(&a[i]).unwrap_or_else(|e| panic!("{}: {e}", a[i]));
    match a.first().map(String::as_str) {
        Some("header") => println!("{HEADER}"),
        Some("pin") => print!(
            "{}",
            pin_csv(&read(1), &Pins::from_env().unwrap_or_else(|e| panic!("{e}")))
                .unwrap_or_else(|e| panic!("{e}"))
        ),
        Some("strip") => print!("{}", strip_pins(&read(1))),
        Some("export") => {
            let load = LoadRun::parse(&read(2)).unwrap_or_else(|e| panic!("{e}"));
            let get = |k: &str| std::env::var(format!("PVEC_EXPORT_{}", k.to_uppercase())).ok();
            let (doc, unfilled) =
                export(&read(1), &load, get, fixture_digest).unwrap_or_else(|e| panic!("{e}"));
            println!("{}", doc.render());
            if !unfilled.is_empty() {
                eprintln!("fields the rows never had: {}", unfilled.join(", "));
            }
        }
        Some("aa-rules") => {
            let texts: Vec<String> = (1..a.len()).map(read).collect();
            let pairs: Vec<(&str, &str)> = texts.chunks(2).map(|p| (p[0].as_str(), p[1].as_str())).collect();
            print!("{}", aa_rules(&pairs).unwrap_or_else(|e| panic!("{e}")));
        }
        Some("memory") => memory(&a[1], Path::new(&a[2]), &a[3]),
        Some("prefetch") => {
            let file = artifact(Path::new(&a[2]), &a[1]);
            let wins = viewports(&a[1], bounds(&fs::read(&file).expect("the file")).expect("bounds"));
            let f = fs::File::open(&file).expect("open");
            let len = f.metadata().expect("metadata").len();
            let r = ContainerReader::open(ReadAtSource::new(FileAt(f), len), ReaderConfig::default())
                .expect("opens");
            for row in
                pvec_bench::prefetch_bench::rows(&a[1], &a[3], &r, &wins).unwrap_or_else(|e| panic!("{e}"))
            {
                println!("{}", row.line());
            }
        }
        _ => eprintln!(
            "usage: harness pin|strip CSV | export CSV LOAD | aa-rules A B | memory|prefetch ENTRY OUT PLATFORM | header ({} pin columns)",
            PIN_COLUMNS.len()
        ),
    }
}
