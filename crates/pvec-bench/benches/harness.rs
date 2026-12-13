//! The rules of the baseline, as commands (issue E1.4, pvec#334).
//!
//! ```text
//! harness pin CSV              print CSV with the pin columns (PVEC_PIN_COMMIT, ..._CPU) appended to every row
//! harness strip CSV            print CSV without them, for the parsers of the older report tests
//! harness aa-rules A B [A B..] print the [spread] table of docs/bench/rules.toml from pairs of runs of one commit
//! harness mmap ENTRY OUT PLATFORM   MmapSource against ReadAtSource on the viewport workload, cold and warm
//! harness memory ENTRY OUT PLATFORM the accountant peak, the reader counters and the cgroup peak, side by side
//! harness prefetch ENTRY OUT PLATFORM the prefetch margin sweep (#372), a model over the planner, no timing
//! harness header               the CSV header of the rows above
//! ```
//!
//! Rows are tidy (`table,entry,platform,arm,param,metric,value,note`), one number per row, on stdout. A timing is
//! taken [`WARMUPS`] + [`RUNS`] times and written as a median with its p95, p99 and spread.

use pvec_bench::harness::{PIN_COLUMNS, Pins, aa_rules, measure, pin_csv, strip_pins};
use pvec_bench::layout_bench::{HEADER, Row};
use pvec_bench::{bounds, viewports};
use pvec_container::directory::BlockKind;
use pvec_container::source::{BlockSource, ReadAt, ReadAtSource, SourceError};
use pvec_container::{BlockId, ContainerReader, ReaderConfig};
use pvec_mmap::MmapSource;
use pvec_stream::{Aabb, SpatialDirectory, StraddlerIndex, ViewportConfig, ViewportQuery};
use std::fs;
use std::hint::black_box;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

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

/// One recorded viewport over `r`: the plan, the blocks, the straddler payloads and the advanced chunks.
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

/// The script over fresh readers (cold) or over `warm`, which has run it once already.
fn script<S: BlockSource>(
    open: &dyn Fn() -> ContainerReader<S>,
    warm: Option<&ContainerReader<S>>,
    wins: &[[f64; 4]],
) -> f64 {
    let t = Instant::now();
    for w in wins {
        match warm {
            Some(r) => viewport(r, *w),
            None => viewport(&open(), *w),
        }
    }
    t.elapsed().as_secs_f64()
}

fn arm<S: BlockSource>(
    o: &Out,
    name: &str,
    open: &dyn Fn() -> ContainerReader<S>,
    wins: &[[f64; 4]],
) -> [f64; 2] {
    let mut medians = [0.0; 2];
    for (i, state) in ["cold", "warm"].into_iter().enumerate() {
        let reader = open();
        let warm = (state == "warm").then(|| {
            script(open, Some(&reader), wins);
            &reader
        });
        let s = measure(|| script(open, warm, wins));
        let note = format!(
            "{} viewports a run, {} of the reader; the same script on both sources",
            wins.len(),
            state
        );
        for (metric, v) in s.metrics("script_s") {
            o.row("mmap", name, state, &metric, v, &note);
        }
        medians[i] = s.median;
    }
    medians
}

fn mmap(entry: &str, dir: &Path, platform: &str) {
    let o = Out { entry, platform };
    let file = artifact(dir, entry);
    let wins = viewports(entry, bounds(&fs::read(&file).expect("the file")).expect("bounds"));
    let cfg = || ReaderConfig::default();
    let positional = || {
        let f = fs::File::open(&file).expect("open");
        let len = f.metadata().expect("metadata").len();
        ContainerReader::open(ReadAtSource::new(FileAt(f), len), cfg()).expect("opens")
    };
    let mapped = || ContainerReader::open(MmapSource::open(&file).expect("maps"), cfg()).expect("opens");
    let read_at = arm(&o, "read-at", &positional, &wins);
    let map = arm(&o, "mmap", &mapped, &wins);
    for (i, state) in ["cold", "warm"].into_iter().enumerate() {
        o.row(
            "mmap",
            "mmap-over-read-at",
            state,
            "script_s_ratio",
            map[i] / read_at[i],
            "ADR 0016: below 1 means the map is faster; #342 decides on it",
        );
    }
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
    // the cgroup's own peak: memory.peak (v2) or memory.max_usage_in_bytes (v1); `max` and absent files are no number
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
        Some("aa-rules") => {
            let texts: Vec<String> = (1..a.len()).map(read).collect();
            let pairs: Vec<(&str, &str)> = texts.chunks(2).map(|p| (p[0].as_str(), p[1].as_str())).collect();
            print!("{}", aa_rules(&pairs).unwrap_or_else(|e| panic!("{e}")));
        }
        Some("mmap") => mmap(&a[1], Path::new(&a[2]), &a[3]),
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
            "usage: harness pin|strip CSV | aa-rules A B | mmap|memory|prefetch ENTRY OUT PLATFORM | header ({} pin columns)",
            PIN_COLUMNS.len()
        ),
    }
}
