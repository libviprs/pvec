#![allow(missing_docs)]

use pvec_checks::repo_root;
use std::fs;

const MODULES: &[&str] = &[
    "crates/pvec-container/src/identity.rs",
    "crates/pvec-container/src/spill_writer.rs",
    "crates/pvec-container/src/spill.rs",
    "crates/pvec-container/src/engine.rs",
    "crates/pvec-container/src/reader.rs",
    "crates/pvec-container/src/limits.rs",
    "crates/pvec-container/src/compress.rs",
    "crates/pvec-container/src/blocks/aligned.rs",
    "crates/pvec-components/src/source_revision.rs",
    "crates/pvec-codec/src/decode.rs",
    "crates/pvec-stream/src/viewport.rs",
];

const NEEDLES: &[&str] =
    &["Vec::with_capacity(", "HashSet::with_capacity(", "HashMap::with_capacity(", "vec!["];

const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "crates/pvec-container/src/identity.rs",
        "records.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "room",
        "the entity count of the file, held to LIMIT-07 by the reader before any page is read and reserved from the accountant at 16 bytes an entity before the first page is fetched",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "room",
        "the entity count of the file, held to LIMIT-07 by the reader before any page is read and reserved from the accountant at 16 bytes an entity before the first page is fetched",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "count",
        "the row count of one id page, which the caller has held to IDS_PER_PAGE before any row is read",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "links.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "MAP_FIXED+self.records.iter().map(|(k,_)|k.len()+22).sum::<usize>()",
        "the encoded size of an in-memory map whose records decode held to the key limit and to the bytes of the block",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "order.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "entities.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "entities.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "entities.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "entities.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/identity.rs",
        "countasusize",
        "the entity count of the file taken from the directory after LIMIT-07 and LIMIT-08 held it, and the identity table is charged to the accountant (E3.8)",
    ),
    (
        "crates/pvec-container/src/spill_writer.rs",
        "96+self.tag.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/spill_writer.rs",
        "n",
        "a count read through Cursor::count, which refuses one the rest of the record cannot hold at its element size",
    ),
    (
        "crates/pvec-container/src/spill_writer.rs",
        "n",
        "a count read through Cursor::count, which refuses one the rest of the record cannot hold at its element size",
    ),
    (
        "crates/pvec-container/src/spill_writer.rs",
        "t",
        "a count read through Cursor::count, which refuses one the rest of the record cannot hold at its element size",
    ),
    (
        "crates/pvec-container/src/spill_writer.rs",
        "16+s.payload.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/spill_writer.rs",
        "chunk.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/spill_writer.rs",
        "ids.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/spill.rs",
        "self.runs.len().div_ceil(FAN_IN)",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/spill.rs",
        "self.runs.len().div_ceil(FAN_IN)",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/engine.rs",
        "records.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/engine.rs",
        "self.entries.len()",
        "the block directory entries, whose count LIMIT-06 held before the directory was parsed",
    ),
    (
        "crates/pvec-container/src/reader.rs",
        "ids.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/reader.rs",
        "ids.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/reader.rs",
        "ids.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/reader.rs",
        "request.blocks.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/reader.rs",
        "chunks.len()*6",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-container/src/compress.rs",
        "declared",
        "the public owned decode, which refuses a declared length above the default block limit before it allocates; the reader decodes through decompress_into into storage the accountant reserved",
    ),
    (
        "crates/pvec-container/src/blocks/aligned.rs",
        "bytes.len().div_ceil(8)",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-components/src/source_revision.rs",
        "FIXED+r.label.len()",
        "the encoded size of a record whose label is held to 255 bytes by the SRC rules",
    ),
    (
        "crates/pvec-stream/src/viewport.rs",
        "first.len()",
        "sized by a slice or collection already in memory that the caller owns, not by a count read from the file",
    ),
    (
        "crates/pvec-codec/src/decode.rs",
        "kind_count",
        "checked just above against the bytes left in the block at 8 bytes a kind",
    ),
    (
        "crates/pvec-codec/src/decode.rs",
        "width",
        "the column count of a fixed kind, a constant of the kind and at most 8",
    ),
    (
        "crates/pvec-codec/src/decode.rs",
        "n",
        "the row count of a section, whose id column was read first and checked against the bytes left",
    ),
];

