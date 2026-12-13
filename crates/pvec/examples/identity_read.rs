#![allow(missing_docs)]

use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::ReadAtSource;
use pvec_entity::{EntityId, StableId};
use std::time::Instant;

#[path = "support/files.rs"]
mod files;

use files::{FileAt, peak_rss_kib};

fn main() {
    let path = std::env::args().nth(1).expect("an artifact");
    let file = std::fs::File::open(&path).unwrap();
    let len = file.metadata().unwrap().len();
    let reader =
        ContainerReader::open(ReadAtSource::new(FileAt(file), len), ReaderConfig::default()).unwrap();
    let header = reader.identity().unwrap().expect("the artifact has identity");
    let before = peak_rss_kib();
    let started = Instant::now();
    let table = reader.identity_table().unwrap().expect("the artifact has identity");
    let table_s = started.elapsed().as_secs_f64();
    let middle = EntityId::new((table.len() / 2) as u32).unwrap();
    let id: StableId = table.stable_id(middle).expect("an entity in the middle");
    let resolving = Instant::now();
    let resolution = table.resolve(&header.lineage, header.ordinal, id);
    let resolve_ns = resolving.elapsed().as_nanos();
    println!(
        "entities={} ordinal={} peak_before_table_kib={before} identity_table_s={table_s:.3} resolve_ns={resolve_ns} resolution={resolution:?} peak_kib={}",
        table.len(),
        header.ordinal,
        peak_rss_kib()
    );
}
