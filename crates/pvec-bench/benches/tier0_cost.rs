//! Issue #376: the cost of Tier 0 classification per curve kind, on a corpus entry. A MERCURY job (pvec-e-tier0-cost).
//!
//! ```text
//! tier0_cost header                          the CSV header
//! tier0_cost run ENTRY PLATFORM [SAMPLE]     rows on stdout: per capability, outcomes and ns per curve
//! ```
//!
//! The sample is every k-th curve of a capability, at most SAMPLE of them (default 50). The Tier 0 bound is 0.05, the
//! one the streaming writer is tested with.
#![allow(missing_docs)]

use pvec_bench::Spec;
use pvec_bench::layout_bench::HEADER;
use pvec_bench::tier0_cost::rows;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).filter(|x| x != "--bench").collect();
    match a.first().map(String::as_str) {
        Some("header") => println!("{HEADER}"),
        Some("run") if a.len() >= 3 => {
            let spec = Spec::named(&a[1]).unwrap_or_else(|| panic!("no corpus entry {}", a[1]));
            let sample = a.get(3).map_or(50, |s| s.parse().expect("a sample size"));
            for r in rows(&a[1], &a[2], &spec.shapes(), 0.05, sample) {
                println!("{}", r.line());
            }
        }
        _ => {
            eprintln!("usage: tier0_cost header | run ENTRY PLATFORM [SAMPLE]");
            std::process::exit(2);
        }
    }
}
