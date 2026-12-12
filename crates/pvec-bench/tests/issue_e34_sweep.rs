//! Issue E3.4 (pvec#344) step 1: the leaf size, sub-block, codec, coalescing and directory sweep. The table has every
//! arm for every entry, the shipped point is marked, the model is internally consistent, and the Pareto document
//! names the entries and says where the numbers it does not hold come from. Red until the sweep is committed.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const HEADER: &str = "entry,platform,leaf,sub_kib,codec,gap_kib,cap_mib,dir,shipped,vp_bytes_total,vp_bytes_p95,vp_ranges_total,vp_ranges_p95,vp_rounds_mean,decoded_peak,decoded_total,open_bytes,tier0_bytes,first_paint_bytes,tier0_s_5,tier0_s_25,tier0_s_100,refine_s_5,refine_s_25,refine_s_100,file_bytes,decode_s,decoded_p95";
const LEAVES: [&str; 4] = ["4096", "8192", "16384", "32768"];
const SUBS: [&str; 4] = ["0", "64", "128", "256"];
const CODECS: [&str; 4] = ["lz4", "deflate6", "zstd3", "zstd9"];
const GAPS: [&str; 2] = ["64", "256"];
const CAPS: [&str; 2] = ["4", "16"];
const DIRS: [&str; 2] = ["whole", "paged"];
/// The entries of the layout benchmark, which is the corpus of today.
const ENTRIES: [&str; 9] = [
    "pathological-1e3",
    "architectural-1e3",
    "architectural-1e5",
    "mep-1e5",
    "industrial-1e5",
    "huge-coordinate-1e5",
    "spline-heavy-1e5",
    "architectural-1e6",
    "spline-heavy-1e6",
];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn csv() -> String {
    fs::read_to_string(repo().join("docs/bench/leaf-sweep.csv")).expect("docs/bench/leaf-sweep.csv")
}

fn doc() -> String {
    fs::read_to_string(repo().join("docs/bench/LEAF-SWEEP.md")).expect("docs/bench/LEAF-SWEEP.md")
}

/// The rows by their arm: entry, leaf, sub, codec, gap, cap, dir.
fn table(text: &str) -> BTreeMap<Vec<String>, Vec<String>> {
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some(HEADER), "the header names every column");
    let mut out = BTreeMap::new();
    for l in lines {
        let f: Vec<String> = l.split(',').map(str::to_string).collect();
        assert_eq!(f.len(), 28, "28 columns: {l}");
        let arm = vec![
            f[0].clone(),
            f[2].clone(),
            f[3].clone(),
            f[4].clone(),
            f[5].clone(),
            f[6].clone(),
            f[7].clone(),
        ];
        assert!(out.insert(arm, f).is_none(), "an arm is in the table once: {l}");
    }
    out
}

fn num(row: &[String], col: usize) -> f64 {
    row[col].parse().unwrap_or_else(|_| panic!("a number in column {col}: {row:?}"))
}

