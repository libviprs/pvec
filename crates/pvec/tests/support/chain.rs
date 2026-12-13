#![allow(dead_code)]

use pvec::unstable::Previous;
use pvec::{Bounds2, Curve, EntityId, Manifest, PvecReader, PvecWriter};
use pvec_bench::Spec;
use pvec_bench::e12::Revision;
use pvec_bench::shape::summarise;
use pvec_container::identity::{IdentityHeader, IdentityTable};
use pvec_container::reader::{ContainerReader, ReaderConfig};
use pvec_container::source::MemorySource;

pub const SCHEME: u16 = 5;

#[derive(Debug)]
pub struct Compiled {
    pub bytes: Vec<u8>,
    pub map: Vec<u8>,
    pub digest: [u8; 32],
    pub table: IdentityTable,
}

pub fn revisions() -> Vec<Revision> {
    Spec::named("revision-chain").unwrap().revisions().unwrap()
}

pub fn curves(r: &Revision) -> Vec<Curve> {
    r.shapes.iter().map(|s| pvec_bench::part21::curve(s).unwrap()).collect()
}

pub fn key(k: u64) -> Vec<u8> {
    k.to_be_bytes().to_vec()
}

pub fn manifest(r: &Revision) -> Manifest {
    let all = summarise(&r.shapes).1;
    Manifest {
        metres_per_unit: 0.001,
        bounds: Bounds2 { min: [all[0], all[1]], max: [all[2], all[3]] },
        capabilities: Vec::new(),
        producer_id: "issue-e38".into(),
        producer_version: "1".into(),
    }
}

pub fn table(bytes: &[u8]) -> IdentityTable {
    ContainerReader::open(MemorySource::new(bytes.to_vec()), ReaderConfig::default())
        .unwrap()
        .identity_table()
        .unwrap()
        .expect("the artifact carries identity")
}

pub fn compile(
    manifest: Manifest,
    curves: &[Curve],
    keys: &[Vec<u8>],
    previous: Option<(&Compiled, Option<&[u8]>)>,
) -> Result<Compiled, pvec::PvecError> {
    let mut w = PvecWriter::new(manifest)?;
    let prev = previous.map(|(c, map)| Previous {
        header: &c.table.header,
        artifact_digest: c.digest,
        map: map.unwrap_or(&c.map),
    });
    w.identity(SCHEME, b"plan", prev)?;
    for (i, (c, k)) in curves.iter().zip(keys).enumerate() {
        w.push_keyed(EntityId::new(i as u32).unwrap(), k, c)?;
    }
    let (bytes, map) = w.finish_with_id_map()?;
    let digest = PvecReader::open(bytes.clone()).unwrap().descriptor().unwrap().artifact_digest.unwrap();
    let table = table(&bytes);
    Ok(Compiled { bytes, map, digest, table })
}

pub fn header(c: &Compiled) -> &IdentityHeader {
    &c.table.header
}

pub fn chain() -> Vec<Compiled> {
    let revs = revisions();
    let mut out: Vec<Compiled> = Vec::new();
    for r in &revs {
        let keys: Vec<Vec<u8>> = r.keys.iter().map(|k| key(*k)).collect();
        let next = compile(manifest(r), &curves(r), &keys, out.last().map(|c| (c, None))).unwrap();
        out.push(next);
    }
    out
}
