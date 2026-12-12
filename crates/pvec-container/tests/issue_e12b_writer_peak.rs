//! Issue #366: the spill writer's live memory does not grow with the drawing.
//!
//! The 10^8 entry of #332 peaked 23 MiB over the spill budget plus the flat writer cost. This writes N and 4N
//! entities (2% of them splines, which are advanced curves) through the spill writer with a small budget and a
//! counting allocator that tracks live bytes, and reads the high-water mark of the pushes and of the finish.
//! The writer is flat when the 4N peak is the N peak, give or take a little. It is red while the writer keeps
//! a record in memory for each advanced curve and plans their chunks from the whole set.
#![allow(unsafe_code)]

mod support;

use pvec_container::Bounds;
use pvec_container::blocks::advanced::SplineSpec;
use pvec_container::spill_writer::SpillWriter;
use pvec_container::writer::{ContainerWriter, EntityMeta, WriterOptions};
use pvec_entity::EntityId;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use support::{VecSink, config, store};

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Peak;

fn grow(n: usize) {
    let now = LIVE.fetch_add(n, Relaxed) + n;
    PEAK.fetch_max(now, Relaxed);
}

// SAFETY: every call is forwarded unchanged to the system allocator; the only addition is atomic counters,
// which do not allocate.
unsafe impl GlobalAlloc for Peak {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        grow(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        grow(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n >= l.size() {
            grow(n - l.size());
        } else {
            LIVE.fetch_sub(l.size() - n, Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Peak = Peak;

/// A sink that counts and forgets, so the artifact itself is not what is measured.
#[derive(Default)]
struct Drain(u64);

impl pvec_container::spill_writer::ByteSink for Drain {
    fn put(&mut self, bytes: &[u8]) -> Result<(), pvec_container::spill::SpillError> {
        self.0 += bytes.len() as u64;
        Ok(())
    }
}

/// Live bytes above the start, at the highest point of the pushes and of the finish, for `n` entities.
fn peaks(n: u32) -> (usize, usize) {
    let root = std::env::temp_dir().join(format!("pvec366-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let base = LIVE.load(Relaxed);
    PEAK.store(base, Relaxed);
    let mut w = SpillWriter::with_options(config(&[], None), WriterOptions::default(), store(&root), 1 << 20)
        .unwrap();
    let knots = [0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0];
    for i in 0..n {
        let f = f64::from(i % 1000);
        let id = EntityId::new(i).unwrap();
        let b = Bounds { min: [f, f], max: [f + 1.0, f + 2.0] };
        if i % 50 == 49 {
            let (x, y) = ([f, f + 1.0, f + 2.0, f + 3.0], [f, f + 2.0, f + 1.0, f + 2.0]);
            let spec = SplineSpec {
                degree: 2,
                knots: &knots,
                x: &x,
                y: &y,
                weights: None,
                closed: false,
                periodic: false,
            };
            w.push_spline(EntityMeta { id, style: 0, cell: 0, bounds: b }, spec).unwrap();
        } else {
            w.push_line(
                EntityMeta { id, style: i % 7, cell: i / 32768 + 1, bounds: b },
                [f, f],
                [f + 1.0, f + 2.0],
            )
            .unwrap();
        }
    }
    let push = PEAK.load(Relaxed) - base;
    let after = LIVE.load(Relaxed);
    PEAK.store(after, Relaxed);
    let mut sink = Drain::default();
    w.finish_to(&mut sink).unwrap();
    let finish = PEAK.load(Relaxed) - base;
    std::fs::remove_dir_all(&root).unwrap();
    (push, finish)
}

#[test]
fn the_peak_of_the_spill_writer_does_not_grow_with_the_number_of_entities() {
    let _ = VecSink::default();
    let n = 250_000;
    let (push1, finish1) = peaks(n);
    let (push4, finish4) = peaks(4 * n);
    eprintln!("N={n}: push {push1} finish {finish1}; 4N: push {push4} finish {finish4}");
    let slack = 64 * 1024;
    assert!(push4 <= push1 + slack, "the pushes hold {push1} bytes at N and {push4} at 4N");
    assert!(finish4 <= finish1 + slack, "the finish holds {finish1} bytes at N and {finish4} at 4N");
}

/// The curves that are not planned by their own size, composites and what they name, come out in the same chunks as the in-memory writer cuts them, in any push order.
#[test]
fn composites_are_chunked_as_the_in_memory_writer_chunks_them() {
    let knots = [0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0];
    let root = std::env::temp_dir().join(format!("pvec366-composites-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let id = |i: u32| EntityId::new(i).unwrap();
    for order in 0..4u32 {
        let mut ids: Vec<u32> = (0..300).collect();
        let mut s = u64::from(order) * 7919 + 1;
        for i in (1..ids.len()).rev() {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ids.swap(i, (s >> 33) as usize % (i + 1));
        }
        for chunk_bytes in [1u32, 700, 3000, 1 << 20] {
            let mut mem = ContainerWriter::new(config(&[], None));
            mem.advanced_chunk_bytes(chunk_bytes);
            let mut spill =
                SpillWriter::with_options(config(&[], None), WriterOptions::default(), store(&root), 1 << 10)
                    .unwrap();
            spill.advanced_chunk_bytes(chunk_bytes);
            for i in &ids {
                let f = f64::from(*i);
                let meta = EntityMeta {
                    id: id(*i),
                    style: 0,
                    cell: 0,
                    bounds: Bounds { min: [f, f], max: [f + 1.0, f + 1.0] },
                };
                if i % 10 == 9 {
                    // a composite of the two curves before it, and every other one of a composite too
                    let names = if i % 20 == 19 {
                        vec![id(i - 1), id(i - 2), id(i - 10)]
                    } else {
                        vec![id(i - 1), id(i - 2)]
                    };
                    mem.push_composite(meta, &names, None, false).unwrap();
                    spill.push_composite(meta, &names, None, false).unwrap();
                } else {
                    let (x, y) = ([f, f + 1.0, f + 2.0, f + 3.0], [f, f + 2.0, f + 1.0, f + 2.0]);
                    let spec = SplineSpec {
                        degree: 2,
                        knots: &knots,
                        x: &x,
                        y: &y,
                        weights: None,
                        closed: false,
                        periodic: false,
                    };
                    mem.push_spline(meta, spec).unwrap();
                    spill.push_spline(meta, spec).unwrap();
                }
            }
            let mut sink = VecSink::default();
            spill.finish_to(&mut sink).unwrap();
            assert!(sink.0 == mem.finish().unwrap(), "order {order}, chunk {chunk_bytes}: the bytes differ");
        }
    }
    std::fs::remove_dir_all(&root).unwrap();
}