#[test]
fn the_table_has_every_arm_of_every_entry() {
    let t = table(&csv());
    for e in ENTRIES {
        for l in LEAVES {
            for s in SUBS {
                for c in CODECS {
                    for g in GAPS {
                        for p in CAPS {
                            for d in DIRS {
                                let arm = [e, l, s, c, g, p, d].map(String::from).to_vec();
                                assert!(t.contains_key(&arm), "missing arm {arm:?}");
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(t.len(), ENTRIES.len() * 4 * 4 * 4 * 2 * 2 * 2, "no arm beyond the grid");
}

#[test]
fn the_shipped_point_is_marked_once_per_entry() {
    let t = table(&csv());
    for e in ENTRIES {
        let marked: Vec<_> = t.values().filter(|r| r[0] == e && r[8] == "1").collect();
        assert_eq!(marked.len(), 1, "{e}: one shipped arm");
        let r = marked[0];
        // Today: 32,768 entities a leaf, one block, deflate for the hot blocks, gap 64 KiB, request cap 16 MiB, whole directory.
        assert_eq!(
            [&r[2], &r[3], &r[4], &r[5], &r[6], &r[7]],
            ["32768", "0", "deflate6", "64", "16", "whole"],
            "{e}: the shipped arm is today's configuration"
        );
    }
}

#[test]
fn the_model_agrees_with_itself() {
    let t = table(&csv());
    for (arm, r) in &t {
        // Bytes and ranges are measured, the decode time is not: it waits for the bench queue.
        assert!(
            num(r, 9) > 0.0 && num(r, 11) > 0.0 && num(r, 17) > 0.0,
            "{arm:?}: bytes and ranges are there"
        );
        assert!(num(r, 27) <= num(r, 14), "{arm:?}: the p95 of a viewport decodes at most the peak");
        assert!(
            r[26].is_empty() || r[26].parse::<f64>().is_ok_and(|x| x >= 0.0),
            "{arm:?}: decode_s is empty (not timed) or a number of seconds"
        );
        assert!(num(r, 10) <= num(r, 9), "{arm:?}: the p95 of a viewport is at most the total of 200");
        assert!(num(r, 18) >= num(r, 16), "{arm:?}: first paint reads at least the open bytes");
        assert!(num(r, 25) >= num(r, 17), "{arm:?}: the file holds Tier 0");
        for (c5, c25, c100) in [(19, 20, 21), (22, 23, 24)] {
            assert!(
                num(r, c5) >= num(r, c25) && num(r, c25) >= num(r, c100),
                "{arm:?}: a faster link is not slower"
            );
        }
        // The same viewport touches the same blocks whatever the codec, so decoded bytes agree across codecs.
        let twin = [&arm[0], &arm[1], &arm[2], &"lz4".to_string(), &arm[4], &arm[5], &arm[6]]
            .map(|s| s.clone())
            .to_vec();
        assert_eq!(r[15], t[&twin][15], "{arm:?}: decoded bytes do not depend on the codec");
    }
}

#[test]
fn sub_blocks_decode_no_more_than_whole_leaves() {
    let t = table(&csv());
    for (arm, r) in &t {
        if arm[2] == "0" {
            continue;
        }
        let whole = [&arm[0], &arm[1], &"0".to_string(), &arm[3], &arm[4], &arm[5], &arm[6]]
            .map(|s| s.clone())
            .to_vec();
        assert!(num(r, 15) <= num(&t[&whole], 15), "{arm:?}: sub-blocks decode a subset of the leaf");
    }
}

#[test]
fn a_paged_directory_opens_no_larger_than_a_whole_one() {
    let t = table(&csv());
    for (arm, r) in &t {
        if arm[6] != "paged" {
            continue;
        }
        let whole = [&arm[0], &arm[1], &arm[2], &arm[3], &arm[4], &arm[5], &"whole".to_string()]
            .map(|s| s.clone())
            .to_vec();
        // A directory of one leaf has nothing to page, so the two open alike there.
        assert!(num(r, 16) <= num(&t[&whole], 16), "{arm:?}: paged opens with no more bytes");
        if arm[0] == "architectural-1e6" {
            assert!(num(r, 16) < num(&t[&whole], 16), "{arm:?}: paged opens with fewer bytes");
        }
    }
}

#[test]
fn the_pareto_document_names_every_entry_the_shipped_point_and_the_open_items() {
    let d = doc();
    for e in ENTRIES {
        assert!(d.contains(&format!("### {e}")), "{e}: a Pareto table");
    }
    assert!(d.matches("shipped (").count() >= ENTRIES.len(), "the shipped point is marked in every table");
    for needle in ["bench queue", "#332", "decode time", "Tier 0 is modelled", "pvec-e344-sweep"] {
        assert!(d.contains(needle), "the document says: {needle}");
    }
}
