//! Issue #376: what `tier0_outcome` costs per curve kind. Not written yet (the red commit).

use crate::layout_bench::Row;
use crate::shape::Shape;

/// The rows for `shapes`, per capability. Empty until the measurement exists.
pub fn rows(_entry: &str, _platform: &str, _shapes: &[Shape], _max_error: f64, _sample: usize) -> Vec<Row> {
    Vec::new()
}
