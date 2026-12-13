//! Issue 412: the wasm32 page-count probe.
mod support;

use pvec::Tessellate;
use support::{contexts, curves, digest};

fn pass() -> u64 {
    let mut acc = 0u64;
    for (_, curve) in curves() {
        for ctx in contexts().iter() {
            acc ^= digest(&curve.tessellate(ctx));
        }
    }
    acc
}

#[cfg(target_arch = "wasm32")]
fn pages() -> usize {
    core::arch::wasm32::memory_size::<0>()
}

#[cfg(not(target_arch = "wasm32"))]
fn pages() -> usize {
    0
}

#[test]
fn issue_412_probe_prints_the_page_count_after_warm_up_and_after_ten_more_passes() {
    let warm = pass();
    let after_warm_up = pages();
    for _ in 0..10 {
        assert_eq!(pass(), warm, "a pass gave a different digest");
    }
    println!("PVEC_PAGES {after_warm_up} {}", pages());
}
