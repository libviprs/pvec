#![allow(missing_docs)]

use pvec_bench::harness::LoadRun;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn issue_g15_a_pass_with_one_loaded_sample_is_not_quiet_even_if_the_last_reads_one() {
    let run =
        LoadRun::parse("start 100\nsample 100 0.40\nsample 110 2.50\nsample 120 1.00\nend 125\n").unwrap();
    assert_eq!((run.start, run.end), (100, 125));
    assert_eq!(run.samples.len(), 3);
    assert!(!run.quiet());
}

#[test]
fn issue_g15_a_pass_that_stayed_at_or_under_two_is_quiet() {
    let run = LoadRun::parse("start 1\nsample 1 0.10\nsample 11 2.00\nend 12\n").unwrap();
    assert!(run.quiet());
}

#[test]
fn issue_g15_a_load_file_without_start_end_or_samples_is_refused() {
    assert!(LoadRun::parse("sample 1 0.1\nend 2\n").is_err());
    assert!(LoadRun::parse("start 1\nsample 1 0.1\n").is_err());
    assert!(LoadRun::parse("start 1\nend 2\n").is_err());
    assert!(LoadRun::parse("start 1\nsample 1 busy\nend 2\n").is_err());
}

#[test]
fn issue_g15_the_wrapper_samples_inside_the_command_and_the_parser_reads_it_back() {
    let dir = std::env::temp_dir().join(format!("issue_g15_load_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("loadavg");
    let samples = dir.join("out/load.samples");
    fs::write(&fake, "2.50 1.00 1.00 1/1 1\n").unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let inner = format!("sleep 1.5; echo '1.00 1.00 1.00 1/1 1' > {}; sleep 1.5", fake.display());
    let wrapped = Command::new("bash")
        .current_dir(&root)
        .env("BH_LOAD_FILE", &samples)
        .env("BH_LOAD_INTERVAL", "1")
        .env("BH_LOADAVG", &fake)
        .args(["-c", &format!(". tools/bench-host.sh pvec-g-t; load_wrap \"$0\""), &inner])
        .output()
        .unwrap();
    assert!(wrapped.status.success());
    let status =
        Command::new("sh").arg("-c").arg(String::from_utf8(wrapped.stdout).unwrap()).status().unwrap();
    assert!(status.success());
    let run = LoadRun::parse(&fs::read_to_string(&samples).unwrap()).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(run.start <= run.end);
    assert!(run.samples.len() >= 2);
    assert_eq!(run.samples.first().unwrap().1, 2.5);
    assert_eq!(run.samples.last().unwrap().1, 1.0);
    assert!(!run.quiet());
}
