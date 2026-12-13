//! Issue #372: the prefetch margin sweep is a model over the shipped planner, with a row per margin and link, the
//! bytes it costs and the bytes it wastes. Nothing here is timed, so the rows are the same on every call.
#![allow(missing_docs)]

use pvec_bench::layout_bench::Row;
use pvec_bench::prefetch_bench::rows;
use pvec_bench::progressive_bench::LINKS;
use pvec_bench::{bounds, build, viewports};
use pvec_container::source::MemorySource;
use pvec_container::{ContainerReader, ReaderConfig};

const ENTRY: &str = "architectural-1e5";
const MARGINS_PX: [f64; 4] = [0.0, 64.0, 128.0, 256.0];

fn sweep() -> Vec<Row> {
    let bytes = build(ENTRY).expect("the entry");
    let wins = viewports(ENTRY, bounds(&bytes).expect("bounds"));
    let r = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).expect("opens");
    rows(ENTRY, "test", &r, &wins).expect("the sweep")
}

fn get(rows: &[Row], arm: &str, margin: f64, metric: &str) -> f64 {
    let param = format!("margin_px={margin}");
    rows.iter()
        .find(|r| r.arm == arm && r.param == param && r.metric == metric)
        .unwrap_or_else(|| panic!("no row {arm}/{param}/{metric}"))
        .value
        .expect("a number")
}

#[test]
fn every_margin_has_a_latency_row_on_each_network_link_and_the_byte_rows() {
    let r = sweep();
    for m in MARGINS_PX {
        for link in &LINKS[1..] {
            for metric in ["pan_latency_s_mean", "pan_latency_s_median", "pan_latency_s_p95"] {
                get(&r, link.name, m, metric);
            }
        }
        for metric in [
            "visible_bytes_per_pan_mean",
            "prefetch_bytes_per_script_mean",
            "wasted_bytes_per_script_mean",
            "wasted_share",
        ] {
            get(&r, "bytes", m, metric);
        }
    }
}

#[test]
fn no_margin_fetches_nothing_extra_and_a_margin_fetches_something_it_may_waste() {
    let r = sweep();
    assert_eq!(get(&r, "bytes", 0.0, "prefetch_bytes_per_script_mean"), 0.0);
    assert_eq!(get(&r, "bytes", 0.0, "wasted_bytes_per_script_mean"), 0.0);
    // not monotone in the margin: the planner coalesces a margin block that touches a visible request into it, and that
    // block is then counted as visible, so a wider margin can show fewer prefetch bytes (the file has few leaves).
    let fetched: Vec<f64> =
        MARGINS_PX.iter().map(|m| get(&r, "bytes", *m, "prefetch_bytes_per_script_mean")).collect();
    assert!(fetched.iter().any(|&b| b > 0.0), "some margin prefetches something on this entry: {fetched:?}");
    for m in MARGINS_PX {
        let (p, w) = (
            get(&r, "bytes", m, "prefetch_bytes_per_script_mean"),
            get(&r, "bytes", m, "wasted_bytes_per_script_mean"),
        );
        assert!(w <= p * 1.0001 + 1.0, "margin {m}: wasted {w} is more than fetched {p}");
    }
}

#[test]
fn the_widest_margin_does_not_make_a_pan_wait_longer_on_the_slowest_link() {
    let r = sweep();
    let slow = LINKS[1].name;
    let (none, wide) = (get(&r, slow, 0.0, "pan_latency_s_mean"), get(&r, slow, 256.0, "pan_latency_s_mean"));
    assert!(none > 0.0, "a pan with no prefetch waits on a 5 Mbit link");
    assert!(wide <= none, "256 px: {wide} s against {none} s with no prefetch");
}

#[test]
fn the_sweep_is_a_model_so_two_calls_agree_to_the_bit() {
    assert_eq!(sweep(), sweep());
}
