#![allow(unsafe_code, missing_docs)]

use pvec_container::source::MemorySource;
use pvec_container::{ContainerReader, ReaderConfig};
use pvec_stream::{Aabb, SpatialDirectory, ViewportConfig, ViewportQuery};

#[unsafe(no_mangle)]
pub extern "C" fn pvec_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    core::mem::forget(v);
    p
}

/// # Safety
/// `ptr` must point at `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pvec_decode(ptr: *const u8, len: usize, x0: f64, y0: f64, x1: f64, y1: f64) -> u64 {
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    decode(bytes, [x0, y0, x1, y1]).unwrap_or(u64::MAX)
}

fn decode(bytes: &[u8], w: [f64; 4]) -> Option<u64> {
    let r = ContainerReader::open(MemorySource::new(bytes), ReaderConfig::default()).ok()?;
    let dir = SpatialDirectory::open(&r).ok()??;
    let win = Aabb::new([w[0], w[1]], [w[2], w[3]]).ok()?;
    let plan = ViewportQuery::new(win, 1000.0 / (w[2] - w[0]).max(0.000_001))
        .plan(&dir, &r, &ViewportConfig { prefetch_margin_px: 0.0, ..ViewportConfig::default() })
        .ok()?;
    let blocks = r.read_blocks(&plan.block_ids()).ok()?;
    let mut n: u64 = blocks.iter().map(|b| b.hot().map_or(0, |h| h.len() as u64)).sum();
    if plan.advanced_in_view {
        for c in 0..r.advanced_chunk_count().ok()? {
            n += r.advanced(c).ok()??.view().ok()?.len() as u64;
        }
    }
    Some(n)
}
