#![allow(missing_docs)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const ENTRIES: [&str; 7] = [
    "architectural-1e5",
    "architectural-1e6",
    "mep-1e5",
    "industrial-1e5",
    "huge-coordinate-1e5",
    "spline-heavy-1e5",
    "spline-heavy-1e6",
];
const GAPS: [&str; 3] = ["64", "128", "256"];
const MODEL_ERROR_RANGES: f64 = 0.039;
const MODEL_ERROR_BYTES: f64 = 0.023;
const BYTES_FACTOR: f64 = 1.25;

fn repo_file(path: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn table(path: &str) -> Vec<BTreeMap<String, String>> {
    let text = repo_file(path);
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().expect("a header").split(',').collect();
    lines
        .map(|l| {
            let cells: Vec<&str> = l.split(',').collect();
            assert_eq!(cells.len(), header.len(), "{l}");
            header.iter().zip(cells).map(|(h, c)| (h.to_string(), c.to_string())).collect()
        })
        .collect()
}

fn num(row: &BTreeMap<String, String>, key: &str) -> f64 {
    row[key].parse().unwrap_or_else(|_| panic!("{key} of {row:?}"))
}

fn flag(row: &BTreeMap<String, String>, key: &str) -> bool {
    row[key] == "1"
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.000001 * a.abs().max(b.abs()).max(1.0)
}

fn points() -> Vec<(String, String)> {
    let mut v = Vec::new();
    for gap in GAPS {
        v.push(("shipped-model".to_string(), "0".to_string() + "," + gap));
        for sub in ["4", "8"] {
            v.push(("hilbert".to_string(), format!("{sub},{gap}")));
        }
        for candidate in ["tables-one-read", "runs-across-leaves", "tables-one-read+runs-across-leaves"] {
            for sub in ["4", "8", "16"] {
                v.push((candidate.to_string(), format!("{sub},{gap}")));
            }
        }
        for candidate in [
            "density-run-size",
            "tables-one-read+density-run-size",
            "runs-across-leaves+density-run-size",
            "tables-one-read+runs-across-leaves+density-run-size",
        ] {
            v.push((candidate.to_string(), format!("0,{gap}")));
        }
    }
    v
}

#[test]
fn the_thresholds_did_not_move() {
    assert!(
        repo_file("crates/pvec-bench/src/layout_bench.rs").contains("INDEX_MAX_COST_FACTOR: f64 = 1.25")
    );
    let rules = repo_file("docs/bench/rules.toml");
    assert!(!rules.contains("INDEX_MAX") && !rules.contains("cost_factor"));
}

#[test]
fn the_class_table_says_where_the_ranges_of_every_entry_come_from_before_any_candidate() {
    let rows = table("spikes/whole-chunk/results/whole-chunk-classes.csv");
    assert_eq!(rows.len(), 7 * 3);
    for entry in ENTRIES {
        for gap in GAPS {
            let row = rows
                .iter()
                .find(|r| r["entry"] == entry && r["gap_kib"] == gap)
                .unwrap_or_else(|| panic!("{entry} {gap}"));
            let all = num(row, "ranges_all");
            for dropped in ["ranges_without_tables", "ranges_without_runs", "ranges_without_other"] {
                assert!(num(row, dropped) <= all + 0.000000001, "{entry} {gap} {dropped}");
            }
            assert!(num(row, "touched_leaves") >= 1.0, "{entry} {gap}");
            assert!(
                close(num(row, "ranges_per_touched_leaf") * num(row, "touched_leaves"), all),
                "{entry} {gap}"
            );
            assert!(num(row, "table_reads") >= num(row, "touched_leaves") - 0.000000001, "{entry} {gap}");
        }
    }
    let hot = rows
        .iter()
        .find(|r| r["entry"] == "architectural-1e6" && r["gap_kib"] == "64")
        .expect("the entry the gate lost");
    assert!(
        (num(hot, "ranges_all") - 17.56).abs() < 0.005,
        "the class table has to start from the 17.56 of #518"
    );
}

#[test]
fn the_sweep_has_a_row_for_every_entry_candidate_size_and_gap_losers_included() {
    let rows = table("spikes/whole-chunk/results/last-spike-sweep.csv");
    let wanted = points();
    assert_eq!(wanted.len(), 3 * (1 + 2 + 9 + 4));
    assert_eq!(rows.len(), 7 * wanted.len());
    for entry in ENTRIES {
        for (candidate, rest) in &wanted {
            let (sub, gap) = rest.split_once(',').expect("sub and gap");
            let n = rows
                .iter()
                .filter(|r| {
                    r["entry"] == entry
                        && r["candidate"] == *candidate
                        && r["sub_kib"] == sub
                        && r["gap_kib"] == gap
                })
                .count();
            assert_eq!(n, 1, "{entry} {candidate} {sub} {gap}");
        }
    }
}

#[test]
fn the_controls_are_the_518_rows_to_the_digit() {
    let old = table("docs/bench/whole-chunk-sweep.csv");
    for row in table("spikes/whole-chunk/results/last-spike-sweep.csv")
        .iter()
        .filter(|r| r["candidate"] == "shipped-model" || r["candidate"] == "hilbert")
    {
        let same = old
            .iter()
            .find(|o| {
                o["entry"] == row["entry"]
                    && o["candidate"] == row["candidate"]
                    && o["sub_kib"] == row["sub_kib"]
                    && o["gap_kib"] == row["gap_kib"]
            })
            .expect("the 518 row");
        for key in ["mid_ranges", "mid_bytes", "hot_only_mid_bytes", "gate_alt_ranges", "gate_alt_bytes"] {
            assert!(close(num(row, key), num(same, key)), "{} {} {key}", row["entry"], row["candidate"]);
        }
    }
}

#[test]
fn the_reference_columns_are_the_517_accounting_and_the_flags_follow_from_the_numbers() {
    let accounting = table("docs/bench/index-accounting.csv");
    let alts = table("docs/bench/leaf-gate-alts.csv");
    for row in table("spikes/whole-chunk/results/last-spike-sweep.csv") {
        let entry = row["entry"].as_str();
        let base = accounting.iter().find(|a| a["entry"] == entry).expect("the accounting row");
        assert!(close(num(&row, "gate_alt_ranges"), num(base, "new_best_alt_ranges")), "{entry}");
        assert!(close(num(&row, "gate_alt_bytes"), num(base, "new_best_alt_bytes")), "{entry}");
        let same = |key: &str, add: f64| {
            alts.iter()
                .filter(|a| a["entry"] == entry && a["kind"] == "index" && a["gap_kib"] == row["gap_kib"])
                .map(|a| num(a, key) + add)
                .fold(f64::INFINITY, f64::min)
        };
        assert!(
            close(num(&row, "same_gap_alt_ranges"), same("mid_ranges", num(base, "fixed_ranges"))),
            "{entry}"
        );
        assert!(
            close(num(&row, "same_gap_alt_bytes"), same("mid_bytes", num(base, "fixed_bytes"))),
            "{entry}"
        );
        let (r, b) = (num(&row, "mid_ranges"), num(&row, "mid_bytes"));
        for (prefix, ar, ab) in [
            ("", num(&row, "gate_alt_ranges"), num(&row, "gate_alt_bytes")),
            ("same_gap_", num(&row, "same_gap_alt_ranges"), num(&row, "same_gap_alt_bytes")),
        ] {
            let limit = BYTES_FACTOR * ab;
            assert_eq!(flag(&row, &format!("{prefix}ranges_ok")), r <= ar, "{entry} {prefix}ranges");
            assert_eq!(flag(&row, &format!("{prefix}bytes_ok")), b <= limit, "{entry} {prefix}bytes");
            assert_eq!(
                flag(&row, &format!("{prefix}ranges_margin")),
                r * (1.0 + MODEL_ERROR_RANGES) <= ar,
                "{entry} {prefix}ranges margin"
            );
            assert_eq!(
                flag(&row, &format!("{prefix}bytes_margin")),
                b * (1.0 + MODEL_ERROR_BYTES) <= limit,
                "{entry} {prefix}bytes margin"
            );
        }
        assert!(
            num(&row, "hot_only_mid_bytes") <= b + 0.000001,
            "{entry}: the hot part cannot exceed the whole"
        );
    }
}

fn points_passing(column_a: &str, column_b: &str) -> usize {
    let rows = table("spikes/whole-chunk/results/last-spike-sweep.csv");
    let mut per_point: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for r in &rows {
        let key = (r["candidate"].clone(), r["sub_kib"].clone(), r["gap_kib"].clone());
        *per_point.entry(key).or_default() += usize::from(flag(r, column_a) && flag(r, column_b));
    }
    per_point.values().filter(|&&n| n == ENTRIES.len()).count()
}

#[test]
fn the_verdict_csv_is_the_count_of_entries_passing_per_point() {
    let sweep = table("spikes/whole-chunk/results/last-spike-sweep.csv");
    let verdict = table("spikes/whole-chunk/results/last-spike-verdict.csv");
    assert_eq!(verdict.len(), points().len());
    for v in &verdict {
        let rows: Vec<_> = sweep
            .iter()
            .filter(|r| {
                r["candidate"] == v["candidate"]
                    && r["sub_kib"] == v["sub_kib"]
                    && r["gap_kib"] == v["gap_kib"]
            })
            .collect();
        assert_eq!(rows.len(), 7);
        let count =
            |f: &dyn Fn(&BTreeMap<String, String>) -> bool| rows.iter().filter(|r| f(r)).count() as f64;
        assert_eq!(num(v, "ranges_pass"), count(&|r| flag(r, "ranges_ok")));
        assert_eq!(num(v, "bytes_pass"), count(&|r| flag(r, "bytes_ok")));
        assert_eq!(num(v, "both_pass"), count(&|r| flag(r, "ranges_ok") && flag(r, "bytes_ok")));
        assert_eq!(
            num(v, "both_pass_margin"),
            count(&|r| flag(r, "ranges_margin") && flag(r, "bytes_margin"))
        );
    }
}

#[test]
fn the_doc_states_the_outcome_by_count_and_a_stop_is_written_as_a_stop() {
    let doc = repo_file("docs/bench/WHOLE-CHUNK.md");
    let section = doc.split("## The last spike").nth(1).expect("the last spike section");
    let stated = |prefix: &str| -> usize {
        section
            .lines()
            .find_map(|l| l.strip_prefix(prefix))
            .unwrap_or_else(|| panic!("{prefix}"))
            .trim()
            .trim_end_matches('.')
            .parse()
            .expect("a count")
    };
    let plain = points_passing("ranges_ok", "bytes_ok");
    let margin = points_passing("ranges_margin", "bytes_margin");
    assert_eq!(stated("Points that pass both halves on all seven entries: "), plain);
    assert_eq!(
        stated("Points that pass both halves on all seven entries by more than the model error: "),
        margin
    );
    for word in ["no timing", "last spike", "model error"] {
        assert!(section.contains(word), "{word}");
    }
    if margin == 0 {
        assert!(section.contains("written stop"));
        assert!(section.contains("no fourth layout spike"));
        assert!(section.contains("owner decides"));
    }
}

#[test]
fn the_addendum_records_the_stop_and_settles_nothing() {
    let adr = repo_file("docs/adr/0005-spatial-index.md");
    let heading = "## Addendum, 15 December 2026 (issue 522)";
    let addendum = adr.split(heading).nth(1).expect("the addendum of issue 522");
    let body = addendum.split("\n## ").next().unwrap();
    let first_line = body.lines().next().unwrap();
    assert!(first_line.contains("what the gate asks is the owner's to settle"));
    assert!(!body.contains("Draft"));
    assert!(!body.contains("is settled here by the owner"));
    for phrase in ["settles nothing", "later addendum", "NOT FROZEN"] {
        assert!(body.contains(phrase), "{phrase}");
    }
    let doc = repo_file("docs/bench/WHOLE-CHUNK.md");
    let last_bullet = doc.lines().rfind(|l| l.starts_with("* ")).unwrap();
    assert!(last_bullet.contains("settles nothing"));
    assert!(last_bullet.contains("later addendum"));
    assert!(last_bullet.contains("no fourth layout spike"));
}