fn production_code(src: &str) -> String {
    let end = src.find("#[cfg(test)]").unwrap_or(src.len());
    src[..end].lines().map(|l| l.find("//").map_or(l, |i| &l[..i])).collect::<Vec<_>>().join("\n")
}

fn closing(code: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

fn top_level_semicolon(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn sizes(code: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for needle in NEEDLES {
        let mut from = 0;
        while let Some(i) = code[from..].find(needle) {
            let start = from + i;
            let open = start + needle.len() - 1;
            from = start + needle.len();
            let Some(close) = closing(code, open) else { continue };
            let inner = &code[open + 1..close];
            let arg = if needle.starts_with("vec!") {
                match top_level_semicolon(inner) {
                    Some(s) => &inner[s + 1..],
                    None => continue,
                }
            } else {
                inner
            };
            let arg: String = arg.split_whitespace().collect();
            found.push((needle.trim_end_matches(['(', '[']).to_string(), arg));
        }
    }
    found
}

fn bounded_by_construction(arg: &str) -> bool {
    if arg.contains(".min(") {
        return true;
    }
    arg.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|t| !t.is_empty()).all(|t| {
        t.chars().next().is_some_and(|c| c.is_ascii_digit())
            || t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    })
}

fn unchecked(src: &str) -> Vec<(String, String)> {
    sizes(&production_code(src)).into_iter().filter(|(_, arg)| !bounded_by_construction(arg)).collect()
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn every_allocation_sized_by_the_file_in_the_epic_e_modules_is_on_the_named_allowlist() {
    let mut open = Vec::new();
    let mut seen: Vec<(String, String, String)> = Vec::new();
    for rel in MODULES {
        for (kind, arg) in unchecked(&read(rel)) {
            seen.push((rel.to_string(), kind, arg));
        }
    }
    let mut allowed: Vec<(String, String, String)> =
        ALLOWED.iter().map(|(f, a, _)| (f.to_string(), String::new(), a.to_string())).collect();
    for (f, kind, arg) in &seen {
        match allowed.iter().position(|(af, _, aa)| af == f && aa == arg) {
            Some(p) => {
                allowed.remove(p);
            }
            None => open.push(format!("{f}: {kind} sized by {arg}")),
        }
    }
    assert!(
        open.is_empty(),
        "{} allocation site(s) sized by a value that is not a constant, not capped and not on the allowlist:\n{}",
        open.len(),
        open.join("\n")
    );
}

#[test]
fn an_allowlist_entry_that_no_longer_matches_a_site_is_removed() {
    let mut seen: Vec<(String, String)> = Vec::new();
    for rel in MODULES {
        for (_, arg) in unchecked(&read(rel)) {
            seen.push((rel.to_string(), arg));
        }
    }
    let mut stale = Vec::new();
    for (f, a, _) in ALLOWED {
        match seen.iter().position(|(sf, sa)| sf == f && sa == a) {
            Some(p) => {
                seen.remove(p);
            }
            None => stale.push(format!("{f}: {a}")),
        }
    }
    assert!(stale.is_empty(), "allowlist entries with no site:\n{}", stale.join("\n"));
}

#[test]
fn every_allowlist_entry_names_why_the_size_is_safe() {
    for (f, a, reason) in ALLOWED {
        assert!(reason.split_whitespace().count() >= 4, "{f}: {a} has no reason");
    }
}

#[test]
fn a_count_read_from_the_file_is_caught() {
    let found = unchecked(
        "fn f(count: usize) { let v: Vec<u8> = Vec::with_capacity(count); let w = vec![0u8; count * 8]; }",
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_constant_a_literal_and_a_capped_count_pass() {
    let found = unchecked(
        "fn f(count: usize) { let a = Vec::<u8>::with_capacity(HEADER_LEN + 8); let b = vec![0u8; 64 * 1024]; let c = Vec::<u8>::with_capacity(count.min(b.len() / 22)); }",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_site_after_the_test_module_starts_is_not_production_code() {
    let found = unchecked("fn f() {}\n#[cfg(test)]\nmod tests { fn g(n: usize) { let v = vec![0; n]; } }");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_line_comment_is_not_a_site() {
    let found = unchecked("fn f() {\n    let x = 1; // Vec::with_capacity(n)\n}");
    assert!(found.is_empty(), "{found:?}");
}
