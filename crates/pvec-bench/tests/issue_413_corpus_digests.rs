#![allow(missing_docs)]

use pvec::{PvecReader, Tessellate, TessellationContext, Transform2};
use pvec_bench::Spec;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ENTRIES: [&str; 3] = ["architectural-1e5", "mep-1e5", "industrial-1e5"];
const KINDS: [&str; 7] =
    ["artifact", "entities", "tessellated", "tessellated-exact", "tessellated-libm", "plan", "pick"];

fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h = (*h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
}

#[test]
fn issue_413_the_corpus_entries_up_to_1e5_print_their_digests() {
    let ctx = TessellationContext {
        source_to_map: Transform2::IDENTITY,
        map_to_screen: Transform2::IDENTITY,
        pixel_ratio: 1.0,
        max_screen_error_px: 0.25,
        max_world_error: f64::INFINITY,
        max_segments: 1 << 16,
    };
    for name in ENTRIES {
        let bytes = Spec::named(name).unwrap().artifact().unwrap();
        let mut artifact = 0xcbf2_9ce4_8422_2325u64;
        fnv(&mut artifact, &bytes);
        let len = bytes.len() as u64;
        let (mut head, mut tail) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
        fnv(&mut head, &bytes[..512]);
        fnv(&mut tail, &bytes[bytes.len() - 512..]);
        let curves = PvecReader::open(bytes).unwrap().entities().unwrap();
        assert!(!curves.is_empty(), "{name}");
        let (mut entities, mut tessellated) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
        for (id, curve) in &curves {
            fnv(&mut entities, &id.index().to_le_bytes());
            fnv(&mut entities, format!("{curve:?}").as_bytes());
            match curve.tessellate(&ctx) {
                Ok(t) => {
                    fnv(&mut tessellated, &(t.vertices.len() as u64).to_le_bytes());
                    for v in &t.vertices {
                        fnv(&mut tessellated, &v[0].to_bits().to_le_bytes());
                        fnv(&mut tessellated, &v[1].to_bits().to_le_bytes());
                    }
                }
                Err(e) => fnv(&mut tessellated, format!("{e:?}").as_bytes()),
            }
        }
        if std::env::var_os("PVEC_PRINT_CORPUS").is_some() {
            for (kind, value) in [
                ("artifact", artifact),
                ("entities", entities),
                ("tessellated", tessellated),
                ("length", len),
                ("head", head),
                ("tail", tail),
            ] {
                println!("PVEC_OBS {name}/{kind} {value:#018x}");
            }
        }
    }
}

fn obs(path: &Path) -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = BTreeMap::new();
    for line in text.lines().filter_map(|l| l.strip_prefix("PVEC_OBS ")) {
        let (key, value) = line.split_once(' ').expect("key and value");
        out.insert(key.to_string(), value.to_string());
    }
    for name in ENTRIES {
        for kind in KINDS {
            assert!(
                out.contains_key(&format!("{name}/{kind}")),
                "{} has no {name}/{kind} row",
                path.display()
            );
        }
    }
    out
}

#[test]
#[ignore = "needs PVEC_E413C_DIR from tools/e413-corpus-wasm.sh"]
fn issue_413_corpus_up_to_1e5_agrees_native_and_wasm32_except_fr_libm_and_lz4_bytes() {
    let dir = PathBuf::from(
        std::env::var_os("PVEC_E413C_DIR").expect("PVEC_E413C_DIR: run tools/e413-corpus-wasm.sh"),
    );
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    let names: Vec<String> =
        files.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert!(names.iter().any(|n| n.starts_with("native-")), "no native run in {names:?}");
    assert!(names.iter().any(|n| n.starts_with("wasm-")), "no wasm32 run in {names:?}");
    let runs: Vec<_> = files.iter().map(|f| obs(f)).collect();
    let same_width = ["native-arm64.txt", "native-amd64.txt"];
    for (a, name_a) in runs.iter().zip(&names) {
        for (b, name_b) in runs.iter().zip(&names).filter(|(_, n)| *n > name_a) {
            let differing: Vec<_> = a.keys().filter(|k| a[*k] != b[*k]).collect();
            let rule: &[&str] = if same_width.contains(&name_a.as_str()) && same_width.contains(&name_b.as_str()) {
                &[]
            } else {
                &["/artifact", "/length", "/head", "/tail", "/tessellated", "/tessellated-libm"]
            };
            let unexplained: Vec<_> =
                differing.iter().filter(|k| !rule.iter().any(|r| k.ends_with(r))).collect();
            assert!(unexplained.is_empty(), "{name_b} differs from {name_a} without a named rule: {unexplained:?}");
            eprintln!("{name_b} against {name_a}: differs only in {differing:?}");
        }
    }
}
