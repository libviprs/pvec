#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::collections::BTreeMap;
use std::fs;

const NINE: [&str; 9] = [
    "pvec-numeric",
    "pvec-geometry",
    "pvec-entity",
    "pvec-capabilities",
    "pvec-codec",
    "pvec-components",
    "pvec-container",
    "pvec-stream",
    "pvec-facade",
];

struct Manifest {
    name: String,
    version: String,
    publish: bool,
    deps: Vec<(String, Option<String>)>,
}

fn manifests() -> Vec<Manifest> {
    let mut out = Vec::new();
    for entry in fs::read_dir(repo_root().join("crates")).expect("crates/") {
        let path = entry.expect("entry").path().join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let mut section = String::new();
        let mut m =
            Manifest { name: String::new(), version: String::new(), publish: false, deps: Vec::new() };
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                section = line.to_string();
                continue;
            }
            match section.as_str() {
                "[package]" => {
                    if let Some(v) = line.strip_prefix("name = \"") {
                        m.name = v.trim_end_matches('"').to_string();
                    } else if let Some(v) = line.strip_prefix("version = \"") {
                        m.version = v.trim_end_matches('"').to_string();
                    } else if line == "publish = true" {
                        m.publish = true;
                    }
                }
                "[dependencies]" => {
                    if let Some((name, rest)) = line.split_once(" = ") {
                        let pin = rest
                            .split("version = \"")
                            .nth(1)
                            .map(|v| v.split('"').next().unwrap_or("").to_string());
                        let name =
                            if rest.contains("package = \"pvec-facade\"") { "pvec-facade" } else { name };
                        m.deps.push((name.to_string(), pin));
                    }
                }
                _ => {}
            }
        }
        out.push(m);
    }
    out
}

fn published() -> BTreeMap<String, Manifest> {
    manifests().into_iter().filter(|m| m.publish).map(|m| (m.name.clone(), m)).collect()
}

#[test]
fn issue_352_exactly_the_nine_crates_are_published_and_share_one_version() {
    let set = published();
    let names: Vec<&str> = set.keys().map(String::as_str).collect();
    let mut want = NINE.to_vec();
    want.sort_unstable();
    assert_eq!(names, want, "the crates that say publish = true");
    let versions: Vec<&str> = set.values().map(|m| m.version.as_str()).collect();
    assert!(versions.windows(2).all(|w| w[0] == w[1]), "the nine do not share one version: {versions:?}");
}

#[test]
fn issue_352_every_pin_between_the_nine_is_exact_and_names_that_version() {
    let set = published();
    let version = set.values().next().expect("nine crates").version.clone();
    for m in set.values() {
        for (dep, pin) in &m.deps {
            if set.contains_key(dep) {
                assert_eq!(pin.as_deref(), Some(format!("={version}").as_str()), "{} pins {dep}", m.name);
            }
        }
    }
}

#[test]
fn issue_352_the_plan_lists_the_publish_order_and_it_respects_the_dependencies() {
    let doc = fs::read_to_string(repo_root().join("docs/RELEASE-0.2.0.md")).expect("docs/RELEASE-0.2.0.md");
    let section = doc.split("## Publish order").nth(1).expect("a \"Publish order\" section");
    let section = section.split("\n## ").next().unwrap_or(section);
    let order: Vec<String> = section
        .lines()
        .filter_map(|l| {
            let rest = l.trim().split_once(". `")?;
            rest.0.parse::<u32>().ok()?;
            Some(rest.1.split('`').next()?.to_string())
        })
        .collect();
    let mut sorted = order.clone();
    sorted.sort();
    let mut want: Vec<String> = NINE.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(sorted, want, "the plan lists the nine crates once each");
    let set = published();
    for (i, name) in order.iter().enumerate() {
        for (dep, _) in &set[name].deps {
            if let Some(j) = order.iter().position(|o| o == dep) {
                assert!(j < i, "{name} is listed before {dep}, which it needs");
            }
        }
    }
}

