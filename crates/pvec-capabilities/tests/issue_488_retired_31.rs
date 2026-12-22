#![allow(missing_docs)]

use pvec_capabilities::{CapabilityId, FORMAT_VERSION, Registry, Snapshot, Version, render_markdown};

fn id31() -> CapabilityId {
    CapabilityId::new(31)
}

#[test]
fn issue_488_id_31_is_on_the_retired_list_and_not_live() {
    let registry = Registry::v1();
    assert!(registry.get(id31()).is_none(), "31 is still a live entry");
    assert!(registry.is_retired(id31()), "31 is not retired");
    assert_eq!(registry.entries().len(), 31);
}

#[test]
fn issue_488_the_retired_entry_names_the_capability_and_the_reason() {
    let registry = Registry::v1();
    let entry = registry.retired().iter().find(|r| r.id == id31()).expect("31 is retired");
    assert_eq!(entry.name, "leaf_subblocks");
    for needle in ["failed the index gate on counts", "withdrawn before any release", "ADR 0024", "pvec#488"]
    {
        assert!(entry.reason.contains(needle), "the reason lacks `{needle}`: {}", entry.reason);
    }
}

#[test]
fn issue_488_the_snapshot_has_no_layout_class_and_lists_31_as_retired() {
    let snapshot = Snapshot::from_registry(&Registry::v1());
    assert!(snapshot.entries.iter().all(|e| e.class != "layout"));
    assert!(snapshot.retired.iter().any(|(id, name)| *id == 31 && name == "leaf_subblocks"));
    assert!(!snapshot.render().contains("class = \"layout\""));
}

#[test]
fn issue_488_the_format_version_is_past_the_retirement_step() {
    assert!(FORMAT_VERSION >= Version::new(1, 6, 0));
}

#[test]
fn issue_488_the_generated_document_lists_31_under_retired_ids() {
    let text = render_markdown(&Registry::v1());
    let retired = text.split("## Retired ids").nth(1).expect("a retired section");
    assert!(retired.contains("| 31 | `leaf_subblocks` |"), "{retired}");
    assert!(!text.contains("| layout |"));
}
