#![allow(missing_docs)]

use pvec::unstable::CELL_CAPACITY;
use pvec::{Bounds2, Curve, EntityId, Manifest, PvecWriter};
use pvec_container::integrity::Sha256;
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::ReadAtSource;
use pvec_geometry::{Point2, Polyline};
use std::io::Write;
use std::time::Instant;

#[path = "support/files.rs"]
mod files;

use files::{FileAt, peak_rss_kib};

struct Hash(Sha256, u64, Option<std::io::BufWriter<std::fs::File>>);

impl Write for Hash {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        self.1 += buf.len() as u64;
        if let Some(file) = &mut self.2 {
            file.write_all(buf)?;
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.2.as_mut().map_or(Ok(()), Write::flush)
    }
}

const SCHEME: u16 = 5;

fn hex(d: [u8; 32]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let all: Vec<String> = std::env::args().collect();
    let identity = all.iter().find_map(|s| s.strip_prefix("identity=")).unwrap_or("off").to_string();
    assert!(["off", "first", "second"].contains(&identity.as_str()), "identity is off, first or second");
    let a: Vec<String> = all.iter().filter(|s| !s.starts_with("identity=")).cloned().collect();
    let (mode, shape) = (a[1].as_str(), a[2].as_str());
    let n: u32 = a[3].parse().expect("entities");
    let budget_mib: u64 = a.get(4).map_or(64, |v| v.parse().expect("budget MiB"));
    let root = a.get(5).cloned().unwrap_or_else(|| std::env::temp_dir().to_string_lossy().into_owned());
    let manifest = Manifest {
        metres_per_unit: 1.0,
        bounds: Bounds2 { min: [0.0, 0.0], max: [100_000.0, 100_000.0] },
        capabilities: Vec::new(),
        producer_id: "writer-memory".into(),
        producer_version: "1".into(),
    };
    let mut w = match shape {
        "indexed" => PvecWriter::new_indexed(manifest, CELL_CAPACITY, Some(0.05)).unwrap(),
        "streaming" => {
            assert_eq!(mode, "spill", "the streaming writer is always spilled");
            let root = std::path::Path::new(&root);
            PvecWriter::new_streaming(manifest, CELL_CAPACITY, Some(0.05), root, budget_mib << 20).unwrap()
        }
        _ => PvecWriter::new(manifest).unwrap(),
    };
    if mode == "spill" && shape != "streaming" {
        w = w.with_spill(std::path::Path::new(&root), budget_mib << 20).unwrap();
    }
    let revision_file = |revision: &str, extension: &str| {
        std::path::Path::new(&root).join(format!("identity-{n}-{revision}.{extension}"))
    };
    if identity == "second" {
        let parent = revision_file("first", "pvec");
        if !parent.exists() || !revision_file("first", "map").exists() {
            let mut args: Vec<String> =
                all[1..].iter().filter(|s| !s.starts_with("identity=")).cloned().collect();
            args.push("identity=first".into());
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(args)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(status.success(), "the first revision did not write");
        }
        let file = std::fs::File::open(&parent).unwrap();
        let len = file.metadata().unwrap().len();
        let first =
            ContainerReader::open(ReadAtSource::new(FileAt(file), len), ReaderConfig::default()).unwrap();
        let stream = pvec::unstable::PreviousStream {
            header: first.identity().unwrap().expect("the first revision has identity"),
            artifact_digest: first.manifest().artifact_digest.expect("the first revision is sealed"),
            map: Box::new(std::fs::File::open(revision_file("first", "map")).unwrap()),
        };
        w.identity_streamed(SCHEME, b"", Some(stream)).unwrap();
    } else if identity == "first" {
        w.identity(SCHEME, b"writer-memory", None).unwrap();
    }
    let started = Instant::now();
    let entities: Box<dyn Iterator<Item = (u64, bool)>> = if identity == "second" {
        Box::new(
            (0..n)
                .filter(|i| i % 20 != 7)
                .map(|i| (u64::from(i), i % 20 == 3))
                .chain((0..n / 20).map(move |k| (u64::from(n) + u64::from(k), false))),
        )
    } else {
        Box::new((0..n).map(|i| (u64::from(i), false)))
    };
    for (j, (key, edited)) in entities.enumerate() {
        let x = f64::from((key % 1000) as u32) * 10.0 + if edited { 1.0 } else { 0.0 };
        let y = f64::from((key / 1000) as u32) * 10.0;
        let p = Polyline::new(vec![Point2 { x, y }, Point2 { x: x + 4.0, y: y + 3.0 }]).unwrap();
        let id = EntityId::new(j as u32).unwrap();
        if identity == "off" {
            w.push(id, &Curve::Polyline(p)).unwrap();
        } else {
            w.push_keyed(id, &key.to_be_bytes(), &Curve::Polyline(p)).unwrap();
        }
    }
    let pushed = started.elapsed().as_secs_f64();
    let before = peak_rss_kib();
    let finishing = Instant::now();
    let mut id_map_bytes = 0;
    let (len, digest) = if identity != "off" {
        let file = |extension| {
            std::io::BufWriter::new(std::fs::File::create(revision_file(&identity, extension)).unwrap())
        };
        let mut h = Hash(Sha256::new(), 0, Some(file("pvec")));
        let mut map = file("map");
        let n = w.finish_to_with_id_map(&mut h, &mut map).unwrap();
        map.flush().unwrap();
        assert_eq!(n, h.1);
        id_map_bytes = std::fs::metadata(revision_file(&identity, "map")).unwrap().len();
        (n, h.0.finalize())
    } else if mode == "spill" {
        let mut h = Hash(Sha256::new(), 0, None);
        let n = w.finish_to(&mut h).unwrap();
        assert_eq!(n, h.1);
        (n, h.0.finalize())
    } else {
        let bytes = w.finish().unwrap();
        (bytes.len() as u64, pvec_container::integrity::sha256(&bytes))
    };
    println!(
        "mode={mode} shape={shape} entities={n} identity={identity} id_map_bytes={id_map_bytes} budget_mib={} peak_before_finish_kib={before} peak_kib={} artifact_bytes={len} sha256={} push_s={pushed:.1} finish_s={:.1}",
        if mode == "spill" { budget_mib } else { 0 },
        peak_rss_kib(),
        hex(digest),
        finishing.elapsed().as_secs_f64()
    );
}
