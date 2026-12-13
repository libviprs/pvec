#![allow(missing_docs)]

use pvec_capabilities::{Reader, Registry, Version, ids};
use pvec_components::{Band, ItemKind, PaintOrderStream, Stream, read_streams};
use pvec_container::directory::BlockKind;
use pvec_container::reader::{BlockId, ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_scene::{Counts, DEFAULT_MAX_BATCHES, Policy, ScenePlan};
use std::fs;
use std::path::PathBuf;

fn compat_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/compat")
}

fn streams_of(path: &PathBuf) -> Option<Vec<Stream>> {
    let bytes = fs::read(path).expect("a compat file");
    let reader = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).ok()?;
    let at = reader.entries().iter().position(|e| e.block_kind() == Some(BlockKind::Components))?;
    let set = reader.read_block(BlockId(at as u32)).ok()?.as_bytes().to_vec();
    let current = Reader {
        version: Version::new(1, 3, 0),
        implemented: vec![ids::PAINT_ORDER, ids::STROKE_PAINT, ids::FILL_PAINT, ids::CLIP],
    };
    Some(read_streams(&set, &Registry::v1(), &current).ok()?.streams)
}

fn files() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(compat_dir())
        .expect("tests/compat")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "pvec"))
        .collect();
    found.sort();
    found
}

fn page() -> Counts {
    Counts { strokes: 8, fills: 3, texts: 1, rasters: vec![Band::Underlay] }
}

#[test]
fn issue_420_no_drawing_of_the_compat_corpus_comes_near_the_batch_cap() {
    let mut with_order = 0;
    let mut most_runs = 0;
    let mut most_batches = 0;
    for path in files() {
        let Some(streams) = streams_of(&path) else { continue };
        let Some(stream) = streams.iter().find(|s| s.capability == PaintOrderStream::CAPABILITY) else {
            continue;
        };
        with_order += 1;
        let runs = PaintOrderStream::decode(&stream.payload).expect("a paint order stream").runs.len();
        let plan = ScenePlan::build(&streams, &page(), Policy { max_batches: usize::MAX });
        assert!(plan.degrades.is_empty(), "{}: {:?}", path.display(), plan.degrades);
        most_runs = most_runs.max(runs);
        most_batches = most_batches.max(plan.batches.len());
    }
    eprintln!(
        "{} files, {with_order} with a paint order stream, most runs {most_runs}, most batches {most_batches}, cap {DEFAULT_MAX_BATCHES}",
        files().len()
    );
    assert!(with_order >= 1, "the corpus has a paint order file, so the count is not over nothing");
    assert!(
        most_batches <= DEFAULT_MAX_BATCHES / 64,
        "{most_batches} batches from {most_runs} runs: a drawing is within a factor of 64 of the cap of {DEFAULT_MAX_BATCHES}, so merging adjacent batches needs deciding again"
    );
}

#[test]
fn issue_420_a_plan_cannot_hold_more_batches_than_its_runs_and_the_gaps_between_them() {
    let item_kinds = [ItemKind::Stroke, ItemKind::Fill, ItemKind::Raster, ItemKind::Text].len();
    for path in files() {
        let Some(streams) = streams_of(&path) else { continue };
        let Some(stream) = streams.iter().find(|s| s.capability == PaintOrderStream::CAPABILITY) else {
            continue;
        };
        let runs = PaintOrderStream::decode(&stream.payload).expect("a paint order stream").runs.len();
        let plan = ScenePlan::build(&streams, &page(), Policy { max_batches: usize::MAX });
        let unlisted_most = item_kinds + 1;
        assert!(plan.batches.len() <= runs + unlisted_most, "{}", path.display());
    }
}
