//! The measuring rules every baseline report is taken with (issue E1.4, pvec#334): five warm-ups and thirty runs,
//! a median with its p95, p99 and spread, the pin columns that say what was measured, the A/A rules and the
//! cgroup peak. Nothing here starts a process or opens a socket.

use std::collections::BTreeMap;

/// Runs thrown away before the measured ones.
pub const WARMUPS: usize = 5;
/// Measured runs of anything under a second.
pub const RUNS: usize = 30;
/// Sessions of the progressive script.
pub const SESSIONS: usize = 5;

/// What a set of runs came to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    /// Runs kept.
    pub n: usize,
    /// The median.
    pub median: f64,
    /// The 95th percentile, nearest rank.
    pub p95: f64,
    /// The 99th percentile, nearest rank.
    pub p99: f64,
    /// `(max - min) / median`.
    pub spread: f64,
}

fn nearest_rank(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() as f64 * p).ceil() as usize).clamp(1, sorted.len()) - 1]
}

/// The summary of `samples`. An empty slice has no summary: it is all zeros with `n` 0.
pub fn summarize(samples: &[f64]) -> Summary {
    let mut v = samples.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        return Summary { n, median: 0.0, p95: 0.0, p99: 0.0, spread: 0.0 };
    }
    let median = if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 };
    let spread = if median == 0.0 { 0.0 } else { (v[n - 1] - v[0]) / median };
    Summary { n, median, p95: nearest_rank(&v, 0.95), p99: nearest_rank(&v, 0.99), spread }
}

/// Calls `f` (which returns one measurement) [`WARMUPS`] times, drops those, then [`RUNS`] times and
/// summarises the kept ones.
pub fn measure(mut f: impl FnMut() -> f64) -> Summary {
    for _ in 0..WARMUPS {
        f();
    }
    let kept: Vec<f64> = (0..RUNS).map(|_| f()).collect();
    summarize(&kept)
}

impl Summary {
    /// The four tidy rows of the summary: the median under `metric`, then `_p95`, `_p99` and `_spread`.
    pub fn metrics(&self, metric: &str) -> Vec<(String, f64)> {
        vec![
            (metric.to_string(), self.median),
            (format!("{metric}_p95"), self.p95),
            (format!("{metric}_p99"), self.p99),
            (format!("{metric}_spread"), self.spread),
        ]
    }
}

/// The columns every report row carries after its own, in order.
pub const PIN_COLUMNS: [&str; 7] =
    ["commit", "lock_hash", "rustc", "features", "corpus_digest", "kernel", "cpu"];

/// What a row was measured on and with: the seven [`PIN_COLUMNS`], which vary together per run.
#[derive(Clone, Debug, PartialEq)]
pub struct Pins(pub [String; 7]);

impl Pins {
    /// The pins from `get(column)`, an error naming the first one missing or empty.
    pub fn parse(get: impl Fn(&str) -> Option<String>) -> Result<Pins, String> {
        let mut cells: [String; 7] = Default::default();
        for (cell, name) in cells.iter_mut().zip(PIN_COLUMNS) {
            *cell = get(name)
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| format!("the pin {name} is not set"))?
                .replace([',', '\n'], ";");
        }
        Ok(Pins(cells))
    }

    /// The pins from the environment: `PVEC_PIN_COMMIT`, `PVEC_PIN_LOCK_HASH` and so on.
    pub fn from_env() -> Result<Pins, String> {
        Pins::parse(|c| std::env::var(format!("PVEC_PIN_{}", c.to_uppercase())).ok())
    }
}

/// `csv` with the pin columns appended to the header and to every row. A CSV that has them already is an error.
pub fn pin_csv(csv: &str, pins: &Pins) -> Result<String, String> {
    let mut lines = csv.lines();
    let header = lines.next().ok_or("an empty CSV")?;
    if header.split(',').any(|h| h == PIN_COLUMNS[0]) {
        return Err("the CSV already has the pin columns".into());
    }
    let tail = pins.0.join(",");
    let mut out = format!("{header},{}\n", PIN_COLUMNS.join(","));
    for line in lines {
        out.push_str(&format!("{line},{tail}\n"));
    }
    Ok(out)
}

