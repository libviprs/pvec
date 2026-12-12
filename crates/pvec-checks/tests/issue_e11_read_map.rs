//! Issue E1.1 (#331): the pinned READ map and ADR 0022 exist, and every path and symbol the map names resolves.

use pvec_checks::repo_root;
use std::fs;

const PVEC_PIN: &str = "0ccc6a1ba16d36955a218119d0fa2983e0834ded";
const LIBVIPRS_PIN: &str = "29b629982521b7ae133252756012c46833e76264";

fn read(rel: &str) -> String {
    fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The text of `## heading` up to the next `## ` heading.
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let start = text.find(&format!("\n## {heading}")).unwrap_or_else(|| panic!("no '## {heading}' section"));
    let rest = &text[start + 1..];
    let body = &rest[rest.find('\n').unwrap_or(0)..];
    body.split("\n## ").next().unwrap_or(body)
}

/// The paths of every link into `repo` at `pin`, as they appear in the map.
fn links(map: &str, repo: &str, pin: &str) -> Vec<String> {
    let prefix = format!("https://github.com/libviprs/{repo}/blob/{pin}/");
    map.split(&prefix).skip(1).map(|s| s.split(')').next().unwrap_or("").to_string()).collect()
}

#[test]
fn the_map_pins_all_three_revisions() {
    let m = read("docs/READ_MAP.md");
    for needle in [PVEC_PIN, LIBVIPRS_PIN, "dc297b38", "format 1.4.0", "wasm ABI 2"] {
        assert!(m.contains(needle), "docs/READ_MAP.md does not say {needle:?}");
    }
}

#[test]
fn every_stage_has_a_row_that_links_a_file_at_the_pinned_commit() {
    let m = read("docs/READ_MAP.md");
    let stages = section(&m, "The stages");
    for stage in [
        "source to normalized geometry",
        "write",
        "partition and tiers",
        "blocks",
        "range reader",
        "borrowed views",
        "evaluate",
        "plan",
        "query",
        "identity",
    ] {
        let row = stages
            .lines()
            .find(|l| l.starts_with(&format!("| {stage} |")))
            .unwrap_or_else(|| panic!("no row for stage {stage:?}"));
        assert!(row.contains("/blob/"), "row {stage:?} links no file");
        assert!(row.contains("(#") || row.contains("none") || row.contains("fine as"), "row {stage:?} names no gap");
    }
}

#[test]
fn every_pvec_path_the_map_links_exists() {
    let m = read("docs/READ_MAP.md");
    let paths = links(&m, "pvec", PVEC_PIN);
    assert!(paths.len() >= 15, "only {} pvec links", paths.len());
    for p in paths {
        assert!(repo_root().join(&p).exists(), "docs/READ_MAP.md links {p}, which does not exist");
    }
}

#[test]
fn every_libviprs_link_is_a_source_path_at_the_pin() {
    let m = read("docs/READ_MAP.md");
    let paths = links(&m, "libviprs", LIBVIPRS_PIN);
    assert!(paths.len() >= 3, "only {} libviprs links", paths.len());
    for p in paths {
        assert!(p.starts_with("src/pvec/") && p.ends_with(".rs"), "unexpected libviprs path {p}");
    }
}

#[test]
fn every_symbol_in_the_anchor_table_is_in_its_file() {
    let m = read("docs/READ_MAP.md");
    let anchors = section(&m, "Anchors");
    let rows: Vec<_> = anchors.lines().filter(|l| l.starts_with("| `crates/")).collect();
    assert!(rows.len() >= 20, "only {} anchors", rows.len());
    for row in rows {
        let cells: Vec<&str> = row.split('|').map(|c| c.trim().trim_matches('`')).collect();
        let (path, symbol) = (cells[1], cells[2]);
        assert!(read(path).contains(symbol), "{path} does not contain {symbol}");
    }
}

#[test]
fn the_docs_index_lists_the_map_and_the_adr() {
    let d = read("docs/README.md");
    assert!(d.contains("(READ_MAP.md)"));
    assert!(d.contains("(adr/0022-read-contract.md)"));
}

#[test]
fn adr_0022_is_accepted_and_records_six_decisions_with_two_losing_options_each() {
    let t = read("docs/adr/0022-read-contract.md");
    assert!(t.starts_with("# ADR 0022"));
    assert!(t.contains("\nStatus: Accepted"));
    for h in ["Context", "Options", "Decision", "Consequences", "Reversal threshold"] {
        assert!(t.contains(&format!("\n## {h}")), "no '{h}' section");
    }
    let decision = section(&t, "Decision");
    for n in 1..=6 {
        let start = decision.find(&format!("\n{n}. **")).unwrap_or_else(|| panic!("decision {n} is missing"));
        let body = &decision[start + 1..];
        let body = body.split(&format!("\n{}. **", n + 1)).next().unwrap_or(body);
        assert_eq!(body.matches("Lost: ").count(), 2, "decision {n} does not name two losing options");
    }
    let three = decision.split("\n3. **").nth(1).unwrap().split("\n4. **").next().unwrap();
    assert!(three.contains("#347") && three.contains("E3.8"), "decision 3 does not name the id ADR of #347 (E3.8)");
    assert!(t.contains("iasbuilt/planviewer#1589"), "the ADR does not link the viewer's EPIC");
    assert!(section(&t, "Reversal threshold").chars().any(|c| c.is_ascii_digit()));
}
