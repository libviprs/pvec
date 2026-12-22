#![allow(missing_docs)]

use pvec_capabilities::{FORMAT_VERSION, Registry, Version, render_markdown};
use pvec_checks::repo_root;
use std::fs;

fn read(rel: &str) -> String {
    fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn issue_551_format_version_is_1_7_0_the_seventh_optional_step() {
    assert_eq!(FORMAT_VERSION, Version::new(1, 7, 0));
    assert!(read("docs/capabilities.toml").contains("format_version = \"1.7.0\""));
    let m = read("docs/MIGRATION.md");
    assert!(
        m.contains("1.7.0 is the seventh") && m.contains("32 `text_font`"),
        "MIGRATION.md has no 1.7.0 step"
    );
    assert!(read("docs/FREEZE-v1.md").contains("1.6.0 until issue 551 added capability 32"));
}

#[test]
fn issue_551_the_generated_registry_and_the_committed_one_have_row_32() {
    let generated = render_markdown(&Registry::v1());
    let row = generated.lines().find(|l| l.starts_with("| 32 | `text_font` |")).expect("a row for 32");
    assert!(
        row.contains("| component | 1.0.0 |") && row.contains("| optional |") && row.contains("ADR 0025"),
        "{row}"
    );
    assert!(read("docs/CAPABILITIES.md").contains("| 32 | `text_font` |"));
    let toml = read("docs/capabilities.toml");
    assert!(toml.contains("id = 32\nname = \"text_font\""));
}

#[test]
fn issue_551_adr_0025_records_the_decision_and_the_two_alternatives() {
    let adr = read("docs/adr/0025-text-font.md");
    for needle in [
        "# ADR 0025",
        "capability 32",
        "`text_font`",
        "Lost: text stream 2.0",
        "Lost: the font in the hidden anchor's line style name",
        "never changes layout",
        "never a path, a URL",
        "COMP-30",
        "COMP-31",
    ] {
        assert!(adr.contains(needle), "ADR 0025 does not say {needle:?}");
    }
}

#[test]
fn issue_551_component_streams_lists_32_and_the_two_new_rules() {
    let d = read("docs/COMPONENT_STREAMS.md");
    for needle in ["| 32 | `text_font` |", "| COMP-30 |", "| COMP-31 |", "4,096 faces", "127 bytes"] {
        assert!(d.contains(needle), "docs/COMPONENT_STREAMS.md does not say {needle:?}");
    }
    assert!(!d.contains("The meaning of text and font policy"), "font policy is decided now");
}

#[test]
fn issue_551_security_limits_has_the_ceilings_of_32() {
    let l = read("docs/SECURITY_LIMITS.md");
    let row = l.lines().find(|r| r.starts_with("| 32 `text_font` |")).expect("a row for 32");
    for needle in ["4,096 faces", "2^20 runs", "127 bytes", "`COMP-30`", "`COMP-31`", "`COMP-28`"] {
        assert!(row.contains(needle), "the 32 row does not say {needle:?}: {row}");
    }
}

#[test]
fn issue_551_compatibility_has_the_old_reader_row_and_counts_the_matrix() {
    let d = read("docs/COMPATIBILITY.md");
    assert!(d.contains("| optional text font stream (32, issue 551), not implemented |"));
    assert!(d.contains("none of 14 to 32"));
    let m = read("tests/compat/matrix.txt");
    for case in [
        "case old-reader-text-font-file-open-degraded",
        "case reader-0-1-0-text-font-file-open-degraded",
        "case current-reader-text-font-file-open",
    ] {
        assert!(m.contains(case), "{case}");
    }
}

#[test]
fn issue_551_paint_says_where_the_font_lives_now() {
    let p = read("docs/PAINT.md");
    assert!(!p.contains("Text clipping render modes, and fonts. The stream names no font."));
    assert!(p.contains("32 `text_font`"));
}