/// `csv` without the pin columns, which is what the parsers of the older report tests read. A CSV without them
/// comes back as it is.
pub fn strip_pins(csv: &str) -> String {
    let Some(header) = csv.lines().next() else { return csv.to_string() };
    let cols: Vec<&str> = header.split(',').collect();
    if cols.len() < PIN_COLUMNS.len() || cols[cols.len() - PIN_COLUMNS.len()..] != PIN_COLUMNS {
        return csv.to_string();
    }
    let keep = cols.len() - PIN_COLUMNS.len();
    let mut out = String::new();
    for line in csv.lines() {
        out.push_str(&line.split(',').take(keep).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

fn triples(csv: &str) -> Vec<(String, String, f64)> {
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
    let at = |name: &str| header.iter().position(|h| *h == name);
    let tidy = at("metric").zip(at("value"));
    let keys: Vec<usize> =
        ["table", "entry", "platform", "curve", "transform", "budget_px", "arm", "param", "host"]
            .iter()
            .filter_map(|k| at(k))
            .collect();
    let mut out = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() != header.len() {
            continue;
        }
        let key = keys.iter().map(|i| f[*i]).collect::<Vec<_>>().join("/");
        match tidy {
            Some((m, v)) => {
                if let Ok(x) = f[v].parse::<f64>() {
                    out.push((key, f[m].to_string(), x));
                }
            }
            None => {
                for (i, h) in header.iter().enumerate() {
                    if !keys.contains(&i) && !PIN_COLUMNS.contains(h) {
                        if let Ok(x) = f[i].parse::<f64>() {
                            out.push((key.clone(), h.to_string(), x));
                        }
                    }
                }
            }
        }
    }
    out
}

/// The A/A rules from pairs of runs of the same commit, one pair per report: per metric, the widest
/// `|a - b| / mean` over every case both runs of a pair have a number for. The text is the `[spread]` table of
/// `docs/bench/rules.toml`.
pub fn aa_rules(pairs: &[(&str, &str)]) -> Result<String, String> {
    let mut worst: BTreeMap<String, f64> = BTreeMap::new();
    for (a, b) in pairs {
        let second: BTreeMap<(String, String), f64> =
            triples(b).into_iter().map(|(k, m, v)| ((k, m), v)).collect();
        for (k, m, x) in triples(a) {
            let Some(y) = second.get(&(k, m.clone())) else { continue };
            let mean = (x + y) / 2.0;
            let s = if mean == 0.0 { 0.0 } else { (x - y).abs() / mean.abs() };
            let w = worst.entry(m).or_insert(0.0);
            *w = w.max(s);
        }
    }
    if worst.is_empty() {
        return Err("the two runs share no metric".into());
    }
    let mut out = String::from("# written by `harness aa-rules` from two runs of one commit\n[spread]\n");
    for (m, s) in worst {
        out.push_str(&format!("\"{m}\" = {s:.4}\n"));
    }
    Ok(out)
}

/// The load samples of one pass: when the job started and ended, and the one-minute load at each sample.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadRun {
    /// Seconds since the epoch at the start of the job.
    pub start: u64,
    /// Seconds since the epoch at the end of the job.
    pub end: u64,
    /// `(seconds since the epoch, one-minute load)` per sample, in file order.
    pub samples: Vec<(u64, f64)>,
}

impl LoadRun {
    /// The `start`, `sample` and `end` lines the sampler in `tools/bench-host.sh` writes. A file without a start,
    /// an end or a sample, or with a line that is none of those, is an error.
    pub fn parse(text: &str) -> Result<LoadRun, String> {
        let (mut start, mut end, mut samples) = (None, None, Vec::new());
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let f: Vec<&str> = line.split_whitespace().collect();
            let second = |i: usize| {
                f.get(i).and_then(|v| v.parse::<u64>().ok()).ok_or_else(|| format!("bad line: {line}"))
            };
            match f.first().copied() {
                Some("start") => start = Some(second(1)?),
                Some("end") => end = Some(second(1)?),
                Some("sample") => {
                    let load = f
                        .get(2)
                        .and_then(|v| v.parse::<f64>().ok())
                        .ok_or_else(|| format!("bad line: {line}"))?;
                    samples.push((second(1)?, load));
                }
                _ => return Err(format!("bad line: {line}")),
            }
        }
        if samples.is_empty() {
            return Err("no load samples".into());
        }
        Ok(LoadRun { start: start.ok_or("no start line")?, end: end.ok_or("no end line")?, samples })
    }

    /// Whether the load stayed at or under 2 at every sample, not only at the last one.
    pub fn quiet(&self) -> bool {
        self.samples.iter().all(|(_, load)| *load <= 2.0)
    }
}

