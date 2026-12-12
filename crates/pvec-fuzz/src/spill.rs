//! The target for the writer that keeps its pushes in files (issue pvec#235).
//!
//! The input is a script: a budget, a point at which the store starts failing, a room the sink has, and a list of
//! pushes. The same pushes go to the in-memory writer and to `SpillWriter` over an in-memory store that fails when
//! told. What the target holds the spill writer to is what the issue asks of it: the artifact is the in-memory
//! writer's byte for byte, a rule is refused with the same rule at the same push or at the finish, a store or a sink
//! that fails is a typed error that writes nothing it should not, and nothing panics, whatever the budget.

use pvec_container::blocks::advanced::SplineSpec;
use pvec_container::spill::{FileId, SpillError, SpillResult, SpillStore};
use pvec_container::spill_writer::{ByteSink, FinishError, SpillWriter};
use pvec_container::writer::{ContainerWriter, EntityMeta, WriteError, WriterConfig};
use pvec_container::{Bounds, LengthUnit, Metadata};
use pvec_entity::EntityId;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Files in memory, with a count of the calls made and a call at which every call fails.
#[derive(Debug)]
struct MemStore {
    files: Mutex<Vec<Option<Vec<u8>>>>,
    calls: AtomicUsize,
    fail_at: usize,
}

impl MemStore {
    fn call(&self) -> SpillResult<()> {
        if self.calls.fetch_add(1, Ordering::Relaxed) >= self.fail_at {
            Err(SpillError::corrupt("the store was told to fail"))
        } else {
            Ok(())
        }
    }
}

impl SpillStore for MemStore {
    fn create(&self) -> SpillResult<FileId> {
        self.call()?;
        let mut f = self.files.lock().map_err(|_| SpillError::corrupt("poisoned"))?;
        f.push(Some(Vec::new()));
        Ok(FileId(f.len() as u32 - 1))
    }

    fn append(&self, file: FileId, bytes: &[u8]) -> SpillResult<()> {
        self.call()?;
        let mut f = self.files.lock().map_err(|_| SpillError::corrupt("poisoned"))?;
        match f.get_mut(file.0 as usize) {
            Some(Some(v)) => {
                v.extend_from_slice(bytes);
                Ok(())
            }
            _ => Err(SpillError::corrupt("no such file")),
        }
    }

    fn read_at(&self, file: FileId, offset: u64, buf: &mut [u8]) -> SpillResult<usize> {
        self.call()?;
        let f = self.files.lock().map_err(|_| SpillError::corrupt("poisoned"))?;
        match f.get(file.0 as usize) {
            Some(Some(v)) => {
                let from = usize::try_from(offset).unwrap_or(usize::MAX).min(v.len());
                let n = buf.len().min(v.len() - from);
                buf[..n].copy_from_slice(&v[from..from + n]);
                Ok(n)
            }
            _ => Err(SpillError::corrupt("no such file")),
        }
    }

    fn remove(&self, file: FileId) -> SpillResult<()> {
        self.call()?;
        let mut f = self.files.lock().map_err(|_| SpillError::corrupt("poisoned"))?;
        if let Some(slot) = f.get_mut(file.0 as usize) {
            *slot = None;
        }
        Ok(())
    }
}

/// A sink that has room for some bytes.
struct Sink {
    room: usize,
    bytes: Vec<u8>,
}

