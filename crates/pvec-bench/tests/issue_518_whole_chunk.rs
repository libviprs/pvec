#![allow(missing_docs)]

use pvec_bench::layout_bench::{INDEX_ENTRIES, INDEX_MAX_BYTES_FACTOR};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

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

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.000001 * a.abs().max(b.abs()).max(1.0)
}

fn flag(row: &BTreeMap<String, String>, key: &str) -> bool {
    row[key] == "1"
}

#[test]
fn the_thresholds_did_not_move() {
    assert_eq!(INDEX_MAX_BYTES_FACTOR, 1.25);
    assert_eq!(INDEX_ENTRIES.len(), 7);
}

#[test]
fn the_sweep_has_a_row_for_every_entry_candidate_size_and_gap() {
    const GAPS: [&str; 3] = ["64", "128", "256"];
    const SUBS: [&str; 6] = ["4", "8", "16", "32", "64", "128"];
    let rows = table("docs/bench/whole-chunk-sweep.csv");
    for entry in INDEX_ENTRIES {
        let of = |candidate: &str, sub: &str, gap: &str| {
            rows.iter()
                .filter(|r| {
                    r["entry"] == entry
                        && r["candidate"] == candidate
                        && r["sub_kib"] == sub
                        && r["gap_kib"] == gap
                })
                .count()
        };
        for gap in GAPS {
            assert_eq!(of("shipped-model", "0", gap), 1, "{entry} shipped {gap}");
            assert_eq!(of("whole", "0", gap), 1, "{entry} whole {gap}");
            for candidate in ["hilbert", "str"] {
                for sub in SUBS {
                    assert_eq!(of(candidate, sub, gap), 1, "{entry} {candidate} {sub} {gap}");
                }
            }
        }
    }
    assert_eq!(rows.len(), 7 * (3 + 3 + 18 + 18));
}

#[test]
fn the_shipped_model_row_is_the_real_reader_to_the_byte() {
    let real = table("docs/bench/leaf-gate-real.csv");
    for row in table("docs/bench/whole-chunk-sweep.csv").iter().filter(|r| r["candidate"] == "shipped-model")
    {
        let entry = row["entry"].as_str();
        let shipped = real
            .iter()
            .find(|r| {
                r["entry"] == entry && r["layout"] == "plain" && r["gap_kib"] == "64" && r["scope"] == "mid"
            })
            .expect("the real shipped row");
        if row["gap_kib"] == "64" {
            assert!(close(num(row, "mid_ranges"), num(shipped, "ranges")), "{entry} ranges");
            assert!(close(num(row, "mid_bytes"), num(shipped, "bytes")), "{entry} bytes");
        }
    }
}

#[test]
fn the_reference_columns_are_the_517_accounting_and_the_flags_follow_from_the_numbers() {
    const RANGES_MODEL_ERROR: f64 = 0.039;
    const BYTES_MODEL_ERROR: f64 = 0.023;
    let accounting = table("docs/bench/index-accounting.csv");
    let alts = table("docs/bench/leaf-gate-alts.csv");
    for row in table("docs/bench/whole-chunk-sweep.csv") {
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
            let limit = INDEX_MAX_BYTES_FACTOR * ab;
            assert_eq!(flag(&row, &format!("{prefix}ranges_ok")), r <= ar, "{entry} {prefix}ranges");
            assert_eq!(flag(&row, &format!("{prefix}bytes_ok")), b <= limit, "{entry} {prefix}bytes");
            assert_eq!(
                flag(&row, &format!("{prefix}ranges_margin")),
                r * (1.0 + RANGES_MODEL_ERROR) <= ar,
                "{entry} {prefix}ranges margin"
            );
            assert_eq!(
                flag(&row, &format!("{prefix}bytes_margin")),
                b * (1.0 + BYTES_MODEL_ERROR) <= limit,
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
    let rows = table("docs/bench/whole-chunk-sweep.csv");
    let mut points: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for r in &rows {
        let key = (r["candidate"].clone(), r["sub_kib"].clone(), r["gap_kib"].clone());
        let both = flag(r, column_a) && flag(r, column_b);
        *points.entry(key).or_default() += usize::from(both);
    }
    points.values().filter(|&&n| n == INDEX_ENTRIES.len()).count()
}

#[test]
fn the_verdict_csv_is_the_count_of_entries_passing_per_point() {
    let sweep = table("docs/bench/whole-chunk-sweep.csv");
    let verdict = table("docs/bench/whole-chunk-verdict.csv");
    assert_eq!(verdict.len(), 3 + 3 + 18 + 18);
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
fn the_doc_states_the_count_of_points_that_pass_on_all_seven_entries() {
    let doc = repo_file("docs/bench/WHOLE-CHUNK.md");
    let stated = |prefix: &str| -> usize {
        doc.lines()
            .find_map(|l| l.strip_prefix(prefix))
            .unwrap_or_else(|| panic!("{prefix}"))
            .trim()
            .trim_end_matches('.')
            .parse()
            .expect("a count")
    };
    assert_eq!(
        stated("Points that pass both halves on all seven entries: "),
        points_passing("ranges_ok", "bytes_ok")
    );
    assert_eq!(
        stated("Points that pass both halves on all seven entries by more than the model error: "),
        points_passing("ranges_margin", "bytes_margin")
    );
    for word in ["whole-chunk", "without per-type tables", "model error", "no timing"] {
        assert!(doc.contains(word), "{word}");
    }
}

#[test]
fn adr_0005_records_the_count_and_opens_no_capability() {
    let adr = repo_file("docs/adr/0005-spatial-index.md");
    let (_, addendum) =
        adr.split_once("## Addendum, 15 December 2026 (issue 518)").expect("the addendum heading");
    for word in ["whole-chunk", "both halves", "docs/bench/whole-chunk-sweep.csv", "no threshold moved"] {
        assert!(addendum.contains(word), "{word}");
    }
}

#[test]
fn the_red_is_accepted_for_0_2_0_and_the_row_stays_not_frozen_with_a_pointer_to_the_next_issue() {
    let adr = repo_file("docs/adr/0005-spatial-index.md");
    let (_, addendum) =
        adr.split_once("## Addendum, 15 December 2026 (issue 518)").expect("the addendum heading");
    assert!(addendum.contains("The red is accepted for 0.2.0."));
    assert!(addendum.contains("issue 522"));
    assert!(!addendum.contains("not decided here"));

    let doc = repo_file("docs/bench/WHOLE-CHUNK.md");
    assert!(doc.contains("accepted for 0.2.0"));
    assert!(doc.contains("pvec#522"));
    assert!(!doc.contains("is not decided here"));

    let freeze = repo_file("docs/FREEZE-v1.md");
    let row = freeze.lines().find(|l| l.starts_with("| spatial index")).expect("the index row");
    let cells: Vec<&str> = row.split('|').map(str::trim).collect();
    assert_eq!(cells[5], "NOT FROZEN", "{row}");
    for word in ["docs/bench/WHOLE-CHUNK.md", "accepted for 0.2.0 and not frozen", "pvec#522"] {
        assert!(cells[4].contains(word), "{word}");
    }
    assert!(!cells[4].contains("what is next is pvec#517 and pvec#518"));

    let release = repo_file("docs/RELEASE-0.2.0.md");
    assert!(release.contains("The index gate is red in 0.2.0 and accepted as such"));
    assert!(release.contains("#522"));
    assert!(!release.contains("lives on in #517 and #518"));
}
