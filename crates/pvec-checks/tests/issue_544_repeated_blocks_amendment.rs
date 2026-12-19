#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::fs;

fn amendment() -> String {
    let text = fs::read_to_string(repo_root().join("docs/adr/0017-instance-and-transform-storage.md"))
        .expect("ADR 0017");
    let from = text
        .find("## Amendment 2026-12-19: repeated-blocks-1e5, priced")
        .expect("the repeated-blocks amendment");
    let rest = &text[from + 3..];
    let to = rest.find("\n## ").map_or(rest.len(), |i| i + 3);
    text[from..from + to].to_string()
}

#[test]
fn issue_544_the_amendment_carries_the_entry_row_in_bytes_and_ratio() {
    let a = amendment();
    for figure in ["2,210,048", "123,128", "3,112", "17.95", "100,000 leaves"] {
        assert!(a.contains(figure), "no {figure}");
    }
}

#[test]
fn issue_544_the_amendment_prices_the_recorded_script_in_bytes_read_and_time() {
    let a = amendment();
    for figure in ["200 windows", "199 of 200", "43,823,484", "3,001,904", "10,830", "49,362"] {
        assert!(a.contains(figure), "no {figure}");
    }
}

#[test]
fn issue_544_the_amendment_applies_the_reversal_threshold_and_names_what_would_reopen() {
    let a = amendment();
    assert!(a.contains("Decision: the Decision section stands"));
    assert!(a.contains("reversal threshold"));
    assert!(a.contains("libviprs/libviprs#1837"));
    assert!(a.contains("What would reopen it"));
}

#[test]
fn issue_544_the_amendment_counts_the_windows_won_at_a_lines_own_transform_price() {
    let a = amendment();
    for figure in ["100 of 200", "0.96", "9.95 ns"] {
        assert!(a.contains(figure), "no {figure}");
    }
}

#[test]
fn issue_544_the_amendment_rests_on_real_drawings_and_says_bytes_read_is_not_a_reopen_criterion() {
    let a = amendment();
    assert!(a.contains("on real drawings"));
    assert!(a.contains("bytes read is not a reopen criterion"));
}

#[test]
fn issue_544_the_amendment_says_the_48_bytes_and_the_time_column_are_not_measured() {
    let a = amendment();
    assert!(a.contains("not a measured one"));
    assert!(a.contains("It is a model"));
}
