#![allow(missing_docs)]

use pvec_bench::harness::{LoadRun, PIN_COLUMNS, strip_pins};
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
    let rules = read("rules.toml");
    let spread_table = rules.split("[spread]").nth(1).expect("a [spread] table");
    let base = verdicts(new);
    let mut depends: Vec<((&'static str, String), Vec<&String>)> =
        base.iter().map(|v| ((v.0, v.1.clone()), Vec::new())).collect();
    for metric in metrics {
        let moved = verdicts(&scaled(new, metric));
        for (b, m) in base.iter().zip(&moved) {
            if b.2 != m.2 {
                depends.iter_mut().find(|d| d.0 == (b.0, b.1.clone())).expect("a verdict").1.push(metric);
            }
        }
    }
    let (before, after) = (verdicts(old), base);
    let mut compared = 0;
    for ((id, platform), read_metrics) in &depends {
        let zero_spread = !read_metrics.is_empty()
            && read_metrics.iter().all(|m| {
                let prefix = format!("\"{m}\" = ");
                let spread: Option<f64> =
                    spread_table.lines().find_map(|l| l.strip_prefix(prefix.as_str())?.trim().parse().ok());
                spread == Some(0.0)
            });
        if !zero_spread || *platform != "linux-aarch64" {
            continue;
        }
        let status = |v: &[(&'static str, String, String, String)]| {
            v.iter().find(|v| v.0 == *id && v.1 == *platform).map(|v| v.3.clone())
        };
        if let (Some(was), Some(is)) = (status(&before), status(&after)) {
            assert_eq!(was, is, "{report}: {id} reads only counts (spread 0.0000) and its status changed");
            compared += 1;
        }
    }
    compared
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

    assert_eq!(checked, 9, "arm64 verdicts that read only metrics with spread 0.0000");
}

fn g31_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench/g31")
}

#[test]
fn issue_512_every_g31_pass_has_its_load_samples_and_none_is_above_two() {
    let mut files = Vec::new();
    for dir in ["aa/linux-aarch64", "aa/linux-aarch64/run2", "baseline/linux-aarch64"] {
        for report in ["geometry", "layout"] {
            files.push(format!("{dir}/{report}.load.samples"));
        }
        if g31_dir().join(dir).join("progressive.rows.csv").exists() {
            files.push(format!("{dir}/progressive.load.samples"));
        }
    }
    for dir in ["aa/step/linux-aarch64", "aa/step/linux-aarch64/run2", "baseline/step/linux-aarch64"] {
        files.push(format!("{dir}/load.samples"));
    }
    for f in files {
        let path = g31_dir().join(&f);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let run = LoadRun::parse(&text).unwrap_or_else(|e| panic!("{f}: {e}"));
        let worst = run.samples.iter().map(|s| s.1).fold(0.0, f64::max);
        assert!(run.quiet(), "{f}: a sample reads {worst}, a job above load 2 is thrown away, not committed");
    }
}

#[test]
fn issue_512_every_g31_row_names_one_clean_pin() {
    let mut stack = vec![g31_dir()];
    let mut files = Vec::new();
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())) {
            let p = e.expect("entry").path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "csv") {
                files.push(p);
            }
        }
    }
    files.sort();
    assert!(files.len() >= 8, "only {} CSV files under docs/bench/g31", files.len());
    let mut pins = std::collections::BTreeSet::new();
    for p in files {
        let text = fs::read_to_string(&p).expect("a CSV");
        let mut lines = text.lines();
        let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
        let at = header
            .iter()
            .position(|h| *h == "commit")
            .unwrap_or_else(|| panic!("{}: no commit", p.display()));
        for l in lines {
            pins.insert(l.split(',').nth(at).expect("a commit").to_string());
        }
    }
    assert_eq!(pins.len(), 1, "the G3.1 rows name more than one commit: {pins:?}");
    let pin = pins.into_iter().next().expect("a pin");
    assert!(!pin.ends_with("-dirty"), "the G3.1 rows were taken from a dirty tree: {pin}");
    assert!(read("BASELINE.md").contains(&pin), "BASELINE.md does not name the pin {pin}");
}

