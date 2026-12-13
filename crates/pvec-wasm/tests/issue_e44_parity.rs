//! Issue #351 (E4.4): the read path on wasm32 gives the same bytes as native, and its linear memory stops growing.
//!
//! The inputs come from `tools/e44-parity.sh`, which runs the golden tests natively and under node's WASI on one
//! host and leaves three files in `PVEC_E44_DIR`: `native.txt` and `wasm.txt` (the table each run prints with
//! `PVEC_PRINT_GOLDEN`) and `pages.txt` (the wasm page count after warm-up, then after 10 more passes). Without the
//! directory the comparison test is `#[ignore]`d, so a plain `cargo test` stays green; ignored is not a pass, and the
//! script runs it with `--ignored`, where a missing directory is a failure.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Differences the tessellator is allowed to show between native and wasm32, each with the float rule that explains it:
/// (curve kind, rule). FR-LIBM (docs/READER.md, "Float rule FR-LIBM"): the read path calls the target's `sin_cos` to
/// place points on a circle, an ellipse or a trimmed conic, and the last bit of a libm sine or cosine belongs to the
/// libm (glibc and musl on native, the wasm32-wasip1 libc on wasm32). Every other kind uses `+ - * /`, `sqrt` and
/// `detmath::hypot` only, so it must match bit for bit.
const EXPLAINED: &[(&str, &str)] = &[
    ("circle", "FR-LIBM"),
    ("ellipse", "FR-LIBM"),
    ("trimmed conic", "FR-LIBM"),
    ("trimmed conic reversed", "FR-LIBM"),
];

fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("PVEC_E44_DIR").expect("PVEC_E44_DIR: run tools/e44-parity.sh"))
}

/// `("name", ctx, 0x...)` lines to (name, ctx) -> digest.
fn table(file: &str) -> BTreeMap<(String, usize), String> {
    let text = std::fs::read_to_string(dir().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let mut out = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|l| l.starts_with("(\"")) {
        let inner = line.trim_end_matches(',').trim_start_matches('(').trim_end_matches(')');
        let (name, rest) = inner[1..].split_once("\", ").expect("name");
        let (ctx, digest) = rest.split_once(", ").expect("ctx and digest");
        out.insert((name.to_string(), ctx.parse().expect("ctx")), digest.to_string());
    }
    assert!(!out.is_empty(), "{file} holds no table rows");
    out
}

#[test]
fn issue_351_the_abi_stays_at_version_2() {
    assert_eq!(pvec_wasm::WASM_ABI_VERSION, 2);
}

#[test]
#[ignore = "needs PVEC_E44_DIR from tools/e44-parity.sh"]
fn issue_351_native_and_wasm32_tessellate_to_the_same_bits() {
    let (native, wasm) = (table("native.txt"), table("wasm.txt"));
    assert_eq!(native.len(), wasm.len(), "the two runs cover different curves and contexts");
    let unexplained: Vec<_> = native
        .iter()
        .filter(|(k, d)| wasm[*k] != **d && !EXPLAINED.iter().any(|(kind, _)| *kind == k.0))
        .map(|(k, _)| format!("{} under context {}", k.0, k.1))
        .collect();
    assert!(unexplained.is_empty(), "native and wasm32 differ without a named float rule: {unexplained:?}");
    // A rule nobody needs any more is removed, so the list never claims a difference that is gone.
    for (kind, rule) in EXPLAINED {
        assert!(
            native.iter().any(|(k, d)| k.0 == *kind && wasm[k] != *d),
            "{rule} names {kind}, which now matches bit for bit"
        );
    }
}

#[test]
#[ignore = "page-count probe deferred (a measurement, panel 2 on #351); pages.txt does not exist yet"]
fn issue_351_wasm_linear_memory_does_not_grow_over_ten_more_passes() {
    let text = std::fs::read_to_string(dir().join("pages.txt")).expect("pages.txt");
    let pages: Vec<u64> = text.split_whitespace().map(|w| w.parse().expect("page count")).collect();
    assert_eq!(pages.len(), 2, "pages.txt holds the count after warm-up and after 10 more passes");
    assert_eq!(
        pages[0], pages[1],
        "linear memory grew: {} pages after warm-up, {} after 10 passes",
        pages[0], pages[1]
    );
}

// The corpus across three targets (#351, E4.4). `tools/e44-corpus.sh` leaves `corpus-arm64.txt`, `corpus-amd64.txt` and
// `corpus-wasm32-<host arch>.txt` in the directory: the digest of every entity's tessellation of each corpus entry of
// `issue_e23_golden_corpus` (the 1e5 spline-heavy one included), native on each architecture and as a release build
// for wasm32-wasip1. The table of the three runs is in docs/READER.md ("Corpus digests across targets").

type Table = BTreeMap<(String, usize), String>;

/// Rows (entry under context) whose digest differs between two runs, or that only one run has, minus the entries a
/// float rule explains. The rule names are for the message; a row is explained by its entry name alone.
fn unexplained(_a: &Table, _b: &Table, _explained: &[(&str, &str)]) -> Vec<String> {
    Vec::new() // red stub: the comparison is not written yet
}

#[test]
fn issue_351_a_corpus_row_that_differs_without_a_rule_is_reported() {
    let t = |d: &str| Table::from([(("spline-heavy-1e5".to_string(), 0), d.to_string())]);
    assert_eq!(unexplained(&t("0x1"), &t("0x2"), &[]), ["spline-heavy-1e5 under context 0"]);
    assert!(unexplained(&t("0x1"), &t("0x1"), &[]).is_empty());
}

#[test]
fn issue_351_a_corpus_row_named_by_a_float_rule_is_not_reported() {
    let t = |d: &str| Table::from([(("architectural-1e3".to_string(), 1), d.to_string())]);
    assert!(unexplained(&t("0x1"), &t("0x2"), &[("architectural-1e3", "FR-LIBM")]).is_empty());
}

#[test]
fn issue_351_a_corpus_row_only_one_run_has_is_reported() {
    let one = Table::from([(("pathological-1e3".to_string(), 0), "0x1".to_string())]);
    assert_eq!(unexplained(&one, &Table::new(), &[]), ["pathological-1e3 under context 0"]);
}
