//! Issue #351 (E4.4), wasm32 against native.

use std::collections::BTreeMap;
use std::path::PathBuf;

const EXPLAINED: &[(&str, &str)] = &[
    ("circle", "FR-LIBM"),
    ("ellipse", "FR-LIBM"),
    ("trimmed conic", "FR-LIBM"),
    ("trimmed conic reversed", "FR-LIBM"),
];

fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("PVEC_E44_DIR").expect("PVEC_E44_DIR: run tools/e44-parity.sh"))
}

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


type Table = BTreeMap<(String, usize), String>;

fn unexplained(a: &Table, b: &Table, explained: &[(&str, &str)]) -> Vec<String> {
    let rows: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
    rows.into_iter()
        .filter(|k| a.get(*k) != b.get(*k) && !explained.iter().any(|(row, _)| *row == k.0))
        .map(|k| format!("{} under context {}", k.0, k.1))
        .collect()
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

const CORPUS_EXPLAINED: &[(&str, &str)] = &[
    ("architectural-1e3", "FR-LIBM"),
    ("architectural-1e3 FR-LIBM", "FR-LIBM"),
    ("spline-heavy-1e5", "FR-LIBM"),
    ("spline-heavy-1e5 FR-LIBM", "FR-LIBM"),
];

#[test]
#[ignore = "needs PVEC_E44_DIR with corpus-arm64.txt, corpus-amd64.txt and corpus-wasm32-*.txt from tools/e44-corpus.sh"]
fn issue_351_the_corpus_digests_agree_across_arm64_amd64_and_wasm32_except_fr_libm() {
    let arm64 = table("corpus-arm64.txt");
    let amd64 = table("corpus-amd64.txt");
    assert_eq!(arm64.len(), 18, "three entries, two contexts, whole entry plus exact plus FR-LIBM");
    assert_eq!(unexplained(&arm64, &amd64, &[]), Vec::<String>::new(), "arm64 against amd64");
    let mut wasm = 0;
    for file in ["corpus-wasm32-arm64.txt", "corpus-wasm32-amd64.txt"] {
        if !dir().join(file).exists() {
            continue;
        }
        wasm += 1;
        let w = table(file);
        assert_eq!(unexplained(&arm64, &w, CORPUS_EXPLAINED), Vec::<String>::new(), "arm64 against {file}");
        for (row, rule) in CORPUS_EXPLAINED {
            assert!(
                arm64.iter().any(|(k, d)| k.0 == *row && w[k] != *d),
                "{rule} names {row}, which now matches bit for bit in {file}"
            );
        }
    }
    assert!(wasm > 0, "no corpus-wasm32-*.txt in PVEC_E44_DIR");
    if wasm == 2 {
        assert_eq!(
            unexplained(&table("corpus-wasm32-arm64.txt"), &table("corpus-wasm32-amd64.txt"), &[]),
            Vec::<String>::new(),
            "the wasm32 build run on arm64 against on amd64: the module is the same, so no difference at all"
        );
    }
}
