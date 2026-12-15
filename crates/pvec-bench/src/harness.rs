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

/// A CSV as `(key, metric, value)` triples. A tidy report has a `metric` and a `value` column and every column
/// before `value` that names the case is the key; a wide one has the entry, the arm, the platform and the host
/// as the key and every column that holds a number as a metric.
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
