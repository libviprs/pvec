#![allow(missing_docs)]

use pvec_bench::harness::{PIN_COLUMNS, strip_pins};
use pvec_bench::layout_bench;
use std::fs;
use std::path::PathBuf;

const REPORTS: [&str; 5] = ["step_comparison", "layout", "geometry", "progressive", "raster"];
const LINK_ARMS: [&str; 3] = ["5mbit-100ms", "25mbit-50ms", "100mbit-20ms"];

fn read(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn csv(name: &str) -> String {
    read(&format!("{name}.csv"))
}

#[test]
fn every_report_row_has_the_pin_columns_filled_in() {
    for name in REPORTS {
        let text = csv(name);
        let mut lines = text.lines();
        let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
        let at: Vec<usize> = PIN_COLUMNS
            .iter()
            .map(|c| {
                header.iter().position(|h| h == c).unwrap_or_else(|| panic!("{name}.csv has no {c} column"))
            })
            .collect();
        for (n, line) in lines.enumerate() {
            let f: Vec<&str> = line.split(',').collect();
            assert_eq!(f.len(), header.len(), "{name}.csv line {}", n + 2);
            for (c, i) in PIN_COLUMNS.iter().zip(&at) {
                assert!(!f[*i].is_empty(), "{name}.csv line {} has an empty {c}", n + 2);
            }
        }
    }
}

#[test]
fn the_progressive_reports_have_the_three_link_arms() {
    for name in ["progressive", "raster"] {
        let text = csv(name);
        let header: Vec<&str> = text.lines().next().expect("a header").split(',').collect();
        let arm = header.iter().position(|h| *h == "arm").expect("an arm column");
        for want in LINK_ARMS {
            assert!(
                text.lines().skip(1).any(|l| l.split(',').nth(arm) == Some(want)),
                "{name}.csv has no row on the {want} arm"
            );
        }
    }
}

#[test]
fn the_progressive_report_has_p99_spread_and_warm_rows() {
    let text = csv("progressive");
    assert!(text.lines().skip(1).any(|l| l.contains(",directory_s_p99,")), "no p99 rows");
    assert!(text.lines().skip(1).any(|l| l.contains(",directory_s_spread,")), "no spread rows");
    assert!(text.lines().skip(1).any(|l| l.starts_with("stage_warm,")), "no warm rows");
}

#[test]
fn the_p8_files_are_archived_byte_for_byte() {
    let want = [
        ("layout.csv", "35fd39ddd147bfccc6a7ab2fdc845951baeccbdd8bde0bf0dfe60d2e3501cacb"),
        ("geometry.csv", "c3aae0fbbfea9a8076c01ce018ceecb3150ab2bca924095f5e812c3f67a42dc8"),
        ("progressive.csv", "3aa697e7d56d81ffd7a8f96d1afca46ce0344cfc81c6a62e07682fdd39b01a58"),
        ("step_comparison.csv", "e9a360b6ac3db2f4b0b49849f4386d7cbb70fe79cb06d113896b0a00e0e9b555"),
        ("raster.csv", "a06eb60959abd7a2ec32f44b4bed9d6332ec04c1e5181eee3ecd6ca7594197b6"),
    ];
    for (name, digest) in want {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench/p8").join(name);
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(pvec_corpus::sha256::hex_digest(&bytes), digest, "{name} is not the P8 file");
    }
}

#[test]
fn the_reports_that_moved_say_they_are_p8_history_and_what_replaced_them() {
    for name in ["LAYOUT", "GEOMETRY", "PROGRESSIVE", "STEP_COMPARISON"] {
        let moved = read(&format!("p8/{name}.md"));
        let first = moved.lines().next().expect("a first line");
        assert!(
            first.contains("P8") && first.contains("not re-run") && first.contains("superseded"),
            "{name}: {first}"
        );
    }
}

fn passes_on_arm64(verdicts: Vec<(&'static str, String, bool)>) -> Vec<(&'static str, bool)> {
    verdicts.into_iter().filter(|v| v.1 == "linux-aarch64").map(|v| (v.0, v.2)).collect()
}

fn check_moved_list(report: &str, old: Vec<(&'static str, bool)>, new: Vec<(&'static str, bool)>) {
    let doc = read(report);
    let moved =
        doc.split("Moved since P8").nth(1).unwrap_or_else(|| panic!("{report} has no Moved since P8 list"));
    for (id, was_pass) in old {
        let now_pass = new.iter().find(|n| n.0 == id).map(|n| n.1);
        if was_pass && now_pass == Some(false) {
            let line = moved
                .lines()
                .find(|l| l.contains(id))
                .unwrap_or_else(|| panic!("{report}: {id} is not in the list"));
            let rest = line.replace(id, "").replace("linux-aarch64", "");
            let (p8_part, now_part) = rest
                .split_once(", now ")
                .unwrap_or_else(|| panic!("{report}: {id} has no 'P8 ..., now ...' reading: {line}"));
            assert!(
                p8_part.replace("P8", "").chars().any(|c| c.is_ascii_digit()),
                "{report}: {id} has no P8 number: {line}"
            );
            assert!(
                now_part.contains("NOT MEASURED") || now_part.chars().any(|c| c.is_ascii_digit()),
                "{report}: {id} has no number for now: {line}"
            );
        }
    }
}

#[test]
fn every_verdict_that_passes_on_arm64_in_p8_and_does_not_now_is_named_in_the_moved_list_with_numbers() {
    use pvec_bench::{geometry_bench, progressive_bench, step_bench};
    let layout = |text: &str| {
        let rows = layout_bench::parse_rows(text).expect("layout rows");
        passes_on_arm64(
            layout_bench::verdicts(&rows)
                .into_iter()
                .map(|v| (v.id, v.platform, v.status == layout_bench::Status::Pass))
                .collect(),
        )
    };
    let geometry = |text: &str| {
        let rows = geometry_bench::parse_rows(text).expect("geometry rows");
        passes_on_arm64(
            geometry_bench::verdicts(&rows)
                .into_iter()
                .map(|v| (v.id, v.platform, v.status == geometry_bench::Status::Pass))
                .collect(),
        )
    };
    let progressive = |text: &str| {
        let rows = layout_bench::parse_rows(text).expect("progressive rows");
        passes_on_arm64(
            progressive_bench::verdicts(&rows)
                .into_iter()
                .map(|v| (v.id, v.platform, v.status == layout_bench::Status::Pass))
                .collect(),
        )
    };
    let step = |text: &str| {
        let rows = step_bench::parse_rows(text).expect("step rows");
        passes_on_arm64(
            step_bench::verdicts(&rows)
                .into_iter()
                .map(|v| (v.id, v.platform, v.status == step_bench::Status::Pass))
                .collect(),
        )
    };
    let pinned = |name: &str| strip_pins(&csv(name));
    check_moved_list("LAYOUT.md", layout(&read("p8/layout.csv")), layout(&pinned("layout")));
    check_moved_list("GEOMETRY.md", geometry(&read("p8/geometry.csv")), geometry(&pinned("geometry")));
    check_moved_list(
        "PROGRESSIVE.md",
        progressive(&read("p8/progressive.csv")),
        progressive(&pinned("progressive")),
    );
    check_moved_list(
        "STEP_COMPARISON.md",
        step(&read("p8/step_comparison.csv")),
        step(&pinned("step_comparison")),
    );
    let soa = layout(&read("p8/layout.csv")).into_iter().find(|v| v.0 == "soa-3x-record");
    assert_eq!(soa, Some(("soa-3x-record", true)), "the P8 record says soa-3x-record passes on arm64");
}

fn spread_of(metric: &str) -> Option<f64> {
    let rules = read("rules.toml");
    let table = rules.split("[spread]").nth(1).expect("a [spread] table");
    let prefix = format!("\"{metric}\" = ");
    table.lines().find_map(|l| l.strip_prefix(prefix.as_str())?.trim().parse().ok())
}

fn zero_spread_verdicts<R: Clone>(
    rows: &[R],
    metrics: &[String],
    scaled: impl Fn(&[R], &str) -> Vec<R>,
    verdicts: impl Fn(&[R]) -> Vec<(&'static str, String, String, String)>,
) -> Vec<(&'static str, String)> {
    let base = verdicts(rows);
    let mut depends: Vec<((&'static str, String), Vec<&String>)> =
        base.iter().map(|v| ((v.0, v.1.clone()), Vec::new())).collect();
    for metric in metrics {
        let moved = verdicts(&scaled(rows, metric));
        for (b, m) in base.iter().zip(&moved) {
            if b.2 != m.2 {
                depends.iter_mut().find(|d| d.0 == (b.0, b.1.clone())).expect("a verdict").1.push(metric);
            }
        }
    }
    depends
        .into_iter()
        .filter(|(_, ms)| !ms.is_empty() && ms.iter().all(|m| spread_of(m) == Some(0.0)))
        .map(|(k, _)| k)
        .collect()
}

fn status_of(v: &[(&'static str, String, String, String)], id: &str, platform: &str) -> Option<String> {
    v.iter().find(|v| v.0 == id && v.1 == platform).map(|v| v.3.clone())
}

fn names<'a>(it: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut v: Vec<String> = it.cloned().collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn same_status_where_the_spread_is_zero<R: Clone>(
    report: &str,
    old: &[R],
    new: &[R],
    metrics: &[String],
    scaled: impl Fn(&[R], &str) -> Vec<R>,
    verdicts: impl Fn(&[R]) -> Vec<(&'static str, String, String, String)>,
) -> usize {
    let fixed = zero_spread_verdicts(new, metrics, &scaled, &verdicts);
    let (before, after) = (verdicts(old), verdicts(new));
    for (id, platform) in &fixed {
        if platform != "linux-aarch64" {
            continue;
        }
        if let (Some(was), Some(is)) = (status_of(&before, id, platform), status_of(&after, id, platform)) {
            assert_eq!(was, is, "{report}: {id} reads only counts (spread 0.0000) and its status changed");
        }
    }
    fixed.len()
}

#[test]
fn a_verdict_built_only_from_metrics_with_spread_0_0000_has_the_same_status_in_both() {
    use pvec_bench::{geometry_bench, progressive_bench, step_bench};
    let pinned = |name: &str| strip_pins(&csv(name));
    let mut checked = 0;

    let (old, new) = (read("p8/layout.csv"), pinned("layout"));
    let (old, new) =
        (layout_bench::parse_rows(&old).expect("rows"), layout_bench::parse_rows(&new).expect("rows"));
    let metrics = names(new.iter().map(|r| &r.metric));
    let scale = |rows: &[layout_bench::Row], m: &str| -> Vec<layout_bench::Row> {
        rows.iter()
            .cloned()
            .map(|mut r| {
                if r.metric == m {
                    r.value = r.value.map(|v| v * 1.37);
                }
                r
            })
            .collect()
    };
    let layout_verdicts = |rows: &[layout_bench::Row]| {
        layout_bench::verdicts(rows)
            .into_iter()
            .map(|v| (v.id, v.platform, v.detail, format!("{:?}", v.status)))
            .collect::<Vec<_>>()
    };
    checked +=
        same_status_where_the_spread_is_zero("LAYOUT.md", &old, &new, &metrics, scale, layout_verdicts);

    let (old, new) = (read("p8/progressive.csv"), pinned("progressive"));
    let (old, new) =
        (layout_bench::parse_rows(&old).expect("rows"), layout_bench::parse_rows(&new).expect("rows"));
    let metrics = names(new.iter().map(|r| &r.metric));
    let progressive_verdicts = |rows: &[layout_bench::Row]| {
        progressive_bench::verdicts(rows)
            .into_iter()
            .map(|v| (v.id, v.platform, v.detail, format!("{:?}", v.status)))
            .collect::<Vec<_>>()
    };
    checked += same_status_where_the_spread_is_zero(
        "PROGRESSIVE.md",
        &old,
        &new,
        &metrics,
        scale,
        progressive_verdicts,
    );

    let (old, new) = (read("p8/geometry.csv"), pinned("geometry"));
    let (old, new) =
        (geometry_bench::parse_rows(&old).expect("rows"), geometry_bench::parse_rows(&new).expect("rows"));
    let metrics = names(new.iter().map(|r| &r.metric));
    let scale = |rows: &[geometry_bench::Row], m: &str| -> Vec<geometry_bench::Row> {
        rows.iter()
            .cloned()
            .map(|mut r| {
                if r.metric == m {
                    r.value = r.value.map(|v| v * 1.37);
                }
                r
            })
            .collect()
    };
    let geometry_verdicts = |rows: &[geometry_bench::Row]| {
        geometry_bench::verdicts(rows)
            .into_iter()
            .map(|v| (v.id, v.platform, v.detail, format!("{:?}", v.status)))
            .collect::<Vec<_>>()
    };
    checked +=
        same_status_where_the_spread_is_zero("GEOMETRY.md", &old, &new, &metrics, scale, geometry_verdicts);

    let (old, new) = (read("p8/step_comparison.csv"), pinned("step_comparison"));
    let (old, new) =
        (step_bench::parse_rows(&old).expect("rows"), step_bench::parse_rows(&new).expect("rows"));
    let metrics: Vec<String> = [
        "entities",
        "encoded_bytes",
        "compressed_bytes",
        "cold_open_ms",
        "viewport_p50_ms",
        "viewport_p95_ms",
        "viewport_bytes_max",
        "peak_rss_kib",
        "wasm_gz_bytes",
    ]
    .map(String::from)
    .to_vec();
    let scale = |rows: &[step_bench::Row], m: &str| -> Vec<step_bench::Row> {
        rows.iter()
            .cloned()
            .map(|mut r| {
                let field = match m {
                    "entities" => &mut r.entities,
                    "encoded_bytes" => &mut r.encoded_bytes,
                    "compressed_bytes" => &mut r.compressed_bytes,
                    "cold_open_ms" => &mut r.cold_open_ms,
                    "viewport_p50_ms" => &mut r.viewport_p50_ms,
                    "viewport_p95_ms" => &mut r.viewport_p95_ms,
                    "viewport_bytes_max" => &mut r.viewport_bytes_max,
                    "peak_rss_kib" => &mut r.peak_rss_kib,
                    _ => &mut r.wasm_gz_bytes,
                };
                *field = field.map(|v| v * 1.37);
                r
            })
            .collect()
    };
    let step_verdicts = |rows: &[step_bench::Row]| {
        step_bench::verdicts(rows)
            .into_iter()
            .map(|v| (v.id, v.platform, v.detail, format!("{:?}", v.status)))
            .collect::<Vec<_>>()
    };
    checked += same_status_where_the_spread_is_zero(
        "STEP_COMPARISON.md",
        &old,
        &new,
        &metrics,
        scale,
        step_verdicts,
    );

    assert!(checked > 0, "no verdict reads only metrics whose spread is 0.0000, so nothing was compared");
}