impl ByteSink for Sink {
    fn put(&mut self, bytes: &[u8]) -> Result<(), SpillError> {
        if self.bytes.len() + bytes.len() > self.room {
            return Err(SpillError::corrupt("the sink is full"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

struct Script<'a>(&'a [u8]);

impl Script<'_> {
    fn byte(&mut self) -> u8 {
        let (b, rest) = self.0.split_first().map_or((0, &[][..]), |(b, r)| (*b, r));
        self.0 = rest;
        b
    }
    fn more(&self) -> bool {
        !self.0.is_empty()
    }
}

fn cfg(bounds: Option<Bounds>) -> WriterConfig {
    WriterConfig {
        unit: LengthUnit::Millimetre,
        metadata: Metadata {
            producer_id: "fuzz-spill".to_string(),
            producer_version: "0".to_string(),
            corpus_revision: None,
        },
        bounds,
        capabilities: Vec::new(),
    }
}

/// What the script has pushed that the writers took: the union of the entities' boxes, which is what a streaming
/// writer seals as the artifact's bounds, and whether every entity passed the one-entity check (the `accepts` of
/// the facade) with no composite pushed, which is when a refusal of a rule of an entity at the seal is a bug.
struct Seen {
    union: Option<Bounds>,
    clean: bool,
}

/// Pushes one entity to both writers and says whether the in-memory writer took it. A rule the in-memory writer
/// refuses must be the rule the spill writer refuses; a failure of the store is allowed anywhere.
fn push(
    mem: &mut ContainerWriter,
    spill: &mut SpillWriter,
    s: &mut Script<'_>,
    seen: &mut Seen,
) -> Result<Option<&'static str>, FinishError> {
    let kind = s.byte() % 6;
    let id = EntityId::new(u32::from(s.byte() % 40)).expect("small");
    let cell = u32::from(s.byte() % 3);
    let (x, y) = (f64::from(s.byte() % 50), f64::from(s.byte() % 50));
    let w = f64::from(1 + s.byte() % 9);
    let b = Bounds { min: [x, y], max: [x + w, y + w] };
    let meta = EntityMeta { id, style: u32::from(s.byte() % 4), cell, bounds: b };
    let knots = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let (px, py) = ([x, x + w, x + 2.0 * w], [y, y + 2.0 * w, y]);
    let spec = || SplineSpec {
        degree: 2,
        knots: &knots,
        x: &px,
        y: &py,
        weights: None,
        closed: false,
        periodic: false,
    };
    let (a, c) = ([x, y], [x + w, y + w]);
    // a writer given only this entity: what a producer asks first, and what the push and the seal then must not refuse
    let alone = || -> Option<Result<(), WriteError>> {
        let mut one = ContainerWriter::new(cfg(None));
        Some(
            match kind {
                0 => one.push_line(meta, a, c),
                1 => one.push_polyline(meta, &[a, c, [c[0] + 1.0, c[1]]]),
                2 => one.push_circle_arc(meta, a, w, [0.0, 1.5]),
                3 => one.push_ellipse_arc(meta, a, [w + 1.0, w], [0.0, 0.0, 3.0]),
                4 => one.push_spline(meta, spec()),
                _ => return None,
            }
            .and_then(|()| one.finish().map(drop)),
        )
    };
    let alone = alone();
    seen.clean &= alone.as_ref().is_some_and(Result::is_ok);
    let (m, r): (Result<(), WriteError>, Result<(), FinishError>) = match kind {
        0 => (mem.push_line(meta, a, c), spill.push_line(meta, a, c)),
        1 => (
            mem.push_polyline(meta, &[a, c, [c[0] + 1.0, c[1]]]),
            spill.push_polyline(meta, &[a, c, [c[0] + 1.0, c[1]]]),
        ),
        2 => (mem.push_circle_arc(meta, a, w, [0.0, 1.5]), spill.push_circle_arc(meta, a, w, [0.0, 1.5])),
        3 => (
            mem.push_ellipse_arc(meta, a, [w + 1.0, w], [0.0, 0.0, 3.0]),
            spill.push_ellipse_arc(meta, a, [w + 1.0, w], [0.0, 0.0, 3.0]),
        ),
        4 => (mem.push_spline(meta, spec()), spill.push_spline(meta, spec())),
        _ => {
            let seg = [EntityId::new(u32::from(s.byte() % 40)).expect("small")];
            (mem.push_composite(meta, &seg, None, false), spill.push_composite(meta, &seg, None, false))
        }
    };
    if alone.as_ref().is_some_and(Result::is_ok) {
        assert!(m.is_ok(), "a push refused an entity the one-entity check took: {m:?}");
    }
    match (m, r) {
        (Ok(()), Ok(())) => {
            seen.union = Some(seen.union.map_or(b, |u| Bounds {
                min: [u.min[0].min(b.min[0]), u.min[1].min(b.min[1])],
                max: [u.max[0].max(b.max[0]), u.max[1].max(b.max[1])],
            }));
            Ok(None)
        }
        (Err(e), Err(FinishError::Write(g))) => {
            assert_eq!(e.rule(), g.rule(), "a push refused with another rule");
            Ok(Some(e.rule()))
        }
        // the store failing at a push is the spill writer's alone to do
        (_, Err(e @ (FinishError::Spill(_) | FinishError::Output(_)))) => Err(e),
        (m, r) => panic!("a push the writers disagree on: in memory {m:?}, spilled {r:?}"),
    }
}

/// One run of the script: the word for its outcome, the artifact when the spilled writer wrote one, and what it pushed.
/// `bounds` is what both writers are given for the artifact's box: `None` makes them work it out from the entities.
fn drive(data: &[u8], bounds: Option<Bounds>) -> (String, Option<Vec<u8>>, Seen) {
    let mut seen = Seen { union: None, clean: true };
    let mut s = Script(data);
    let budget = [0usize, 1, 60, 500, 6000, 1 << 20][usize::from(s.byte() % 6)];
    let fail_at = match s.byte() {
        b if b >= 0xC0 => usize::MAX,
        b => usize::from(b),
    };
    let room = match s.byte() {
        255 => usize::MAX,
        b => usize::from(b) * 40,
    };
    let store =
        std::sync::Arc::new(MemStore { files: Mutex::new(Vec::new()), calls: AtomicUsize::new(0), fail_at });
    let mut mem = ContainerWriter::new(cfg(bounds));
    let Ok(mut spill) = SpillWriter::new(cfg(bounds), store.clone(), budget) else {
        return ("spill".to_string(), None, seen);
    };
    let mut refused = None;
    let mut pushes = 0;
    while s.more() && pushes < 24 {
        pushes += 1;
        match push(&mut mem, &mut spill, &mut s, &mut seen) {
            Ok(None) => {}
            Ok(Some(rule)) => {
                // the in-memory writer did not take it and the spill writer did not either; stop here
                refused = Some(rule);
                break;
            }
            Err(_) => return ("spill".to_string(), None, seen),
        }
    }
    let expect = mem.finish();
    let mut sink = Sink { room, bytes: Vec::new() };
    let got = spill.finish_to(&mut sink);
    let word = match (&expect, &got) {
        (Ok(a), Ok(n)) => {
            assert_eq!(*n as usize, sink.bytes.len());
            assert!(a == &sink.bytes, "the streamed artifact differs from the in-memory one");
            "ok".to_string()
        }
        (Err(a), Err(FinishError::Write(g))) => {
            assert_eq!(a.rule(), g.rule(), "a finish refused with another rule");
            assert!(sink.bytes.is_empty(), "the sink got bytes of a refused build");
            a.rule().to_string()
        }
        (_, Err(FinishError::Spill(_))) => {
            // a spill file that fails while the bytes flow leaves a prefix of the artifact, never other bytes
            if let Ok(a) = &expect {
                assert!(
                    a.starts_with(&sink.bytes),
                    "the sink got bytes that are not a prefix of the artifact"
                );
            }
            "spill".to_string()
        }
        (Ok(_), Err(FinishError::Output(_))) => "output".to_string(),
        (e, g) => panic!("the writers disagree: in memory {e:?}, spilled {g:?}"),
    };
    // the files are the store's, and a finished or failed writer has let go of them all
    let _ = refused;
    let artifact = got.ok().map(|_| sink.bytes);
    (word, artifact, seen)
}

/// The writer that keeps its pushes in files, against the writer that keeps them in memory, and the streaming entry:
/// the same pushes with no bounds given give the bytes they give with the union of the entities as the bounds, and an
/// entity that a writer given only that entity takes is never refused for a rule of the entity by the push or the seal.
pub fn fuzz_spill_writer(data: &[u8]) -> String {
    let (word, artifact, seen) = drive(data, None);
    if let (Some(bytes), Some(union)) = (&artifact, seen.union) {
        let (again, same, _) = drive(data, Some(union));
        assert_eq!(again, "ok", "true bounds refused what the streaming writer took");
        assert!(same.as_ref() == Some(bytes), "the bounds worked out at the seal are not the true bounds");
    }
    if seen.clean && ["WRT-06", "WRT-08", "WRT-09", "WRT-10"].contains(&word.as_str()) {
        panic!(
            "{word}: a rule of an entity refused at the seal after the one-entity check took every entity"
        );
    }
    word
}
