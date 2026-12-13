//! Issue E1.4 (pvec#334): the harness the baseline is taken with. Five warm-ups and thirty runs, the summary
//! rows, the pin columns, the A/A rules, the link profiles with round trips and short reads.
#![allow(missing_docs)]

use pvec_bench::harness::{
    PIN_COLUMNS, Pins, RUNS, SESSIONS, Summary, WARMUPS, aa_rules, measure, pin_csv, strip_pins, summarize,
};
use pvec_bench::progressive_bench::{Arm, LINKS, SHORT_EVERY, completions, completions_short};

fn pins() -> Pins {
    let get = |k: &str| Some(format!("v-{k}"));
    Pins::parse(get).expect("every pin given")
}

#[test]
fn the_counts_are_five_warm_ups_thirty_runs_five_sessions() {
    assert_eq!((WARMUPS, RUNS, SESSIONS), (5, 30, 5));
}

#[test]
fn measure_drops_the_warm_ups_and_keeps_thirty() {
    let mut calls = 0usize;
    let s = measure(|| {
        calls += 1;
        calls as f64
    });
    assert_eq!(calls, 35);
    assert_eq!(s.n, 30);
    // the kept runs are 6..=35
    assert_eq!(s.median, 20.5);
    assert_eq!(s.p95, 34.0);
    assert_eq!(s.p99, 35.0);
    assert!((s.spread - 29.0 / 20.5).abs() < 0.000_000_000_001);
}

#[test]
fn summarize_of_one_sample_has_no_spread() {
    let s = summarize(&[4.0]);
    assert_eq!((s.n, s.median, s.p95, s.p99, s.spread), (1, 4.0, 4.0, 4.0, 0.0));
}

#[test]
fn a_summary_becomes_four_tidy_rows() {
    let s = Summary { n: 3, median: 1.0, p95: 2.0, p99: 3.0, spread: 0.5 };
    let rows = s.metrics("tier0_s");
    let names: Vec<&str> = rows.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(names, ["tier0_s", "tier0_s_p95", "tier0_s_p99", "tier0_s_spread"]);
    assert_eq!(rows.iter().map(|(_, v)| *v).collect::<Vec<_>>(), [1.0, 2.0, 3.0, 0.5]);
}

#[test]
fn the_pins_need_every_field() {
    assert!(Pins::parse(|k| (k != "kernel").then(|| "x".to_string())).is_err());
    assert_eq!(PIN_COLUMNS.len(), 7);
}

#[test]
fn pinning_a_csv_appends_the_columns_and_stripping_undoes_it() {
    let raw = "table,entry,value,note\nstage,a,1.5,n\nstage,b,,m\n";
    let pinned = pin_csv(raw, &pins()).expect("pins");
    let mut lines = pinned.lines();
    assert_eq!(
        lines.next(),
        Some("table,entry,value,note,commit,lock_hash,rustc,features,corpus_digest,kernel,cpu")
    );
    assert_eq!(
        lines.next(),
        Some("stage,a,1.5,n,v-commit,v-lock_hash,v-rustc,v-features,v-corpus_digest,v-kernel,v-cpu")
    );
    assert!(pin_csv(&pinned, &pins()).is_err(), "pinning twice is an error");
    assert_eq!(strip_pins(&pinned), raw);
    assert_eq!(strip_pins(raw), raw);
}

#[test]
fn the_aa_rules_are_the_widest_spread_per_metric() {
    let a = "table,entry,platform,arm,param,metric,value,note\nstage,e,p,x,p95,tier0_s,1.00,\nstage,f,p,x,p95,tier0_s,2.00,\nstage,e,p,x,p95,gap,,n\n";
    let b = "table,entry,platform,arm,param,metric,value,note\nstage,e,p,x,p95,tier0_s,1.10,\nstage,f,p,x,p95,tier0_s,2.02,\nstage,e,p,x,p95,gap,,n\n";
    let toml = aa_rules(&[(a, b)]).expect("rules");
    assert!(toml.contains("[spread]"), "{toml}");
    assert!(toml.contains("\"tier0_s\" = 0.0952"), "{toml}");
    assert!(!toml.contains("gap"), "{toml}");
}

