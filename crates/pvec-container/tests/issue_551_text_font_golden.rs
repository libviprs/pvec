#![allow(missing_docs)]

use pvec_capabilities::{CapabilityId, Reader, Registry, Version, ids};
use pvec_components::*;
use pvec_container::directory::BlockKind;
use pvec_container::negotiate::ReaderCapabilities;
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterConfig};
use pvec_container::{Bounds, LengthUnit, Metadata};
use pvec_entity::EntityId;
use std::path::PathBuf;

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/compat/blueprint-mix-32-text-font.pvec")
}

fn text() -> TextStream {
    let labels = ["A", "B", "C", "PLAN", "1", "2", "NOTE", "GRID A", "GRID B", "GRID C", "GRID D", "SCALE"];
    TextStream {
        records: labels
            .iter()
            .enumerate()
            .map(|(i, label)| TextRecord {
                entity: EntityId::new(1 + i as u32 % 7).unwrap(),
                x: 40.0 + 40.0 * i as f64,
                y: 700.0,
                height: 9.0,
                rotation: 0.0,
                text: (*label).into(),
            })
            .collect(),
    }
}

fn fonts() -> TextFontStream {
    let face = |bold, italic, narrow, name: &str| FontFace {
        class: FontClass::Sans,
        bold,
        italic,
        narrow,
        weight: 0,
        width: 0,
        name: name.into(),
    };
    let run = |first, count, face| FontRun { first, count, face };
    TextFontStream {
        faces: vec![
            face(false, false, true, "ArialNarrow"),
            face(false, false, false, "ArialMT"),
            face(false, true, false, "Arial-ItalicMT"),
            FontFace { weight: 700, width: 75, ..face(true, false, true, "ArialNarrow-Bold") },
        ],
        runs: vec![run(0, 3, 0), run(3, 1, 1), run(5, 2, 2), run(7, 4, 3), run(11, 1, 0)],
    }
}

fn written() -> Vec<u8> {
    let registry = Registry::v1();
    let mut w = ContainerWriter::new(WriterConfig {
        unit: LengthUnit::Metre,
        metadata: Metadata {
            producer_id: "pvec-blueprint-mix-corpus".into(),
            producer_version: "0".into(),
            corpus_revision: None,
        },
        bounds: None,
        capabilities: Vec::new(),
    });
    for n in 1..=7u32 {
        let (x, y) = (40.0 * f64::from(n), 100.0 + 60.0 * f64::from(n));
        let pts = [[x, y], [x + 300.0, y], [x + 300.0, y + 40.0], [x, y + 40.0], [x, y]];
        let bounds = Bounds { min: [x, y], max: [x + 300.0, y + 40.0] };
        w.push_polyline(EntityMeta { id: EntityId::new(n).unwrap(), style: 0, cell: 0, bounds }, &pts)
            .expect("a polyline");
    }
    w.push_stream(text().into_stream(&registry).unwrap()).expect("the text stream");
    w.push_stream(fonts().into_stream(&registry).unwrap()).expect("the text_font stream");
    w.finish().expect("the file")
}

fn open(bytes: &[u8], capabilities: ReaderCapabilities) -> ContainerReader<MemorySource<Vec<u8>>> {
    let mut cfg = ReaderConfig::default();
    cfg.capabilities = capabilities;
    ContainerReader::open(MemorySource::new(bytes.to_vec()), cfg).expect("the file opens")
}

fn blocks(reader: &ContainerReader<MemorySource<Vec<u8>>>, kinds: &[BlockKind]) -> Vec<Vec<u8>> {
    reader
        .entries()
        .iter()
        .enumerate()
        .filter(|(_, e)| e.block_kind().is_some_and(|k| kinds.contains(&k)))
        .map(|(i, _)| reader.read_block(BlockId(i as u32)).unwrap().as_bytes().to_vec())
        .collect()
}

fn old_capabilities() -> ReaderCapabilities {
    let mut caps = ReaderCapabilities::v1().without(CapabilityId::new(32));
    caps.version = Version::new(1, 6, 0);
    caps
}

#[test]
fn issue_551_the_golden_file_is_what_this_test_writes() {
    let want = written();
    if std::env::var_os("PVEC_BLESS_FIXTURE").is_some() {
        std::fs::write(golden_path(), &want).unwrap();
    }
    let have = std::fs::read(golden_path())
        .expect("tests/compat/blueprint-mix-32-text-font.pvec: write it with PVEC_BLESS_FIXTURE=1");
    assert!(have == want, "blueprint-mix-32-text-font.pvec is not what this test writes: bless it again");
}

#[test]
fn issue_551_a_current_reader_gets_the_text_and_its_fonts_back() {
    let bytes = std::fs::read(golden_path()).expect("the golden is checked in");
    let reader = open(&bytes, ReaderCapabilities::v1());
    assert!(reader.partial_open().is_none(), "a current reader skips nothing");
    let set = blocks(&reader, &[BlockKind::Components]).remove(0);
    let current = Reader { version: Version::new(1, 7, 0), implemented: vec![ids::TEXT, ids::TEXT_FONT] };
    let opened = read_streams(&set, &Registry::v1(), &current).unwrap();
    assert!(opened.skipped.is_empty());
    let caps: Vec<CapabilityId> = opened.streams.iter().map(|s| s.capability).collect();
    assert_eq!(caps, vec![ids::TEXT, ids::TEXT_FONT]);
    let text_read = TextStream::decode(&opened.streams[0].payload).unwrap();
    let fonts_read = TextFontStream::decode(&opened.streams[1].payload).unwrap();
    assert_eq!((&text_read, &fonts_read), (&text(), &fonts()));
    fonts_read.validate(&text_read).expect("every run names records the text stream has");
}

#[test]
fn issue_551_a_1_6_0_reader_opens_it_degraded_with_the_same_geometry_and_text() {
    let bytes = std::fs::read(golden_path()).expect("the golden is checked in");
    let current = open(&bytes, ReaderCapabilities::v1());
    let old = open(&bytes, old_capabilities());
    assert!(old.partial_open().is_some(), "a 1.6.0 reader opens the file degraded");
    let geometry = [BlockKind::Hot, BlockKind::Records, BlockKind::Arena];
    assert_eq!(blocks(&old, &geometry), blocks(&current, &geometry), "the geometry is the same bytes");
    let set = blocks(&old, &[BlockKind::Components]).remove(0);
    let reader = Reader { version: Version::new(1, 6, 0), implemented: vec![ids::TEXT] };
    let opened = read_streams(&set, &Registry::v1(), &reader).unwrap();
    assert_eq!(opened.streams.len(), 1);
    assert_eq!(TextStream::decode(&opened.streams[0].payload).unwrap(), text(), "the text keeps every byte");
    assert_eq!(opened.skipped.len(), 1);
    assert_eq!(opened.skipped[0].reason, SkipReason::NotImplemented);
}
