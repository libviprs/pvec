use crate::json::Json;
use crate::{Outcome, exit};
use pvec_container::identity::{Keyed, id_map};
use pvec_container::integrity::sha256;
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn parse(keys: &str) -> Result<Vec<(Vec<u8>, u64)>, String> {
    keys.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(n, l)| {
            let bad = || format!("pvec: keys line {}: expected <hex key> <hex digest>\n", n + 1);
            let (k, d) = l.split_once(' ').ok_or_else(bad)?;
            let key = unhex(k).ok_or_else(bad)?;
            let digest = u64::from_str_radix(d.trim(), 16).map_err(|_| bad())?;
            Ok((key, digest))
        })
        .collect()
}

fn outcome(exit: u8, human: String, report: Json, code: Option<String>) -> Outcome {
    Outcome { exit, report, human, error_code: code }
}

/// Rebuilds the id map of `artifact` from `keys` (one `<hex key> <hex digest>` line per entity, in entity order), and
/// returns it only when its SHA-256 is the one the artifact's identity header names.
pub fn rebuild(artifact: &[u8], keys: &str) -> (Outcome, Option<Vec<u8>>) {
    let parsed = match parse(keys) {
        Ok(p) => p,
        Err(human) => return (outcome(exit::IO, human, Json::Null, None), None),
    };
    let refused = |human: String, code: Option<&str>| {
        (outcome(exit::REFUSED, human, Json::Null, code.map(str::to_string)), None)
    };
    let reader = match ContainerReader::open(MemorySource::new(artifact), ReaderConfig::default()) {
        Ok(r) => r,
        Err(e) => return refused(format!("pvec: refused: {e}\n"), None),
    };
    let table = match reader.identity_table() {
        Ok(Some(t)) => t,
        Ok(None) => return refused("pvec: the file has no identity section\n".into(), None),
        Err(e) => return refused(format!("pvec: identity refused: {e}\n"), None),
    };
    if parsed.len() != table.len() {
        let human =
            format!("pvec: the keys name {} entities, the artifact holds {}\n", parsed.len(), table.len());
        return (outcome(exit::NONCONFORMING, human, Json::Null, None), None);
    }
    let entities: Vec<Keyed> = parsed.iter().map(|(key, digest)| Keyed { key, digest: *digest }).collect();
    let map = match id_map(&table.header, &entities, &table) {
        Ok(m) => m,
        Err(e) => return refused(format!("pvec: the keys are refused: {e}\n"), Some(e.rule())),
    };
    let matches = sha256(&map) == table.header.id_map;
    let report = Json::object([
        ("command", Json::str("identity rebuild")),
        ("entities", Json::Uint(table.len() as u64)),
        ("id_map_bytes", Json::Uint(map.len() as u64)),
        ("matches_header", Json::Bool(matches)),
    ]);
    if !matches {
        let human = "pvec: the rebuilt id map is not the one the header names; the keys or digests are not the compile's\n";
        return (outcome(exit::NONCONFORMING, human.into(), report, None), None);
    }
    let human = format!("pvec: rebuilt an id map of {} bytes for {} entities\n", map.len(), table.len());
    (outcome(exit::CONFORMS, human, report, None), Some(map))
}

/// `pvec identity rebuild <file.pvec> <keys.txt> <id-map.bin>`: reads the two inputs and writes the map.
pub fn dispatch(positional: &[&str], json: bool) -> (Outcome, bool) {
    let [sub, artifact, keys, out] = positional[..] else {
        return crate::usage("identity takes: rebuild <file.pvec> <keys.txt> <id-map.bin>");
    };
    if sub != "rebuild" {
        return crate::usage(&format!("identity has one subcommand, rebuild, not {sub}"));
    }
    let io = |human: String| (outcome(exit::IO, human, Json::Null, None), false);
    let bytes = match std::fs::read(artifact) {
        Ok(b) => b,
        Err(e) => return io(format!("pvec: cannot read {artifact}: {e}\n")),
    };
    let text = match std::fs::read_to_string(keys) {
        Ok(t) => t,
        Err(e) => return io(format!("pvec: cannot read {keys}: {e}\n")),
    };
    let (outcome, map) = rebuild(&bytes, &text);
    if let Some(map) = map
        && let Err(e) = std::fs::write(out, map)
    {
        return io(format!("pvec: cannot write {out}: {e}\n"));
    }
    (outcome, json)
}