#[test]
fn the_aa_rules_key_a_geometry_case_by_curve_transform_and_budget() {
    let head = "table,entry,platform,curve,transform,budget_px,metric,value,note\n";
    let a = format!("{head}eval,e,p,line,identity,,ns_per_tess,10.0,\neval,e,p,arc,identity,0.5,ns_per_tess,100.0,\n");
    let b = format!("{head}eval,e,p,line,identity,,ns_per_tess,10.0,\neval,e,p,arc,identity,0.5,ns_per_tess,100.0,\n");
    let toml = aa_rules(&[(a.as_str(), b.as_str())]).expect("rules");
    assert!(toml.contains("\"ns_per_tess\" = 0.0000"), "{toml}");
    assert!(!toml.contains("\"budget_px\""), "{toml}");
}

#[test]
fn the_aa_rules_read_a_wide_csv_by_column() {
    let a = "entry,arm,cold_open_ms,note\ne,pvec,1.0,n\n";
    let b = "entry,arm,cold_open_ms,note\ne,pvec,1.2,n\n";
    let toml = aa_rules(&[(a, b)]).expect("rules");
    assert!(toml.contains("\"cold_open_ms\" = 0.1818"), "{toml}");
}

#[test]
fn there_are_three_links_and_a_local_arm_with_round_trips() {
    let names: Vec<&str> = LINKS.iter().map(|a| a.name).collect();
    assert_eq!(names, ["local", "5mbit-100ms", "25mbit-50ms", "100mbit-20ms"]);
    let want = [(5.0, 100.0), (25.0, 50.0), (100.0, 20.0)];
    for (arm, (mbit, rtt)) in LINKS[1..].iter().zip(want) {
        assert_eq!((arm.mbit_per_s, arm.rtt_ms), (Some(mbit), rtt));
    }
    assert_eq!(LINKS[0].mbit_per_s, None);
}

#[test]
fn a_short_answer_costs_one_more_round_trip_and_the_rest_of_the_bytes() {
    let arm = Arm { name: "t", mbit_per_s: Some(8.0), rtt_ms: 100.0 };
    // 8 Mbit/s is 1,000,000 bytes/s. One request of 100,000 bytes: 0.1 s round trip, 0.1 s bytes.
    let plain = completions(&arm, 0.0, &[100_000]);
    assert!((plain[0] - 0.2).abs() < 0.000_000_001);
    // asked short at once: 50,000 bytes arrive at 0.15 s, the re-ask waits 0.1 s and brings the rest by 0.30 s
    let short = completions_short(&arm, 0.0, &[100_000], 1);
    assert!((short[0] - 0.30).abs() < 0.000_000_001, "{short:?}");
    // never short is the plain model
    let sizes = [10_000, 200_000, 3_000, 40_000, 5_000, 60_000, 7_000, 80_000];
    assert_eq!(completions_short(&arm, 0.25, &sizes, 0), completions(&arm, 0.25, &sizes));
    const { assert!(SHORT_EVERY > 1) };
}

#[test]
fn the_aa_rules_take_the_widest_over_all_the_reports() {
    let a1 = "entry,arm,cold_open_ms,note\ne,pvec,1.0,n\n";
    let b1 = "entry,arm,cold_open_ms,note\ne,pvec,1.2,n\n";
    let a2 = "table,entry,platform,arm,param,metric,value,note\nstage,e,p,x,p95,cold_open_ms,1.0,\n";
    let b2 = "table,entry,platform,arm,param,metric,value,note\nstage,e,p,x,p95,cold_open_ms,1.5,\n";
    let toml = aa_rules(&[(a1, b1), (a2, b2)]).expect("rules");
    // 0.5 / 1.25 is the wider of 0.2 / 1.1 and 0.4
    assert!(toml.contains("\"cold_open_ms\" = 0.4000"), "{toml}");
    assert!(aa_rules(&[]).is_err());
}