/// A JSON value, as much of one as a run document needs.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A finite number.
    Num(f64),
    /// A string.
    Str(String),
    /// An array.
    Arr(Vec<Json>),
    /// An object, members in insertion order.
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// The value at a dotted path: object members by name, array items by index.
    pub fn at(&self, path: &str) -> Option<&Json> {
        path.split('.').try_fold(self, |v, key| match v {
            Json::Obj(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            Json::Arr(items) => key.parse::<usize>().ok().and_then(|i| items.get(i)),
            _ => None,
        })
    }

    /// The number, if this is one.
    pub fn as_f64(&self) -> Option<f64> {
        if let Json::Num(n) = self { Some(*n) } else { None }
    }

    /// The string, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        if let Json::Str(s) = self { Some(s) } else { None }
    }

    /// The boolean, if this is one.
    pub fn as_bool(&self) -> Option<bool> {
        if let Json::Bool(b) = self { Some(*b) } else { None }
    }

    /// Whether this is `null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }

    /// The compact JSON text.
    pub fn render(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(b) => b.to_string(),
            Json::Num(n) if n.fract() == 0.0 && n.abs() < 9e15 => format!("{}", *n as i64),
            Json::Num(n) => format!("{n}"),
            Json::Str(s) => {
                let mut out = String::from("\"");
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                        c => out.push(c),
                    }
                }
                out.push('"');
                out
            }
            Json::Arr(items) => format!("[{}]", items.iter().map(Json::render).collect::<Vec<_>>().join(",")),
            Json::Obj(members) => format!(
                "{{{}}}",
                members
                    .iter()
                    .map(|(k, v)| format!("{}:{}", Json::Str(k.clone()).render(), v.render()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}

fn obj(members: Vec<(&str, Json)>) -> Json {
    Json::Obj(members.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn text(v: impl Into<String>) -> Json {
    Json::Str(v.into())
}

fn maybe(v: Option<String>) -> Json {
    v.map_or(Json::Null, Json::Str)
}

fn iso(seconds: u64) -> String {
    let z = (seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let s = seconds % 86_400;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z", s / 3600, s % 3600 / 60, s % 60)
}

fn kind_and_unit(metric: &str) -> (&'static str, &'static str) {
    let spread = metric.ends_with("_spread");
    let base = ["_spread", "_p95", "_p99"].iter().find_map(|s| metric.strip_suffix(s)).unwrap_or(metric);
    let (kind, unit) = if base.contains("peak") {
        ("peak", if base.contains("kib") { "kib" } else { "bytes" })
    } else if base.contains("bytes") {
        ("bytes", "bytes")
    } else if base.contains("mib_s") || base.contains("_per_s") {
        ("time", "per_s")
    } else if base.ends_with("_ns") {
        ("time", "ns")
    } else if base.ends_with("_ms") {
        ("time", "ms")
    } else if base.ends_with("_s") {
        ("time", "s")
    } else {
        ("count", "count")
    };
    (kind, if spread { "ratio" } else { unit })
}

/// The digest of the artifact an entry of the corpus builds: FNV-1a over its bytes, the `artifact` digest
/// of `issue_413_corpus_digests`. An entry the corpus does not know has none.
pub fn fixture_digest(entry: &str) -> Option<String> {
    let bytes = crate::Spec::named(entry)?.artifact().ok()?;
    let hash = bytes
        .iter()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3));
    Some(format!("fnv1a64:{hash:#018x}"))
}

/// A `bench-run` document from pinned report rows and the load samples of the job that took them. `get` gives
/// the run fields the rows never carried (`suite`, `role`, `host_name`, `os`, `arch`, `ncpu`,
/// `container_cpus`, `container_memory`, `emulated`, `allow_dirty`, `cargo`, `build_profile`, `build_flags`,
/// `rustflags`, `debug_assertions`, `driver`, `queue_job`, `ticket`), `digest` the digest of a fixture. The
/// second value names every field the schema requires that came out empty.
pub fn export(
    csv: &str,
    load: &LoadRun,
    get: impl Fn(&str) -> Option<String>,
    digest: impl Fn(&str) -> Option<String>,
) -> Result<(Json, Vec<String>), String> {
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().ok_or("an empty CSV")?.split(',').collect();
    let first: Vec<&str> = lines.next().ok_or("a CSV without rows")?.split(',').collect();
    let pins = Pins::parse(|c| {
        header.iter().position(|h| *h == c).and_then(|i| first.get(i)).map(|v| v.to_string())
    })?;
    let [commit, lock_hash, rustc, features, corpus_digest, kernel, cpu] = pins.0;
    let (commit, dirty) = match commit.strip_suffix("-dirty") {
        Some(clean) => (clean.to_string(), true),
        None => (commit, false),
    };
    let rows = triples(csv);
    if rows.is_empty() {
        return Err("no numeric rows".into());
    }
    let mut entries: Vec<&str> = Vec::new();
    if let Some(at) = header.iter().position(|h| *h == "entry") {
        for line in csv.lines().skip(1) {
            if let Some(entry) = line.split(',').nth(at).filter(|e| !entries.contains(e)) {
                entries.push(entry);
            }
        }
    }
    let flag = |name: &str| get(name).and_then(|v| v.parse::<bool>().ok()).map_or(Json::Null, Json::Bool);
    let ncpu = get("ncpu").and_then(|v| v.parse::<f64>().ok());
    let host = get("host_name");
    let cores = ncpu.map_or(Json::Null, Json::Num);
    let sample = |load: f64| vec![("cores", cores.clone()), ("loadAvg1m", Json::Num(load))];
    let (first_load, last_load) = (load.samples[0].1, load.samples[load.samples.len() - 1].1);
    let limits = match (get("container_cpus").and_then(|v| v.parse::<f64>().ok()), get("container_memory")) {
        (Some(cpus), Some(memory)) => obj(vec![("cpus", Json::Num(cpus)), ("memory", text(memory))]),
        _ => Json::Null,
    };
    let doc = obj(vec![
        ("schema", text("bench-run")),
        ("schemaVersion", Json::Num(1.0)),
        ("family", text("bench-run")),
        ("suite", maybe(get("suite"))),
        ("role", maybe(get("role"))),
        ("startedAt", text(iso(load.start))),
        ("finishedAt", text(iso(load.end))),
        (
            "provenance",
            obj(vec![
                ("hostName", maybe(host.clone())),
                ("os", maybe(get("os"))),
                ("arch", maybe(get("arch"))),
                ("cpuModel", text(cpu)),
                ("ncpu", cores.clone()),
                ("kernel", text(kernel)),
                ("containerLimits", limits),
                ("emulated", flag("emulated")),
                ("commit", text(commit.clone())),
                ("dirty", Json::Bool(dirty)),
                ("allowDirty", Json::Bool(get("allow_dirty").as_deref() == Some("true"))),
                ("pvec", obj(vec![("commit", text(commit.clone())), ("dirty", Json::Bool(dirty))])),
                ("library", Json::Null),
                (
                    "node",
                    obj(vec![
                        ("rustc", text(rustc)),
                        ("cargo", maybe(get("cargo"))),
                        ("buildProfile", maybe(get("build_profile"))),
                        ("buildFlags", maybe(get("build_flags"))),
                        ("rustflags", maybe(get("rustflags"))),
                        ("debugAssertions", flag("debug_assertions")),
                        ("features", Json::Arr(features.split(';').map(text).collect())),
                    ]),
                ),
                ("lockfileHash", text(lock_hash)),
            ]),
        ),
        (
            "load",
            obj(vec![
                ("before", obj(sample(first_load))),
                (
                    "during",
                    Json::Arr(
                        load.samples
                            .iter()
                            .map(|(at, l)| {
                                let mut members = vec![("at", text(iso(*at)))];
                                members.extend(sample(*l));
                                obj(members)
                            })
                            .collect(),
                    ),
                ),
                ("after", obj(sample(last_load))),
            ]),
        ),
        (
            "harness",
            obj(vec![
                ("name", text("pvec-bench")),
                ("version", text(env!("CARGO_PKG_VERSION"))),
                ("commit", text(commit)),
                ("driver", maybe(get("driver"))),
                ("queueJob", maybe(get("queue_job"))),
                ("ticket", maybe(get("ticket"))),
            ]),
        ),
        (
            "fixtures",
            Json::Arr(
                entries
                    .iter()
                    .map(|e| obj(vec![("id", text(format!("pvec/{e}"))), ("digest", maybe(digest(e)))]))
                    .collect(),
            ),
        ),
        ("corpusLockDigest", text(corpus_digest)),
        (
            "protocol",
            obj(vec![
                ("warmups", Json::Num(WARMUPS as f64)),
                ("runs", Json::Num(RUNS as f64)),
                ("statistic", text("median")),
            ]),
        ),
        (
            "rows",
            Json::Arr(
                rows.iter()
                    .map(|(key, metric, value)| {
                        let (kind, unit) = kind_and_unit(metric);
                        let id = if key.is_empty() { metric.clone() } else { format!("{key}/{metric}") };
                        obj(vec![
                            ("metric", text(id)),
                            ("kind", text(kind)),
                            ("value", Json::Num(*value)),
                            ("unit", text(unit)),
                            ("host", maybe(host.clone())),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]);
    let required = [
        "suite",
        "role",
        "startedAt",
        "provenance.hostName",
        "provenance.os",
        "provenance.arch",
        "provenance.cpuModel",
        "provenance.ncpu",
        "provenance.containerLimits",
        "provenance.emulated",
        "provenance.kernel",
        "provenance.node.rustc",
        "provenance.node.cargo",
        "provenance.lockfileHash",
        "harness.name",
        "harness.version",
        "harness.commit",
        "harness.driver",
    ];
    let empty = |path: &str| doc.at(path).is_none_or(|v| v.is_null() || v.as_str() == Some(""));
    let mut unfilled: Vec<String> = required.iter().filter(|p| empty(p)).map(|p| p.to_string()).collect();
    unfilled.extend(
        (0..entries.len())
            .filter(|i| empty(&format!("fixtures.{i}.digest")))
            .map(|i| format!("fixtures[{i}].digest")),
    );
    if host.is_none() {
        unfilled.push("rows[].host".into());
    }
    Ok((doc, unfilled))
}
