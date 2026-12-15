#![allow(missing_docs)]

mod support;

use pvec_capabilities::{CapabilityId, Declared, Registry, Requirement, Version};
use pvec_container::integrity::Integrity;
use pvec_container::negotiate::{CAPABILITY_OWNED_KINDS, Outcome, ReaderCapabilities, negotiate};
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::RawBlock;
use support::art::{self, Art, SEALED, rebuild};
use support::fixtures::mixed;

fn file(declare_31: bool, capability_on_block: u16) -> Art {
    let base = art::from_input_with(&mixed(), SEALED);
    rebuild(&base, Integrity::Full, |m, blocks| {
        if declare_31 {
            let id = CapabilityId::new(31);
            m.capabilities.push(Declared {
                id,
                requirement: Requirement::Required,
                version: Version::new(1, 0, 0),
            });
            m.capabilities.sort_by_key(|d| d.id);
        }
        blocks.push(RawBlock {
            kind: 18,
            subtype: 0,
            cell: 0,
            count: 1,
            bounds: None,
            flags: 0,
            codec: 0,
            capability: capability_on_block,
            uncompressed_length: 64,
            stored: vec![0u8; 64],
        });
    })
}

#[test]
fn issue_488_v1_refuses_a_file_that_declares_capability_31_required_naming_31() {
    let f = file(true, 31);
    let Outcome::Refuse(refusal) = negotiate(&f.manifest, &f.entries, &ReaderCapabilities::v1()) else {
        panic!("a reader of this build accepted a file that declares the withdrawn capability 31");
    };
    assert_eq!(refusal.rule(), "NEGOTIATE-01");
    assert!(refusal.to_string().contains("id 31"), "{refusal}");
}

#[test]
fn issue_488_the_open_refuses_before_any_block_is_read() {
    let f = file(true, 31);
    let err =
        ContainerReader::open(MemorySource::new(f.bytes), ReaderConfig::default()).err().expect("refused");
    assert_eq!(err.rule(), "NEGOTIATE-01");
}

#[test]
fn issue_488_a_kind_18_block_without_capability_31_is_an_owned_kind_mismatch() {
    let f = file(false, 0);
    let Outcome::Refuse(refusal) = negotiate(&f.manifest, &f.entries, &ReaderCapabilities::v1()) else {
        panic!("a kind 18 block with no owner was accepted");
    };
    assert_eq!(refusal.rule(), "NEGOTIATE-06");
}

#[test]
fn issue_488_kind_18_stays_bound_to_the_retired_id_so_it_is_never_handed_out_again() {
    assert!(CAPABILITY_OWNED_KINDS.contains(&(18, "leaf_subblocks", CapabilityId::new(31))));
    let registry = Registry::v1();
    assert!(registry.is_retired(CapabilityId::new(31)));
    assert!(registry.get(CapabilityId::new(31)).is_none());
}
