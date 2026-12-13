use crate::json::Json;
use crate::{Outcome, exit};
use pvec_container::identity::{IdMap, IdentityHeader, IdentityTable};
use pvec_container::integrity::sha256;
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;
use pvec_entity::EntityId;
use std::collections::BTreeSet;

struct Revision {
    header: IdentityHeader,
    table: IdentityTable,
    map: IdMap,
    map_matches_header: bool,
    artifact_digest: Option<[u8; 32]>,
}

fn load(artifact: &[u8], map: &[u8], name: &str) -> Result<Revision, String> {
    let reader = ContainerReader::open(MemorySource::new(artifact), ReaderConfig::default())
        .map_err(|e| format!("{name} is refused: {e}"))?;
    let table = match reader.identity_table() {
        Ok(Some(t)) => t,
        Ok(None) => return Err(format!("{name} has no identity section")),
        Err(e) => return Err(format!("the identity section of {name} is refused: {e}")),
    };
    let decoded = IdMap::decode(map).map_err(|e| format!("the id map of {name} is refused: {e}"))?;
    Ok(Revision {
        header: table.header.clone(),
        map_matches_header: sha256(map) == table.header.id_map,
        map: decoded,
        artifact_digest: reader.manifest().artifact_digest,
        table,
    })
}

fn rows(r: &Revision) -> Vec<(u64, u32)> {
    let mut rows: Vec<(u64, u32)> = (0..r.table.len() as u32)
        .filter_map(|i| {
            let e = EntityId::new(i).ok()?;
            Some((r.table.stable_id(e)?.get(), r.table.changed_at(e)?))
        })
        .collect();
    rows.sort_unstable();
    rows
}

/// `pvec identity check <old.pvec> <old-map.bin> <new.pvec> <new-map.bin> [--same-inputs]`: the `identity` conformance case, which checks a second revision of a lineage against the promises of `docs/IDENTITY.md` section 1 from the artifacts and their id maps alone. With `--same-inputs` the two are instead two compiles of the same inputs and must be the same bytes.
pub fn dispatch(positional: &[&str], same_inputs: bool, json: bool) -> (Outcome, bool) {
    fn chain(old: &Revision, new: &Revision) -> Vec<(&'static str, bool)> {
        let lineage = old.header.lineage == new.header.lineage && old.header.scheme == new.header.scheme;
        let ordinal = old.header.ordinal.checked_add(1) == Some(new.header.ordinal);
        let parent = old.artifact_digest == Some(new.header.parent);
        let agrees = |r: &Revision| {
            let mut from_map: Vec<(u64, u32)> =
                r.map.iter().map(|(_, rec)| (rec.id.get(), rec.changed_at)).collect();
            from_map.sort_unstable();
            from_map == rows(r)
        };
        let (mut kept_ids, mut changed_at, mut added, mut retired) = (true, true, Vec::new(), Vec::new());
        for (key, n) in new.map.iter() {
            match old.map.get(key) {
                Some(o) => {
                    kept_ids &= o.id == n.id;
                    let expected = if o.digest == n.digest { o.changed_at } else { new.header.ordinal };
                    changed_at &= n.changed_at == expected;
                }
                None => {
                    added.push(n.id.get());
                    changed_at &= n.changed_at == new.header.ordinal;
                }
            }
        }
        for (key, o) in old.map.iter() {
            if new.map.get(key).is_none() {
                retired.push(o.id.get());
            }
        }
        added.sort_unstable();
        let first = old.header.next_id;
        let allocated = added.iter().enumerate().all(|(i, id)| *id == first + i as u64)
            && new.header.next_id == first + added.len() as u64;
        let live: BTreeSet<u64> = new.map.iter().map(|(_, r)| r.id.get()).collect();
        let not_reused =
            retired.iter().all(|id| !live.contains(id)) && new.header.next_id >= old.header.next_id;
        vec![
            ("same_lineage", lineage),
            ("consecutive_ordinal", ordinal),
            ("parent_is_the_old_artifact", parent),
            ("old_map_is_the_one_named", old.map_matches_header),
            ("new_map_is_the_one_named", new.map_matches_header),
            ("old_map_agrees_with_artifact", agrees(old)),
            ("new_map_agrees_with_artifact", agrees(new)),
            ("kept_keys_keep_their_ids", kept_ids),
            ("changed_at_follows_the_digest", changed_at),
            ("new_keys_get_the_next_ids", allocated),
            ("retired_ids_are_not_reused", not_reused),
        ]
    }
    let [old_file, old_map, new_file, new_map] = positional[..] else {
        return crate::usage("identity check takes: <old.pvec> <old-map.bin> <new.pvec> <new-map.bin>");
    };
    let done = |code: u8, human: String, report: Json| {
        let as_json = json && report != Json::Null;
        (Outcome { exit: code, report, human, error_code: None }, as_json)
    };
    let mut files = Vec::new();
    for path in [old_file, old_map, new_file, new_map] {
        match std::fs::read(path) {
            Ok(b) => files.push(b),
            Err(e) => return done(exit::IO, format!("pvec: cannot read {path}: {e}\n"), Json::Null),
        }
    }
    let [old_bytes, old_map_bytes, new_bytes, new_map_bytes] = &files[..] else { unreachable!("four files") };
    let (old, new) =
        match (load(old_bytes, old_map_bytes, old_file), load(new_bytes, new_map_bytes, new_file)) {
            (Ok(o), Ok(n)) => (o, n),
            (Err(e), _) | (_, Err(e)) => return done(exit::REFUSED, format!("pvec: {e}\n"), Json::Null),
        };
    let checks = if same_inputs {
        vec![
            ("artifacts_are_the_same_bytes", old_bytes == new_bytes),
            ("id_maps_are_the_same_bytes", old_map_bytes == new_map_bytes),
        ]
    } else {
        chain(&old, &new)
    };
    let conforms = checks.iter().all(|c| c.1);
    let report = Json::object([
        ("command", Json::str("identity check")),
        ("mode", Json::str(if same_inputs { "same-inputs" } else { "chain" })),
        ("old_entities", Json::Uint(old.table.len() as u64)),
        ("new_entities", Json::Uint(new.table.len() as u64)),
        (
            "checks",
            Json::Array(
                checks
                    .iter()
                    .map(|(name, ok)| Json::object([("name", Json::str(*name)), ("ok", Json::Bool(*ok))]))
                    .collect(),
            ),
        ),
        ("conforms", Json::Bool(conforms)),
    ]);
    let failed: Vec<&str> = checks.iter().filter(|c| !c.1).map(|c| c.0).collect();
    if conforms {
        let human = format!("pvec: identity conforms ({} checks)\n", checks.len());
        return done(exit::CONFORMS, human, report);
    }
    done(exit::NONCONFORMING, format!("pvec: identity does not conform: {}\n", failed.join(", ")), report)
}
