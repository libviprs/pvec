#![allow(missing_docs)]

use pvec_bench::Spec;
use pvec_container::compress::{compress, decompress, Codec};
use pvec_container::source::MemorySource;
use pvec_container::{BlockId, ContainerReader, ReaderConfig};
use std::collections::BTreeMap;
use std::path::PathBuf;

const ENTRIES: [&str; 3] = ["architectural-1e5", "mep-1e5", "industrial-1e5"];
#[cfg(target_pointer_width = "64")]
const GOLDEN: (usize, u64) = (0x147fa, 0x256f5d208f1fdb0f);
#[cfg(target_pointer_width = "32")]
const GOLDEN: (usize, u64) = (0x14e29, 0xab359c6e1fdba06c);
const FNV_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h = (*h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn structured(len: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let word = (state % 4096) as u32;
        out.extend_from_slice(&word.to_le_bytes());
        out.extend_from_slice(&(word / 3).to_le_bytes());
        out.extend_from_slice(&[0u8; 8]);
    }
    out.truncate(len);
    out
}

#[test]
fn issue_413_lz4_stores_bytes_that_depend_on_the_pointer_width_and_decode_alike() {
    let input = structured(256 * 1024);
    let stored = compress(Codec::Lz4, &input);
    let mut digest = FNV_BASIS;
    fnv(&mut digest, &stored);
    println!("PVEC_OBS synthetic.c1/stored {:#018x}", stored.len());
    println!("PVEC_OBS synthetic.c1/stored-digest {digest:#018x}");
    assert_eq!(
        decompress(Codec::Lz4, &stored, input.len()).unwrap(),
        input,
        "it decodes to the input on {} bit",
        usize::BITS
    );
    assert_eq!((stored.len(), digest), GOLDEN, "{} bit", usize::BITS);
}

fn rows(name: &str) -> Vec<(String, u64)> {
    let bytes = Spec::named(name).unwrap().artifact().unwrap();
    let reader = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).unwrap();
    let mut groups: BTreeMap<String, (u64, u64, u64, u64)> = BTreeMap::new();
    for (index, entry) in reader.entries().iter().enumerate() {
        let id = BlockId(index as u32);
        let stored = reader.read_stored(id).unwrap();
        let decoded = reader.read_block(id).unwrap();
        let group = groups
            .entry(format!("{name}/k{}.s{}.c{}", entry.kind, entry.subtype, entry.codec))
            .or_insert((0, 0, FNV_BASIS, FNV_BASIS));
        group.0 += 1;
        group.1 += stored.len() as u64;
        fnv(&mut group.2, &stored);
        fnv(&mut group.3, decoded.as_bytes());
    }
    groups
        .into_iter()
        .flat_map(|(key, (blocks, stored, stored_digest, decoded_digest))| {
            [
                (format!("{key}/blocks"), blocks),
                (format!("{key}/stored"), stored),
                (format!("{key}/stored-digest"), stored_digest),
                (format!("{key}/decoded-digest"), decoded_digest),
            ]
        })
        .collect()
}

#[test]
fn issue_413_the_block_groups_of_the_1e5_entries_print_their_digests() {
    if std::env::var_os("PVEC_PRINT_CORPUS").is_none() {
        return;
    }
    for name in ENTRIES {
        for (key, value) in rows(name) {
            println!("PVEC_OBS {key} {value:#018x}");
        }
    }
}

#[test]
#[ignore = "needs PVEC_E413C_DIR from tools/e413-corpus-wasm.sh"]
fn issue_413_only_the_lz4_blocks_are_stored_differently_on_wasm32() {
    let dir = PathBuf::from(
        std::env::var_os("PVEC_E413C_DIR").expect("PVEC_E413C_DIR: run tools/e413-corpus-wasm.sh"),
    );
    let read = |file: &str| -> BTreeMap<String, String> {
        let path = dir.join(file);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .lines()
            .filter_map(|l| l.strip_prefix("PVEC_OBS "))
            .filter_map(|l| l.split_once(' '))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let find = |prefix: &str| {
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(prefix))
            .collect();
        names.sort();
        names.into_iter().next().unwrap_or_else(|| panic!("no {prefix}* file in {}", dir.display()))
    };
    let native = read(&find("blocks-native-"));
    let wasm = read(&find("blocks-wasm-"));
    assert!(!native.is_empty() && native.keys().eq(wasm.keys()), "the two runs list the same groups");
    let lz4 = format!(".c{}/", Codec::Lz4.id());
    let mut stored_differs = Vec::new();
    for (key, value) in &native {
        if key.ends_with("/decoded-digest") || key.ends_with("/blocks") {
            assert_eq!(value, &wasm[key], "{key}: what the block decodes to");
        } else if value != &wasm[key] {
            stored_differs.push(key.clone());
        }
    }
    let not_lz4: Vec<_> = stored_differs.iter().filter(|k| !k.contains(&lz4)).collect();
    assert!(not_lz4.is_empty(), "stored bytes differ outside the LZ4 groups: {not_lz4:?}");
    assert!(!stored_differs.is_empty(), "the LZ4 groups differ, which is the cause");
}
