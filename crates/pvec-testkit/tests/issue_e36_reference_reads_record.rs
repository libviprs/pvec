//! Issue #346 (E3.6): the reference reader reads a file that carries a source revision record and hands the
//! record back, so the oracle does not refuse every artifact libviprs writes with one.

use pvec_components::SourceRevision;
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig};
use pvec_container::{Bounds, LengthUnit, Metadata};
use pvec_entity::EntityId;
use pvec_testkit::reference::read;

fn file(revision: Option<&SourceRevision>) -> Vec<u8> {
    let mut w = ContainerWriter::new(WriterConfig {
        unit: LengthUnit::Millimetre,
        metadata: Metadata {
            producer_id: "issue-346".into(),
            producer_version: "0".into(),
            corpus_revision: None,
        },
        bounds: None,
        capabilities: Vec::new(),
    });
    for id in 0..3u32 {
        let y = f64::from(id);
        let bounds = Bounds { min: [0.0, y], max: [5.0, y + 1.0] };
        let meta = EntityMeta { id: EntityId::new(id).unwrap(), style: 0, cell: 0, bounds };
        w.push_line(meta, [0.0, y], [5.0, y + 1.0]).unwrap();
    }
    if let Some(r) = revision {
        w.source_revision(r).unwrap();
    }
    w.finish().unwrap()
}

#[test]
fn a_file_with_a_source_revision_record_reads_and_gives_the_record_back() {
    let rev = SourceRevision {
        source_digest: [7; 32],
        source_length: 1234,
        producer_params: [8; 32],
        source_kind: 2,
        label: "plan.dwg".into(),
    };
    let a = read(&file(Some(&rev))).expect("the oracle reads a file with a record");
    let b = read(&file(None)).unwrap();
    assert_eq!(a.source_revision, Some(rev));
    assert_eq!(b.source_revision, None);
    assert_eq!(a.entities, b.entities, "the record changes no entity");
}
