//! Issue #372 (E3.5b): the prefetch margin sweep. Not written yet (the red commit).

use crate::layout_bench::Row;
use pvec_container::ContainerReader;
use pvec_container::source::BlockSource;

/// The margins the sweep prices, in display pixels.
pub const MARGINS_PX: [f64; 4] = [0.0, 64.0, 128.0, 256.0];

/// The rows of the sweep. Empty until the model exists.
pub fn rows<S: BlockSource>(
    _entry: &str,
    _platform: &str,
    _r: &ContainerReader<S>,
    _wins: &[[f64; 4]],
) -> Result<Vec<Row>, String> {
    Ok(Vec::new())
}