#[test]
fn issue_352_the_plan_and_the_freeze_record_say_nothing_private() {
    for f in ["docs/RELEASE-0.2.0.md", "docs/FREEZE-v1.md"] {
        let text = fs::read_to_string(repo_root().join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        for bad in ["/Users/", "/home/", "planviewer", "iasbuilt"] {
            assert!(!text.contains(bad), "{f} mentions `{bad}`");
        }
        assert!(!text.contains('\u{2014}'), "{f} has an em dash");
    }
}

#[test]
fn issue_352_the_plan_names_the_blockers_and_the_steps_that_stay_with_the_owner() {
    let doc = fs::read_to_string(repo_root().join("docs/RELEASE-0.2.0.md")).expect("docs/RELEASE-0.2.0.md");
    for heading in [
        "## Breaking changes",
        "## Version bump plan",
        "## Dry runs",
        "## What blocks publishing",
        "## Not done by this change",
    ] {
        assert!(doc.contains(heading), "no `{heading}` section");
    }
}

#[test]
fn issue_352_the_freeze_record_is_dated_after_the_epic_started_and_names_the_new_capabilities() {
    let freeze = fs::read_to_string(repo_root().join("docs/FREEZE-v1.md")).expect("docs/FREEZE-v1.md");
    let status = freeze.lines().find(|l| l.starts_with("Status:")).expect("a Status line");
    assert!(status.contains("2026-12-1"), "the status line still dates from the old record: {status}");
    for needle in ["capability 29", "capability 30", "LIMIT-19", "LIMIT-20", "identity", "source revision"] {
        assert!(freeze.contains(needle), "the freeze record never mentions {needle}");
    }
}

#[test]
fn issue_352_the_nine_crates_are_at_0_2_0() {
    for (name, m) in published() {
        assert_eq!(m.version, "0.2.0", "{name}");
    }
}

#[test]
fn issue_352_the_plan_is_shippable_and_its_blocker_list_matches_the_tracker() {
    let doc = fs::read_to_string(repo_root().join("docs/RELEASE-0.2.0.md")).expect("docs/RELEASE-0.2.0.md");
    let title = doc.lines().next().expect("a title");
    assert!(!title.contains("draft"), "the title still says draft: {title}");
    let status = doc.lines().find(|l| l.starts_with("Status:")).expect("a Status line");
    assert!(!status.to_lowercase().contains("draft"), "the status line still says draft: {status}");
    assert!(!doc.contains("meant to be edited"), "the draft disclaimer is still there");
    let blocks = doc.split("## What blocks publishing").nth(1).expect("a \"What blocks publishing\" section");
    let blocks = blocks.split("\n## ").next().unwrap_or(blocks);
    for stale in [
        "#334 (baseline",
        "#376",
        "are MERCURY runs through the bench queue and do not exist yet",
        "I ran only the checks named",
    ] {
        assert!(!blocks.contains(stale), "the blocker list still carries `{stale}`");
    }
    assert!(blocks.contains("#515"), "the one open EPIC child (#515) is not named as a blocker");
    for outcome in ["#522", "#494"] {
        assert!(doc.contains(outcome), "the plan never says what happened to {outcome}");
    }
}

#[test]
fn issue_352_the_fuzz_line_says_what_the_four_hour_run_covers() {
    let doc = fs::read_to_string(repo_root().join("docs/RELEASE-0.2.0.md")).expect("docs/RELEASE-0.2.0.md");
    for stale in ["is done for two targets", "ran 1.94 h or less", "neither architecture ran every target"] {
        assert!(!doc.contains(stale), "the fuzz line still says `{stale}`");
    }
    assert!(
        doc.contains("18 of 18 targets"),
        "the fuzz line does not carry the 18 of 18 count of FUZZING.md"
    );
    let fuzzing = fs::read_to_string(repo_root().join("docs/FUZZING.md")).expect("docs/FUZZING.md");
    assert!(
        fuzzing.contains("18 of 18 targets show 14400 s"),
        "FUZZING.md no longer has the count the plan quotes"
    );
}

#[test]
fn issue_352_the_fuzz_line_states_the_architectures_of_the_runs() {
    let doc = fs::read_to_string(repo_root().join("docs/RELEASE-0.2.0.md")).expect("docs/RELEASE-0.2.0.md");
    let line = doc.lines().find(|l| l.contains("18 of 18 targets")).expect("the fuzz line");
    assert!(!line.contains("(x86_64)"), "the issue 350 run was native arm64 on the MacBook, not x86_64");
    assert!(line.contains("MacBook"), "the fuzz line does not name the MacBook of the issue 350 run");
    assert!(
        !line.contains("No target ran for 4 hours on both architectures"),
        "four targets ran 4 hours on both architectures"
    );
    for target in
        ["fuzz_decompress_boundary", "fuzz_directory_traversal", "fuzz_raster_index", "fuzz_raster_headers"]
    {
        assert!(
            line.contains(target),
            "the fuzz line does not name `{target}` as a both architecture target"
        );
    }
    assert!(line.contains("20 targets"), "the fuzz line does not say the repository has 20 targets");
    let bins = fs::read_to_string(repo_root().join("fuzz/Cargo.toml"))
        .expect("fuzz/Cargo.toml")
        .matches("[[bin]]")
        .count();
    assert_eq!(bins, 20, "the fuzz line says 20 targets and fuzz/Cargo.toml has {bins}");
}

#[test]
fn issue_352_the_plan_counts_the_members_and_the_semver_rows_agree() {
    let doc = fs::read_to_string(repo_root().join("docs/RELEASE-0.2.0.md")).expect("docs/RELEASE-0.2.0.md");
    assert!(!doc.contains("other thirteen workspace members"), "the other members are twelve of 21");
    assert!(doc.contains("other twelve workspace members"), "the plan does not say twelve");
    for l in doc.lines().filter(|l| l.contains("no semver update required")) {
        assert!(!l.contains("and facade"), "a row lists facade as needing no update while it has 1 major");
    }
    assert!(doc.contains("fe4e471"), "the dry run table does not say which commit follows the recorded head");
}

#[test]
fn issue_352_no_doc_says_a_break_comes_with_0_2_0() {
    for f in ["docs/API.md", "docs/MIGRATION.md", "docs/FREEZE-v1.md"] {
        let text = fs::read_to_string(repo_root().join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        for future in ["come with 0.2.0", "comes with 0.2.0", "will come with 0.2.0"] {
            assert!(!text.contains(future), "{f} still says `{future}`");
        }
    }
    let migration = fs::read_to_string(repo_root().join("docs/MIGRATION.md")).expect("docs/MIGRATION.md");
    assert!(migration.contains("## Breaks in 0.2.0"), "MIGRATION.md has no \"Breaks in 0.2.0\" section");
}
