//! Issue 324: the docs, the feature table and the goldens say what the registry says about capabilities 27 and 28.

use pvec_capabilities::{FORMAT_VERSION, Registry, Version, render_markdown};
use pvec_checks::{parse_features, repo_root};
use std::fs;

fn read(rel: &str) -> String {
    fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn format_version_is_1_5_0() {
    assert_eq!(FORMAT_VERSION, Version::new(1, 5, 0));
    assert!(read("docs/capabilities.toml").contains("format_version = \"1.5.0\""));
    assert!(read("docs/MIGRATION.md").contains("1.4.0 is the fourth"));
}

#[test]
fn registry_lists_27_and_28_in_the_generated_document() {
    let generated = render_markdown(&Registry::v1());
    for (id, name) in [(27, "background_fill"), (28, "entity_link")] {
        let row = generated.lines().find(|l| l.starts_with(&format!("| {id} | `{name}` |"))).expect("a row");
        assert!(row.contains("| component | 1.0.0 |") && row.contains("| optional |"), "{row}");
    }
    let committed = read("docs/CAPABILITIES.md");
    assert!(committed.contains("| 27 | `background_fill` |") && committed.contains("| 28 | `entity_link` |"));
}

#[test]
fn the_component_docs_and_limits_name_both_streams_and_the_new_rule() {
    let d = read("docs/COMPONENT_STREAMS.md");
    for needle in ["`background_fill`", "`entity_link`", "| 27 |", "| 28 |", "| COMP-29 |"] {
        assert!(d.contains(needle), "docs/COMPONENT_STREAMS.md does not say {needle:?}");
    }
    let l = read("docs/SECURITY_LIMITS.md");
    for needle in ["27 `background_fill`", "28 `entity_link`", "2,048 bytes", "1,024 bytes"] {
        assert!(l.contains(needle), "docs/SECURITY_LIMITS.md does not say {needle:?}");
    }
    let m = read("tests/compat/matrix.txt");
    assert!(m.contains("case old-reader-background-fill-file-open-degraded"));
    assert!(m.contains("case old-reader-entity-link-file-open-degraded"));
}

#[test]
fn the_feature_table_has_rows_with_goldens_for_27_and_28() {
    let t = parse_features(&read("docs/features.toml")).unwrap();
    for (key, golden) in [
        ("27.background", "tests/compat/blueprint-mix-27-background-fill.pvec"),
        ("28.link", "tests/compat/blueprint-mix-28-entity-link.pvec"),
    ] {
        let f = t.iter().find(|f| f.key == key).unwrap_or_else(|| panic!("{key} is missing"));
        assert_eq!(f.golden.as_deref(), Some(golden));
        assert!(f.producer);
        assert!(repo_root().join(golden).is_file(), "{golden}");
    }
}

#[test]
fn the_wipeout_hatch_keeps_its_own_white_as_the_fallback() {
    let d = read("docs/PAINT.md");
    assert!(d.contains("27 `background_fill`") && d.contains("falls back to the hatch record's own colour"));
}
