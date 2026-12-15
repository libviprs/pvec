#![allow(missing_docs)]

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn dry_run(job: &str, order: Option<&str>) -> (bool, String) {
    let mut c = Command::new("bash");
    c.current_dir(root())
        .args(["tools/step-compare.sh", job, "/nonexistent-out", "a", "b", "c"])
        .env("BH_DRYRUN", "1")
        .env("BH_REPEAT", "2")
        .env_remove("BH_ORDER");
    if let Some(o) = order {
        c.env("BH_ORDER", o);
    }
    let out = c.output().expect("bash runs");
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn issue_g15_the_default_order_is_forward_in_both_runs() {
    let (ok, out) = dry_run("pvec-g-t", None);
    assert!(ok);
    assert_eq!(out, "run 1: a b c\nrun 2: a b c\n");
}

#[test]
fn issue_g15_reverse_runs_every_pass_backwards() {
    let (ok, out) = dry_run("pvec-g-t", Some("reverse"));
    assert!(ok);
    assert_eq!(out, "run 1: c b a\nrun 2: c b a\n");
}

#[test]
fn issue_g15_forward_reverse_takes_an_a_a_pair_as_forward_then_reverse() {
    let (ok, out) = dry_run("pvec-g-t", Some("forward-reverse"));
    assert!(ok);
    assert_eq!(out, "run 1: a b c\nrun 2: c b a\n");
}

#[test]
fn issue_g15_an_unknown_order_is_refused() {
    let (ok, out) = dry_run("pvec-g-t", Some("sideways"));
    assert!(!ok);
    assert!(out.is_empty());
}

#[test]
fn issue_g15_job_names_start_with_pvec_g_or_pvec_e_and_nothing_else() {
    assert!(dry_run("pvec-g-511", None).0);
    assert!(dry_run("pvec-e-492", None).0);
    assert!(!dry_run("pvec-x-1", None).0);
    assert!(!dry_run("bench-g-1", None).0);
}
