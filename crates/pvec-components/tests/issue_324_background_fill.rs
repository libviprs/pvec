//! Capability 27, `background_fill` (issue 324): hatch records whose paint is "the background". Written before the
//! codec, so every test starts red.
#![allow(missing_docs)]

use pvec_capabilities::{Class, Reader, Registry, Requirement, Version, ids};
use pvec_components::*;

fn s(h: &[u32]) -> BackgroundFillStream {
    BackgroundFillStream { hatches: h.to_vec() }
}

fn rule_of(s: BackgroundFillStream) -> &'static str {
    s.encode().expect_err("refused").rule()
}

#[test]
fn registry_lists_27_as_an_optional_component_at_1_0_0() {
    let r = Registry::v1();
    let c = r.get(ids::BACKGROUND_FILL).expect("27 is registered");
    assert_eq!((c.id.get(), c.name), (27, "background_fill"));
    assert_eq!((c.class, c.requirement), (Class::Component, Requirement::Optional));
    assert_eq!((c.version, c.min_reader), (Version::new(1, 0, 0), Version::new(1, 0, 0)));
}

#[test]
fn it_round_trips_and_answers_lookups() {
    let a = s(&[0, 3, 9]);
    assert_eq!(BackgroundFillStream::decode(&a.encode().unwrap()).unwrap(), a);
    assert!(a.is_background(3) && !a.is_background(4));
}

#[test]
fn the_layout_is_a_count_then_u32_indices() {
    let b = s(&[2, 7]).encode().unwrap();
    assert_eq!(b, vec![2, 0, 0, 0, 2, 0, 0, 0, 7, 0, 0, 0]);
    assert_eq!(s(&[]).encode().unwrap(), vec![0; 4]);
    assert_eq!(BackgroundFillStream::decode(&[0; 4]).unwrap(), s(&[]));
}

#[test]
fn comp_28_for_indices_that_do_not_strictly_ascend() {
    assert_eq!(rule_of(s(&[3, 3])), "COMP-28");
    assert_eq!(rule_of(s(&[4, 2])), "COMP-28");
    let b = [2u32, 5, 5].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
    assert_eq!(BackgroundFillStream::decode(&b).unwrap_err().rule(), "COMP-28");
}

#[test]
fn comp_01_02_03_on_hostile_bytes() {
    assert_eq!(BackgroundFillStream::decode(&[1, 0]).unwrap_err().rule(), "COMP-01");
    // a count that claims more indices than the bytes hold
    assert_eq!(BackgroundFillStream::decode(&[3, 0, 0, 0, 1, 0, 0, 0]).unwrap_err().rule(), "COMP-01");
    let mut b = s(&[1]).encode().unwrap();
    b.push(0);
    assert_eq!(BackgroundFillStream::decode(&b).unwrap_err().rule(), "COMP-02");
    // over 2^20 on the way in and on the way out, without reading further
    assert_eq!(BackgroundFillStream::decode(&0x0010_0001u32.to_le_bytes()).unwrap_err().rule(), "COMP-03");
    assert_eq!(BackgroundFillStream::decode(&u32::MAX.to_le_bytes()).unwrap_err().rule(), "COMP-03");
    assert_eq!(rule_of(BackgroundFillStream { hatches: (0..=(1u32 << 20)).collect() }), "COMP-03");
    assert!(BackgroundFillStream { hatches: (0..(1u32 << 20)).collect() }.encode().is_ok());
}

#[test]
fn comp_22_each_index_names_a_solid_hatch_record() {
    let a = s(&[0, 2]);
    assert_eq!(a.validate(3, |_| true), Ok(()));
    // past the hatch stream
    assert_eq!(a.validate(2, |_| true).unwrap_err().rule(), "COMP-22");
    // a gradient or tiling record is not a solid one
    assert_eq!(a.validate(3, |h| h != 2).unwrap_err().rule(), "COMP-22");
}

#[test]
fn it_is_framed_with_the_registry_version_and_an_older_reader_skips_it_by_length() {
    let r = Registry::v1();
    let framed = s(&[1, 2]).into_stream(&r).unwrap();
    assert_eq!((framed.capability, framed.version), (ids::BACKGROUND_FILL, Version::new(1, 0, 0)));
    let set = encode_streams(&[framed]).unwrap();
    let knows = Reader { version: Version::new(1, 4, 0), implemented: vec![ids::BACKGROUND_FILL] };
    let opened = read_streams(&set, &r, &knows).unwrap();
    assert_eq!(BackgroundFillStream::decode(&opened.streams[0].payload).unwrap(), s(&[1, 2]));
    // old_reader_skips_27: the hatch record keeps its own white, the reader draws white
    let old = Reader { version: Version::new(1, 3, 0), implemented: vec![ids::HATCH] };
    let opened = read_streams(&set, &r, &old).unwrap();
    assert!(opened.streams.is_empty());
    assert_eq!(opened.skipped[0].reason, SkipReason::NotImplemented);
}
