#![allow(missing_docs)]

mod support;

use pvec_capabilities::CapabilityId;
use pvec_container::compress::Codec;
use pvec_container::directory::BlockKind;
use pvec_container::identity::{Keyed, carry};
use pvec_container::manifest::Bounds;
use pvec_container::negotiate::{Outcome, ReaderCapabilities, negotiate};
use pvec_container::reader::{BlockId, ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::subblocks::{
    LEAF_SUBBLOCKS_KIND, SubBlockPart, TABLE_ENTRY_LEN, TABLE_HEADER_LEN, encode, parse_table,
};
use pvec_container::writer::ContainerWriter;
use support::art::{self, Art, SEALED};
use support::config;
use support::fixtures::mixed;

fn written(target: Option<u32>) -> Vec<u8> {
    let mut w = mixed().load(&[]).expect("the fixture loads");
    if let Some(bytes) = target {
        w.leaf_subblock_bytes(bytes);
    }
    w.finish().expect("the fixture writes")
}

fn open(bytes: Vec<u8>) -> ContainerReader<MemorySource<Vec<u8>>> {
    ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).expect("the artifact opens")
}

fn two_parts() -> Vec<u8> {
    let bounds = Bounds { min: [0.0, 0.0], max: [1.0, 1.0] };
    let parts = [
        SubBlockPart { count: 1, bounds, decoded: vec![1; 64] },
        SubBlockPart { count: 2, bounds, decoded: vec![2; 64] },
    ];
    encode(Codec::None, &parts).unwrap()
}

fn rule_of(bytes: &[u8]) -> &'static str {
    parse_table(bytes, bytes.len() as u32).expect_err("the table is refused").rule()
}

#[test]
fn the_default_writer_declares_no_capability_31_and_writes_no_block_of_kind_18() {
    let art = Art::new(written(None));
    assert!(art.entries.iter().all(|e| e.kind != LEAF_SUBBLOCKS_KIND));
    assert!(art.manifest.capabilities.iter().all(|d| d.id != CapabilityId::new(31)));
    assert_eq!(written(None), written(None));
}

#[test]
fn the_option_writes_one_block_of_kind_18_for_each_leaf_and_hot_type_under_capability_31() {
    let art = Art::new(written(Some(256)));
    assert!(art.entries.iter().all(|e| e.kind != BlockKind::Hot.id()));
    let leaves: Vec<_> = art.entries.iter().filter(|e| e.kind == LEAF_SUBBLOCKS_KIND).collect();
    assert!(!leaves.is_empty());
    assert!(leaves.iter().all(|e| e.capability == 31));
    assert!(art.manifest.capabilities.iter().any(|d| d.id == CapabilityId::new(31)));
}

#[test]
fn a_leaf_of_many_entities_is_split_and_the_sub_blocks_hold_every_entity_once() {
    let reader = open(written(Some(256)));
    let mut ids = Vec::new();
    let mut split = false;
    for id in reader.leaf_subblock_blocks() {
        let entry = reader.entries()[id.0 as usize];
        let table = reader.subblock_table(id).expect("the table reads");
        split |= table.entries.len() > 1;
        assert_eq!(table.entries.iter().map(|e| e.count).sum::<u32>(), entry.count);
        for (i, part) in table.entries.iter().enumerate() {
            let block = reader.read_subblock(id, &table, i).expect("a sub-block reads");
            let view = block.hot().expect("a sub-block is a hot block");
            assert_eq!(view.len(), part.count as usize);
            assert!(part.bounds.min[0] >= entry.bounds.unwrap().min[0]);
            ids.extend_from_slice(view.entity_ids());
        }
    }
    assert!(split, "256 bytes is far below a leaf of the fixture");
    let mut once = ids.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), ids.len());
    assert_eq!(ids.len(), 120);
}

