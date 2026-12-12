//! Issue #342: the hostile corpus and its sweeps, which ran through a memory map (#108), run through
//! `ReadAtSource` over a `PositionalFile`, so the verdicts survive the map being removed.

use pvec_container::reader::{ContainerReader, ReadError, ReaderConfig};
use pvec_container::source::ReadAtSource;
use pvec_sources::PositionalFile;
use pvec_testkit::hostile::{Limits, NoMeter, Reader, Refusal, Requires, Verdict, bases, catalog, run};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// The safe reader, over a file the case is written to and read back by position.
struct Positional;

impl Reader for Positional {
    fn name(&self) -> String {
        "read-at".to_string()
    }

    fn provides(&self) -> Vec<Requires> {
        vec![Requires::Parse, Requires::Limits, Requires::Integrity, Requires::Negotiation]
    }

    fn read(&self, bytes: &[u8]) -> Verdict {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("pvec-342-{}-{n}.pvec", std::process::id()));
        if let Err(e) = std::fs::write(&path, bytes) {
            return Verdict::Refused(Refusal { rule: "IO".to_string(), detail: e.to_string() });
        }
        let read = || -> Result<(), ReadError> {
            let (file, len) = PositionalFile::open(&path).map_err(ReadError::Source)?;
            let reader = ContainerReader::open(ReadAtSource::new(file, len), ReaderConfig::default())?;
            reader.validate()?;
            reader.verify_artifact_digest()?;
            Ok(())
        };
        let verdict = match read() {
            Ok(()) => Verdict::Accepted,
            Err(e) => Verdict::Refused(Refusal { rule: e.rule(), detail: e.to_string() }),
        };
        let _ = std::fs::remove_file(&path);
        verdict
    }
}

#[test]
fn the_hostile_corpus_and_its_sweeps_give_the_same_verdicts_through_a_positional_read_as_through_memory() {
    let bundle = pvec_corpus::Bundle::vendored().expect("the vendored bundle opens");
    let b = bases(&bundle);
    let c = catalog(&b);
    let total = c.len();
    let report = run(Arc::new(Positional), Arc::new(NoMeter), Arc::new(b), Arc::new(c), Limits::default());
    assert!(report.passed(), "{}", report.summary());
    assert!(report.ran > 10_000, "ran only {}", report.ran);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.ran, total);
}
