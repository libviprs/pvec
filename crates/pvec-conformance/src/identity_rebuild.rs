use crate::json::Json;
use crate::{Outcome, exit};
use pvec_container::identity::{Keyed, id_map};
use pvec_container::integrity::sha256;
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;

/// `pvec identity rebuild <file.pvec> <keys.txt> <id-map.bin>`: rebuilds the id map of a file from one
/// `<hex key> <hex digest>` line per entity, and writes it only when its SHA-256 is the one the identity header names.
pub fn dispatch(positional: &[&str], json: bool) -> (Outcome, bool) {
    let [sub, artifact, keys, out] = positional[..] else {
        return crate::usage("identity takes: rebuild <file.pvec> <keys.txt> <id-map.bin>");
    };
    if sub != "rebuild" {
        return crate::usage(&format!("identity has one subcommand, rebuild, not {sub}"));
    }
    let done = |code: u8, human: String, report: Json, rule: Option<&str>| {
        let as_json = json && report != Json::Null;
        (Outcome { exit: code, report, human, error_code: rule.map(str::to_string) }, as_json)
    };
    let io = |human: String| done(exit::IO, human, Json::Null, None);
    let refused = |human: String, rule: Option<&str>| done(exit::REFUSED, human, Json::Null, rule);
    let bytes = match std::fs::read(artifact) {
        Ok(b) => b,
        Err(e) => return io(format!("pvec: cannot read {artifact}: {e}\n")),
    };
    let text = match std::fs::read_to_string(keys) {
        Ok(t) => t,
        Err(e) => return io(format!("pvec: cannot read {keys}: {e}\n")),
    };
    let mut parsed: Vec<(Vec<u8>, u64)> = Vec::new();
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let hex = |s: &str| -> Option<Vec<u8>> {
            let ok = s.len() % 2 == 0 && s.is_ascii();
            ok.then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())?
        };
        let fields =
            line.split_once(' ').and_then(|(k, d)| Some((hex(k)?, u64::from_str_radix(d.trim(), 16).ok()?)));
        match fields {
            Some(f) => parsed.push(f),
            None => return io(format!("pvec: keys line {}: expected <hex key> <hex digest>\n", n + 1)),
        }
    }
    let reader = match ContainerReader::open(MemorySource::new(bytes.as_slice()), ReaderConfig::default()) {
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
        return done(exit::NONCONFORMING, human, Json::Null, None);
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
        return done(exit::NONCONFORMING, human.into(), report, None);
    }
    if let Err(e) = std::fs::write(out, &map) {
        return io(format!("pvec: cannot write {out}: {e}\n"));
    }
    let human = format!("pvec: rebuilt an id map of {} bytes for {} entities\n", map.len(), table.len());
    done(exit::CONFORMS, human, report, None)
}