#[test]
fn a_reader_without_capability_31_refuses_the_file_with_negotiate_01() {
    let art = Art::new(written(Some(256)));
    let old = ReaderCapabilities::v1().without(CapabilityId::new(31));
    match negotiate(&art.manifest, &art.entries, &old) {
        Outcome::Refuse(refusal) => assert_eq!(refusal.rule(), "NEGOTIATE-01"),
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(negotiate(&art.manifest, &art.entries, &ReaderCapabilities::v1()), Outcome::Open);
}

#[test]
fn a_flipped_byte_in_a_sub_block_is_refused_by_its_checksum_alone() {
    let mut bytes = written(Some(256));
    let reader = open(bytes.clone());
    let id = reader.leaf_subblock_blocks()[0];
    let entry = reader.entries()[id.0 as usize];
    let table = reader.subblock_table(id).unwrap();
    let last = table.entries.len() - 1;
    let at = entry.offset as usize + table.entries[last].offset as usize;
    bytes[at + 4] ^= 0xFF;
    let reader = open(bytes);
    let table = reader.subblock_table(id).unwrap();
    match reader.read_subblock(id, &table, last) {
        Err(ReadError::Layout { rule, .. }) => assert_eq!(rule, "SUBBLK-08"),
        other => panic!("expected SUBBLK-08, got {other:?}"),
    }
    assert!(reader.read_subblock(id, &table, 0).is_ok());
}

#[test]
fn a_block_that_is_not_a_leaf_is_refused_as_one() {
    let reader = open(written(Some(256)));
    let other = (0..reader.entries().len() as u32)
        .map(BlockId)
        .find(|id| reader.entries()[id.0 as usize].kind != LEAF_SUBBLOCKS_KIND)
        .expect("the fixture has other blocks");
    assert!(reader.subblock_table(other).is_err());
}

#[test]
fn a_table_of_two_sub_blocks_round_trips() {
    let bytes = two_parts();
    let table = parse_table(&bytes, bytes.len() as u32).unwrap();
    assert_eq!(table.entries.len(), 2);
    assert_eq!(table.entries[1].count, 2);
}

#[test]
fn a_count_of_zero_or_past_the_ceiling_or_past_the_block_is_refused_before_anything_is_sized_by_it() {
    for declared in [0u32, 65_537, u32::MAX, 100] {
        let mut bytes = two_parts();
        bytes[..4].copy_from_slice(&declared.to_le_bytes());
        assert!(["SUBBLK-01", "SUBBLK-02"].contains(&rule_of(&bytes)), "{declared}");
    }
    assert_eq!(rule_of(&[1, 0, 0]), "SUBBLK-01");
}

#[test]
fn a_reserved_byte_or_an_unknown_codec_is_refused() {
    let mut bytes = two_parts();
    bytes[6] = 1;
    assert_eq!(rule_of(&bytes), "SUBBLK-03");
    let mut bytes = two_parts();
    bytes[4] = 99;
    assert_eq!(rule_of(&bytes), "SUBBLK-03");
}

#[test]
fn an_entry_that_starts_in_the_table_leaves_the_block_or_overlaps_the_one_before_is_refused() {
    let at = |i: usize| TABLE_HEADER_LEN + i * TABLE_ENTRY_LEN;
    let mut inside = two_parts();
    inside[at(0)..at(0) + 4].copy_from_slice(&8u32.to_le_bytes());
    assert_eq!(rule_of(&inside), "SUBBLK-04");
    let mut past = two_parts();
    past[at(1) + 4..at(1) + 8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(rule_of(&past), "SUBBLK-04");
    let mut overlap = two_parts();
    let first = u32::from_le_bytes(overlap[at(0)..at(0) + 4].try_into().unwrap());
    overlap[at(1)..at(1) + 4].copy_from_slice(&(first + 1).to_le_bytes());
    assert_eq!(rule_of(&overlap), "SUBBLK-04");
}

#[test]
fn bounds_that_are_not_finite_or_not_ordered_and_a_zero_count_are_refused() {
    let at = |i: usize| TABLE_HEADER_LEN + i * TABLE_ENTRY_LEN;
    let mut nan = two_parts();
    nan[at(0) + 16..at(0) + 24].copy_from_slice(&f64::NAN.to_le_bytes());
    assert_eq!(rule_of(&nan), "SUBBLK-05");
    let mut inverted = two_parts();
    inverted[at(1) + 16..at(1) + 24].copy_from_slice(&5.0f64.to_le_bytes());
    assert_eq!(rule_of(&inverted), "SUBBLK-05");
    let mut empty = two_parts();
    empty[at(0) + 12..at(0) + 16].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(rule_of(&empty), "SUBBLK-05");
}

#[test]
fn a_sub_block_stored_as_it_is_with_two_lengths_is_refused() {
    let at = TABLE_HEADER_LEN;
    let mut bytes = two_parts();
    bytes[at + 8..at + 12].copy_from_slice(&65u32.to_le_bytes());
    assert_eq!(rule_of(&bytes), "SUBBLK-06");
}

#[test]
fn an_embedded_id_map_and_leaf_sub_blocks_share_one_artifact_and_both_read_back() {
    let keys: Vec<Vec<u8>> = (0..300u32).map(|i| format!("h{i:07}").into_bytes()).collect();
    let keyed: Vec<Keyed<'_>> = keys.iter().map(|key| Keyed { key, digest: 1 }).collect();
    let (table, map) = carry(7, b"lineage", None, &keyed).unwrap();
    let mut w = ContainerWriter::with_options(config(&[], None), SEALED);
    for i in 0..300u32 {
        let f = f64::from(i);
        w.push_line(art::unit_meta(i, 0), [f, 0.0], [f + 1.0, 2.0]).unwrap();
    }
    w.identity(table).unwrap();
    w.identity_map(map.clone());
    w.leaf_subblock_bytes(256);
    let bytes = w.finish().expect("the artifact with both writes");
    let art = Art::new(bytes.clone());
    assert!(art.entries.iter().any(|e| e.kind == 17 && e.capability == 30));
    assert!(art.entries.iter().any(|e| e.kind == LEAF_SUBBLOCKS_KIND && e.capability == 31));
    assert_eq!(negotiate(&art.manifest, &art.entries, &ReaderCapabilities::v1()), Outcome::Open);
    let reader = open(bytes);
    let mut kept = Vec::new();
    assert_eq!(reader.identity_map_to(&mut kept).unwrap(), Some(map.len() as u64));
    assert_eq!(kept, map);
    let held: u32 =
        reader.leaf_subblock_blocks().iter().map(|id| reader.entries()[id.0 as usize].count).sum();
    assert_eq!(held, 300);
}
