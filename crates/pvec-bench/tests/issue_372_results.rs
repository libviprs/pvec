#![allow(missing_docs)]

use pvec_bench::harness::{PIN_COLUMNS, strip_pins};
use pvec_bench::layout_bench::{Row, parse_rows};
use pvec_bench::prefetch_bench::rows;
use pvec_bench::{bounds, build, viewports};
use pvec_container::source::MemorySource;
use pvec_container::{ContainerReader, ReaderConfig};
use pvec_stream::DEFAULT_PREFETCH_MARGIN_PX;
use std::fs;
use std::path::PathBuf;

const ENTRIES: [&str; 3] = ["architectural-1e5", "spline-heavy-1e5", "architectural-1e6"];
const PLATFORMS: [&str; 2] = ["linux-aarch64", "linux-x86_64"];

fn repo_file(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn committed() -> Vec<Row> {
    parse_rows(&strip_pins(&repo_file("docs/bench/prefetch.csv"))).expect("rows")
}

#[test]
fn the_csv_has_every_entry_platform_and_margin_with_the_pins_filled_in() {
    let text = repo_file("docs/bench/prefetch.csv");
    let header: Vec<&str> = text.lines().next().expect("a header").split(',').collect();
    for c in PIN_COLUMNS {
        assert!(header.contains(&c), "no {c} column");
    }
    for line in text.lines().skip(1) {
        assert_eq!(line.split(',').count(), header.len(), "{line}");
        assert!(line.split(',').rev().take(PIN_COLUMNS.len()).all(|f| !f.is_empty()), "{line}");
    }
    let all = committed();
    for e in ENTRIES {
        for p in PLATFORMS {
            for m in ["0", "64", "128", "256"] {
                let param = format!("margin_px={m}");
                let n = all.iter().filter(|r| r.entry == e && r.platform == p && r.param == param).count();
                assert_eq!(n, 13, "{e} {p} {param}: nine latency rows and four byte rows");
            }
        }
    }
    assert_eq!(all.len(), 3 * 2 * 4 * 13);
}

#[test]
fn the_committed_rows_of_the_small_entries_are_what_the_model_gives_on_both_platforms() {
    let all = committed();
    for e in &ENTRIES[..2] {
        let bytes = build(e).expect("the entry");
        let wins = viewports(e, bounds(&bytes).expect("bounds"));
        let r = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).expect("opens");
        for p in PLATFORMS {
            for want in rows(e, p, &r, &wins).expect("the sweep") {
                let got = all
                    .iter()
                    .find(|g| {
                        g.entry == want.entry
                            && g.platform == want.platform
                            && g.arm == want.arm
                            && g.param == want.param
                            && g.metric == want.metric
                    })
                    .unwrap_or_else(|| {
                        panic!("no committed row for {e} {p} {} {} {}", want.arm, want.param, want.metric)
                    });
                assert_eq!(got.value, want.value, "{e} {p} {} {} {}", want.arm, want.param, want.metric);
            }
        }
    }
}

#[test]
fn the_two_platforms_have_the_same_numbers() {
    let all = committed();
    for r in all.iter().filter(|r| r.platform == PLATFORMS[0]) {
        let other = all
            .iter()
            .find(|o| {
                o.platform == PLATFORMS[1]
                    && o.entry == r.entry
                    && o.arm == r.arm
                    && o.param == r.param
                    && o.metric == r.metric
            })
            .expect("the same row on the other platform");
        assert_eq!(other.value, r.value, "{} {} {} {}", r.entry, r.arm, r.param, r.metric);
    }
}

#[test]
fn the_tuning_log_says_what_the_sweep_found_and_that_the_default_stays() {
    assert_eq!(DEFAULT_PREFETCH_MARGIN_PX, 128.0);
    let t = repo_file("docs/bench/TUNING.md");
    let at = t.find("### Prefetch margin").expect("a section on the prefetch margin");
    let section = &t[at..];
    let section = &section[..section.find("\n## ").unwrap_or(section.len())];
    for needle in [
        "#372",
        "128",
        "prefetch.csv",
        "5mbit-100ms",
        "25mbit-50ms",
        "100mbit-20ms",
        "architectural-1e6",
        "stays",
    ] {
        assert!(section.contains(needle), "the section does not say {needle}");
    }
}