#[test]
fn issue_512_the_baseline_step_report_has_a_value_or_a_note_for_every_eligible_entry() {
    let entries = [
        "arc-seam-001",
        "bezier-d3-001",
        "architectural-1e3",
        "architectural-1e5",
        "bspline-d3-001",
        "bspline-d5-001",
        "bulge-arc-001",
        "bulge-arc-neg-001",
        "circle-001",
        "closed-by-endpoint-001",
        "closed-periodic-001",
        "ellipse-001",
        "elliptical-arc-001",
        "huge-coordinate-1e5",
        "industrial-1e5",
        "large-coords-001",
        "layer-state-001",
        "line-001",
        "lwpolyline-closed-001",
        "mep-1e5",
        "nonunit-weight-001",
        "nurbs-d2-offconic-001",
        "nurbs-d3-001",
        "pathological-1e3",
        "polyline-001",
        "polyline2d-001",
        "repeated-knot-c0-001",
        "spline-heavy-1e5",
        "tiny-radius-001",
    ];
    let path = g31_dir().join("baseline/step/linux-aarch64/rows.csv");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
    let col = |n: &str| header.iter().position(|h| *h == n).unwrap_or_else(|| panic!("no {n} column"));
    let (entry, arm, p95, note) = (col("entry"), col("arm"), col("viewport_p95_ms"), col("note"));
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect()).collect();
    for e in entries {
        for a in ["pvec", "part21", "step-hdf"] {
            let row = rows
                .iter()
                .find(|r| r[entry] == e && r[arm] == a)
                .unwrap_or_else(|| panic!("no {a} row for {e}"));
            assert!(
                !row[p95].is_empty() || !row[note].is_empty(),
                "{e} {a} has neither a viewport p95 nor a note"
            );
        }
    }
    let wasm =
        rows.iter().find(|r| r[entry] == "(artefact)" && r[arm] == "pvec").expect("the pvec artefact row");
    let bytes: f64 = wasm[col("wasm_gz_bytes")].parse().expect("a wasm_gz_bytes value from the same pin");
    assert!(bytes > 0.0, "wasm_gz_bytes is {bytes}");
}

#[test]
fn issue_512_each_regenerated_report_has_the_load_next_to_its_table() {
    for name in ["GEOMETRY.md", "STEP_COMPARISON.md", "LAYOUT.md"] {
        let doc = read(name);
        let line = doc
            .lines()
            .find(|l| l.starts_with("In-container load (G3.1):"))
            .unwrap_or_else(|| panic!("{name} has no In-container load (G3.1) line"));
        assert!(line.contains("pvec-g31-") && line.chars().any(|c| c.is_ascii_digit()), "{name}: {line}");
    }
}

const RELEASE_COMMIT: &str = "545cb7b406c7c8920dd5058c08e0d5e5a75493e3";

fn g37_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench/g37")
}

fn csv_files(root: PathBuf) -> Vec<PathBuf> {
    let mut stack = vec![root];
    let mut files = Vec::new();
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap_or_else(|e| panic!("{}: {e}", d.display())) {
            let p = e.expect("entry").path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "csv") {
                files.push(p);
            }
        }
    }
    files.sort();
    files
}

fn commits_of(text: &str, name: &str) -> std::collections::BTreeSet<String> {
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
    let at = header.iter().position(|h| *h == "commit").unwrap_or_else(|| panic!("{name}: no commit column"));
    lines.map(|l| l.split(',').nth(at).expect("a commit").to_string()).collect()
}

#[test]
fn issue_515_every_g37_pass_has_its_load_samples_and_none_is_above_two() {
    let files = [
        "baseline/linux-aarch64/geometry.load.samples",
        "baseline/linux-aarch64/layout.load.samples",
        "baseline/linux-aarch64/progressive.load.samples",
        "baseline/step/linux-aarch64/load.samples",
        "baseline/linux-aarch64/tier0-cost.load.samples",
        "baseline/linux-aarch64/identity.load.samples",
    ];
    for f in files {
        let path = g37_dir().join(f);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let run = LoadRun::parse(&text).unwrap_or_else(|e| panic!("{f}: {e}"));
        let worst = run.samples.iter().map(|s| s.1).fold(0.0, f64::max);
        assert!(run.quiet(), "{f}: a sample reads {worst}, a job above load 2 is thrown away, not committed");
    }
}

