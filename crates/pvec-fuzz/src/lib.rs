//! Fuzzing the reader (issue P7.8): the six targets as plain functions over bytes, so the same code runs under
//! libFuzzer (`fuzz/`), under the deterministic smoke driver ([`smoke`]) and in an ordinary test.
//!
//! A target takes bytes, must not panic, hang or allocate in proportion to what the bytes claim, and returns
//! a short word for what it reached (`ok`, or the rule that refused), which the smoke driver counts so a run
//! can say how far past the first check its executions got.

mod budget;
mod identity;
mod layout;
pub mod mutate;
pub mod seeds;
pub mod smoke;
mod spill;
mod targets;

pub use budget::fuzz_budget_walk;
pub use identity::{fuzz_id_map, fuzz_identity_blocks, fuzz_identity_carry};
pub use spill::fuzz_spill_writer;
pub use targets::*;
