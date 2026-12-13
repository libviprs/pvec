//! Issue 351: native and wasm32 reads agree, and wasm32 linear memory stops growing.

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
#[ignore = "needs PVEC_E44_DIR from tools/e44-parity.sh"]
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