#[test]
fn issue_515_every_g37_row_and_every_report_row_names_the_release_commit_clean() {
    let files = csv_files(g37_dir());
    assert!(files.len() >= 5, "only {} CSV files under docs/bench/g37", files.len());
    for p in files {
        let text = fs::read_to_string(&p).expect("a CSV");
        let commits = commits_of(&text, &p.display().to_string());
        assert_eq!(commits.len(), 1, "{}: {commits:?}", p.display());
        assert_eq!(commits.iter().next().map(String::as_str), Some(RELEASE_COMMIT), "{}", p.display());
    }
    for name in REPORTS {
        let commits = commits_of(&csv(name), name);
        assert_eq!(commits.len(), 1, "{name}.csv: {commits:?}");
        assert_eq!(commits.iter().next().map(String::as_str), Some(RELEASE_COMMIT), "{name}.csv");
    }
    assert!(read("BASELINE.md").contains(RELEASE_COMMIT), "BASELINE.md does not name the release commit");
}

#[test]
fn issue_515_each_regenerated_report_has_the_g37_load_next_to_its_table() {
    for name in ["GEOMETRY.md", "STEP_COMPARISON.md", "LAYOUT.md", "PROGRESSIVE.md"] {
        let doc = read(name);
        let line = doc
            .lines()
            .find(|l| l.starts_with("In-container load (G3.7):"))
            .unwrap_or_else(|| panic!("{name} has no In-container load (G3.7) line"));
        assert!(
            line.contains("pvec-g37-release-") && line.chars().any(|c| c.is_ascii_digit()),
            "{name}: {line}"
        );
        assert!(doc.contains("545cb7b"), "{name} never names the release commit");
    }
}

#[test]
fn issue_515_the_moved_since_the_baseline_table_has_every_quantity_the_issue_names() {
    let doc = read("BASELINE.md");
    let section = doc.split("## G3.7").nth(1).unwrap_or_else(|| panic!("no G3.7 section in BASELINE.md"));
    let table = section.split("### Moved since the E1.4 baseline").nth(1).expect("the moved table");
    for want in [
        "bytes copied per block",
        "buffers per block",
        "allocations per curve",
        "bytes per viewport",
        "Tier 0 time, 5mbit-100ms",
        "Tier 0 time, 25mbit-50ms",
        "Tier 0 time, 100mbit-20ms",
        "refinement time, 5mbit-100ms",
        "refinement time, 25mbit-50ms",
        "refinement time, 100mbit-20ms",
        "writer peak",
        "conversion peak",
        "failed experiments",
    ] {
        assert!(table.to_lowercase().contains(&want.to_lowercase()), "the moved table has no row for {want}");
    }
    for want in
        ["directory bytes at open", "page reads", "stored bytes per entity", "id map bytes per entity"]
    {
        assert!(section.contains(want), "the G3.7 section has no identity row for {want}");
    }
}

#[test]
fn issue_515_the_copy_and_buffer_counters_are_in_the_release_rows_and_in_the_e14_baseline_rows() {
    let bench = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/bench");
    for (path, commit) in [
        ("g37/baseline/linux-aarch64/memory.rows.csv", RELEASE_COMMIT),
        ("e14c/linux-aarch64/memory.rows.csv", "c7650a9461fdc03692659366e7140449bea94897"),
    ] {
        let text = fs::read_to_string(bench.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(commits_of(&text, path).into_iter().collect::<Vec<_>>(), [commit], "{path}");
        let mut lines = text.lines();
        let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
        let col = |n: &str| header.iter().position(|h| *h == n).unwrap_or_else(|| panic!("{path}: no {n}"));
        let (entry, metric) = (col("entry"), col("metric"));
        let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect()).collect();
        for e in ["architectural-1e5", "spline-heavy-1e5", "architectural-1e6"] {
            for m in ["cache_misses", "copied_source", "copied_decode", "buffers", "recycled"] {
                assert!(rows.iter().any(|r| r[entry] == e && r[metric] == m), "{path}: no {m} row for {e}");
            }
        }
    }
}
