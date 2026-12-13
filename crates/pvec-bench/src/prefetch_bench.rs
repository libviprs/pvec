//! Issue #372 (E3.5b): the prefetch margin sweep, priced in a model. The margins 0, 64, 128 and 256 px against the
//! three network links of the baseline, over pan scripts built from the recorded viewports: the plan of each view is
//! built by the shipped planner with that margin, a block the client already holds is not asked for again, and nothing
//! is timed, so the rows are the same on every run.
//!
//! The model, in words: a script starts at a recorded viewport and pans right by half its width four times (it turns
//! back at the edge of the drawing). Each view fetches the visible requests that hold a block it lacks, then the
//! prefetch requests that hold one, and the last view of a script prefetches nothing since nothing follows it. The
//! link prices the visible fetch of each pan (`completions` of the baseline: six requests in flight, one round trip
//! to the first byte), and the prefetch is assumed to be done before the next pan. Straddler payloads and advanced
//! chunks are not in the plan's requests, so they are not in these rows. A prefetched block no later view shows is
//! waste. The planner coalesces a margin block that touches a visible request into it, and a block in a visible request
//! counts as visible, so prefetch bytes are not monotone in the margin.

use crate::harness::summarize;
use crate::layout_bench::Row;
use crate::progressive_bench::{LINKS, SCREEN_PX, completions};
use pvec_container::source::BlockSource;
use pvec_container::{BlockId, ContainerReader};
use pvec_stream::{Aabb, Priority, SpatialDirectory, ViewportConfig, ViewportQuery};
use std::collections::{HashMap, HashSet};

/// The margins the sweep prices, in display pixels. 128 is the default (`DEFAULT_PREFETCH_MARGIN_PX`).
pub const MARGINS_PX: [f64; 4] = [0.0, 64.0, 128.0, 256.0];
/// The pans after the first view of a script, each half a viewport wide.
pub const PANS: usize = 4;
/// The scripts of one entry: this many of the recorded viewports, evenly spread, each starting one.
pub const SCRIPTS: usize = 40;

/// The rows for the file `r` holds: per margin, the pan latency on each network link (mean, median, p95 over every pan
/// of every script) and the bytes (visible fetched per pan, prefetched and wasted per script, the wasted share).
pub fn rows<S: BlockSource>(
    entry: &str,
    platform: &str,
    r: &ContainerReader<S>,
    wins: &[[f64; 4]],
) -> Result<Vec<Row>, String> {
    let dir =
        SpatialDirectory::open(r).map_err(|e| e.to_string())?.ok_or("the file has no spatial directory")?;
    let world = *wins.first().ok_or("no viewports")?;
    let starts: Vec<[f64; 4]> = {
        let rest = &wins[1..];
        let n = SCRIPTS.min(rest.len());
        (0..n).map(|i| rest[i * rest.len() / n]).collect()
    };
    let stored = |id: BlockId| u64::from(r.entries()[id.0 as usize].stored_length);
    let mut out = Vec::new();
    for margin in MARGINS_PX {
        let config = ViewportConfig { prefetch_margin_px: margin, ..ViewportConfig::default() };
        let param = format!("margin_px={margin}");
        let mut latency: Vec<Vec<f64>> = vec![Vec::new(); LINKS.len() - 1];
        let (mut visible, mut prefetched, mut wasted) = (Vec::new(), Vec::new(), Vec::new());
        for start in &starts {
            let w = start[2] - start[0];
            let mut have: HashSet<u32> = HashSet::new();
            let mut unused: HashMap<u32, u64> = HashMap::new();
            let (mut dx, mut x0, mut pre_bytes, mut vis_bytes) = (w / 2.0, start[0], 0u64, 0u64);
            for step in 0..=PANS {
                if step > 0 {
                    x0 += dx;
                    if x0 < world[0] || x0 + w > world[2] {
                        dx = -dx;
                        x0 += 2.0 * dx;
                    }
                }
                let x0c = x0.clamp(world[0], (world[2] - w).max(world[0]));
                let win = Aabb::new([x0c, start[1]], [x0c + w, start[3]]).map_err(|e| e.to_string())?;
                let plan = ViewportQuery::new(win, SCREEN_PX / w.max(0.000_001))
                    .plan(&dir, r, &config)
                    .map_err(|e| format!("{e:?}"))?;
                let mut sizes = Vec::new();
                for p in plan.requests.iter().filter(|p| p.priority == Priority::Visible) {
                    for b in &p.request.blocks {
                        unused.remove(&b.0);
                    }
                    if p.request.blocks.iter().any(|b| !have.contains(&b.0)) {
                        sizes.push(u64::from(p.request.len));
                        have.extend(p.request.blocks.iter().map(|b| b.0));
                    }
                }
                if step > 0 {
                    vis_bytes += sizes.iter().sum::<u64>();
                    for (i, link) in LINKS[1..].iter().enumerate() {
                        latency[i].push(completions(link, 0.0, &sizes).last().copied().unwrap_or(0.0));
                    }
                }
                if step < PANS {
                    for p in plan.requests.iter().filter(|p| p.priority == Priority::Prefetch) {
                        let new: Vec<&BlockId> =
                            p.request.blocks.iter().filter(|b| !have.contains(&b.0)).collect();
                        if !new.is_empty() {
                            pre_bytes += u64::from(p.request.len);
                            for b in new {
                                have.insert(b.0);
                                unused.insert(b.0, stored(*b));
                            }
                        }
                    }
                }
            }
            visible.push(vis_bytes as f64 / PANS as f64);
            prefetched.push(pre_bytes as f64);
            wasted.push(unused.values().sum::<u64>() as f64);
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let mut row = |arm: &str, metric: &str, value: f64, note: &str| {
            out.push(Row {
                table: "prefetch".into(),
                entry: entry.into(),
                platform: platform.into(),
                arm: arm.into(),
                param: param.clone(),
                metric: metric.into(),
                value: Some(value),
                note: note.into(),
            });
        };
        for (i, link) in LINKS[1..].iter().enumerate() {
            let s = summarize(&latency[i]);
            let note = format!("{} scripts of {PANS} pans; model, not a timing", starts.len());
            row(link.name, "pan_latency_s_mean", mean(&latency[i]), &note);
            row(link.name, "pan_latency_s_median", s.median, &note);
            row(link.name, "pan_latency_s_p95", s.p95, &note);
        }
        let note = "bytes of requests (gaps included) a script's pans fetch; wasted = stored bytes of prefetched blocks no later view shows";
        row("bytes", "visible_bytes_per_pan_mean", mean(&visible), note);
        row("bytes", "prefetch_bytes_per_script_mean", mean(&prefetched), note);
        row("bytes", "wasted_bytes_per_script_mean", mean(&wasted), note);
        let total = mean(&prefetched);
        row("bytes", "wasted_share", if total > 0.0 { mean(&wasted) / total } else { 0.0 }, note);
    }
    Ok(out)
}
