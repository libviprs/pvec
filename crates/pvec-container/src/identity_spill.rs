//! Identity carried over a spill store, so the keys of a compile never have to be held together.

use crate::identity::{
    IDS_PER_PAGE, IdMapRecord, IdentityError, IdentityHeader, MAP_FIXED, MAP_MAGIC, MAP_VERSION,
    MAX_KEY_BYTES, map_fixed,
};
use crate::integrity::{Sha256, sha256};
use crate::spill::{ExternalSorter, KeySorter, Log, SpillError, Store};
use pvec_entity::{EntityId, StableId};
use crate::spill_writer::ByteSink;
use std::fmt;

/// What stops a spilled carry: a rule of identity, the store, or the map being read or written.
#[derive(Debug)]
pub enum CarryError {
    /// A rule of capability 30.
    Identity(IdentityError),
    /// A spill file that cannot be read or written.
    Spill(SpillError),
    /// The previous map's reader or the map's sink.
    Map(SpillError),
    /// The entities pushed do not run from 0 to n-1 (IDENT-08).
    NotDense,
}

impl fmt::Display for CarryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CarryError::Identity(e) => e.fmt(f),
            CarryError::Spill(e) => e.fmt(f),
            CarryError::Map(e) => e.fmt(f),
            CarryError::NotDense => write!(f, "the entity ids do not run from 0 to n-1 (IDENT-08)"),
        }
    }
}

impl std::error::Error for CarryError {}

impl From<IdentityError> for CarryError {
    fn from(e: IdentityError) -> CarryError {
        CarryError::Identity(e)
    }
}

impl From<SpillError> for CarryError {
    fn from(e: SpillError) -> CarryError {
        CarryError::Spill(e)
    }
}

/// A previous id map read front to back once.
pub trait MapRead: Send {
    /// Fills `out` with the next bytes of the map and says how many, 0 at the end.
    fn read(&mut self, out: &mut [u8]) -> Result<usize, SpillError>;
}

/// The previous revision as a spilled carry reads it: its header, its artifact digest and its id map as a stream.
pub struct PreviousStream {
    /// The previous artifact's header.
    pub header: IdentityHeader,
    /// The previous artifact's digest, which becomes the parent of this one.
    pub artifact_digest: [u8; 32],
    /// The previous id map, read front to back once.
    pub map: Box<dyn MapRead>,
}

struct MapStream {
    input: Box<dyn MapRead>,
    buf: Vec<u8>,
    at: usize,
    have: usize,
    digest: Sha256,
    left: u32,
    last: Option<Vec<u8>>,
    next_id: u64,
    ordinal: u32,
}

impl MapStream {
    fn open(input: Box<dyn MapRead>, h: &IdentityHeader) -> Result<MapStream, CarryError> {
        let mut m = MapStream {
            input,
            buf: vec![0; 8192],
            at: 0,
            have: 0,
            digest: Sha256::new(),
            left: 0,
            last: None,
            next_id: h.next_id,
            ordinal: h.ordinal,
        };
        let mut fixed = [0u8; MAP_FIXED];
        m.take(&mut fixed)?;
        let same = fixed[..4] == MAP_MAGIC
            && u16::from_le_bytes([fixed[4], fixed[5]]) == MAP_VERSION
            && u16::from_le_bytes([fixed[6], fixed[7]]) == h.scheme
            && u32::from_le_bytes(fixed[8..12].try_into().expect("four bytes")) == h.ordinal
            && u64::from_le_bytes(fixed[12..20].try_into().expect("eight bytes")) == h.next_id
            && fixed[20..36] == h.lineage;
        if !same {
            return Err(IdentityError::WrongMap.into());
        }
        m.left = u32::from_le_bytes(fixed[36..40].try_into().expect("four bytes"));
        Ok(m)
    }

    fn take(&mut self, out: &mut [u8]) -> Result<(), CarryError> {
        let mut done = 0;
        while done < out.len() {
            if self.at == self.have {
                self.have = self.input.read(&mut self.buf).map_err(CarryError::Map)?.min(self.buf.len());
                self.at = 0;
                if self.have == 0 {
                    return Err(IdentityError::WrongMap.into());
                }
            }
            let n = (self.have - self.at).min(out.len() - done);
            out[done..done + n].copy_from_slice(&self.buf[self.at..self.at + n]);
            self.at += n;
            done += n;
        }
        self.digest.update(out);
        Ok(())
    }

    fn record(&mut self) -> Result<Option<(Vec<u8>, IdMapRecord)>, CarryError> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        let wrong = IdentityError::WrongMap;
        let mut len = [0u8; 2];
        self.take(&mut len)?;
        let len = usize::from(u16::from_le_bytes(len));
        if len == 0 || len > MAX_KEY_BYTES {
            return Err(wrong.into());
        }
        let mut key = vec![0u8; len];
        self.take(&mut key)?;
        let mut rest = [0u8; 20];
        self.take(&mut rest)?;
        let id = u64::from_le_bytes(rest[8..16].try_into().expect("eight bytes"));
        let changed_at = u32::from_le_bytes(rest[16..20].try_into().expect("four bytes"));
        let in_order = self.last.as_ref().is_none_or(|p| p.as_slice() < key.as_slice());
        if !in_order || id >= self.next_id || changed_at > self.ordinal {
            return Err(wrong.into());
        }
        self.last = Some(key.clone());
        let digest = u64::from_le_bytes(rest[..8].try_into().expect("eight bytes"));
        Ok(Some((key, IdMapRecord { id: StableId::new(id), digest, changed_at })))
    }

    fn finish(mut self, expected: &[u8; 32]) -> Result<(), CarryError> {
        while self.record()?.is_some() {}
        let more = self.at < self.have || self.input.read(&mut self.buf).map_err(CarryError::Map)? != 0;
        if more || self.digest.finalize() != *expected {
            return Err(IdentityError::WrongMap.into());
        }
        Ok(())
    }
}

/// The identity of a revision whose pages and embedded map are in spill files, ready for `SpillWriter::identity_spilled`.
#[derive(Debug)]
pub struct SpilledIdentity {
    /// The header of the artifact.
    pub header: IdentityHeader,
    /// The entities the pages cover.
    pub entities: u64,
    pub(crate) pages: Log,
    pub(crate) map_pages: Option<Log>,
}

/// The carry of identity over a spill store: keys go in as they arrive, and the join, the ids, the id pages and the new map come out in passes over sorted runs.
pub struct SpillCarry {
    store: Store,
    budget: usize,
    scheme: u16,
    seed: Vec<u8>,
    previous: Option<PreviousStream>,
    keys: KeySorter,
    pushed: u64,
    embed: bool,
}

impl SpillCarry {
    /// A carry that sorts with at most about `budget` bytes in memory. `embed` asks for the map to be kept in the artifact (kind 17).
    pub fn new(
        store: Store,
        budget: usize,
        scheme: u16,
        seed: &[u8],
        previous: Option<PreviousStream>,
        embed: bool,
    ) -> SpillCarry {
        SpillCarry {
            keys: KeySorter::new(&store, budget / 4),
            store,
            budget,
            scheme,
            seed: seed.to_vec(),
            previous,
            pushed: 0,
            embed,
        }
    }

    /// Adds an entity under its key. The entities must come to run from 0 to n-1 in any order (IDENT-08 at `finish` otherwise). A key that is empty or over 1 KiB is IDENT-06.
    pub fn push(&mut self, entity: EntityId, key: &[u8], digest: u64) -> Result<(), CarryError> {
        if key.is_empty() || key.len() > MAX_KEY_BYTES {
            return Err(IdentityError::Key.into());
        }
        let mut payload = Vec::with_capacity(12);
        payload.extend_from_slice(&entity.index().to_le_bytes());
        payload.extend_from_slice(&digest.to_le_bytes());
        self.pushed += 1;
        self.keys.push(key.to_vec(), payload)?;
        Ok(())
    }

    /// Joins the keys with the previous map, allocates ids, writes the new id map to `map_out` and keeps the pages in the store. Gives what `carry` gives for the same keys, byte for byte.
    pub fn finish(self, map_out: &mut dyn ByteSink) -> Result<SpilledIdentity, CarryError> {
        let SpillCarry { store, budget, scheme, seed, previous, keys, pushed, embed } = self;
        let entities = u32::try_from(pushed).map_err(|_| IdentityError::Overflow)?;
        let (lineage, ordinal, parent, mut next_id, mut old, expected) = match previous {
            None => {
                let mut s = scheme.to_le_bytes().to_vec();
                s.extend_from_slice(&seed);
                let lineage: [u8; 16] = sha256(&s)[..16].try_into().expect("sixteen bytes");
                (lineage, 0, [0; 32], 0, None, [0; 32])
            }
            Some(p) => {
                let h = &p.header;
                if h.scheme != scheme {
                    return Err(IdentityError::WrongMap.into());
                }
                let stream = MapStream::open(p.map, h)?;
                (
                    h.lineage,
                    h.ordinal.checked_add(1).ok_or(IdentityError::Overflow)?,
                    p.artifact_digest,
                    h.next_id,
                    Some(stream),
                    h.id_map,
                )
            }
        };
        let mut by_entity = ExternalSorter::new(&store, budget / 4);
        let mut ahead = match &mut old {
            Some(m) => m.record()?,
            None => None,
        };
        let mut last: Option<Vec<u8>> = None;
        for rec in keys.finish()? {
            let (key, payload) = rec?;
            if last.as_deref() == Some(key.as_slice()) {
                return Err(IdentityError::Key.into());
            }
            while ahead.as_ref().is_some_and(|(k, _)| k.as_slice() < key.as_slice()) {
                ahead = match &mut old {
                    Some(m) => m.record()?,
                    None => None,
                };
            }
            let digest = u64::from_le_bytes(payload[4..12].try_into().expect("eight bytes"));
            let held = ahead.as_ref().filter(|(k, _)| *k == key).map(|(_, r)| *r);
            let mut out = Vec::with_capacity(21 + key.len());
            match held {
                Some(r) => {
                    out.push(1);
                    out.extend_from_slice(&r.id.get().to_le_bytes());
                    let changed = if r.digest == digest { r.changed_at } else { ordinal };
                    out.extend_from_slice(&changed.to_le_bytes());
                }
                None => {
                    out.push(0);
                    out.extend_from_slice(&[0; 12]);
                }
            }
            out.extend_from_slice(&digest.to_le_bytes());
            out.extend_from_slice(&key);
            last = Some(key);
            let entity = u32::from_le_bytes(payload[..4].try_into().expect("four bytes"));
            by_entity.push(u128::from(entity), out)?;
        }
        if let Some(m) = old {
            m.finish(&expected)?;
        }

        let mut pages = Log::create(&store)?;
        let mut by_key = KeySorter::new(&store, budget / 4);
        let mut live = ExternalSorter::new(&store, budget / 4);
        let mut page_ids = Vec::new();
        let mut page_changed = Vec::new();
        let mut rows = 0u32;
        let mut expected_entity = 0u128;
        for rec in by_entity.finish()? {
            let (entity, payload) = rec?;
            if entity != expected_entity {
                return Err(CarryError::NotDense);
            }
            expected_entity += 1;
            let changed_held = u32::from_le_bytes(payload[9..13].try_into().expect("four bytes"));
            let (id, changed) = if payload[0] == 1 {
                (u64::from_le_bytes(payload[1..9].try_into().expect("eight bytes")), changed_held)
            } else {
                let id = next_id;
                next_id = next_id.checked_add(1).ok_or(IdentityError::Overflow)?;
                (id, ordinal)
            };
            let key = payload[21..].to_vec();
            let mut kept = Vec::with_capacity(20);
            kept.extend_from_slice(&id.to_le_bytes());
            kept.extend_from_slice(&changed.to_le_bytes());
            kept.extend_from_slice(&payload[13..21]);
            by_key.push(key, kept)?;
            live.push(u128::from(id), Vec::new())?;
            if ordinal > 0 {
                page_ids.extend_from_slice(&id.to_le_bytes());
                page_changed.extend_from_slice(&changed.to_le_bytes());
                rows += 1;
                if rows == IDS_PER_PAGE {
                    page_ids.append(&mut page_changed);
                    pages.append(&page_ids)?;
                    page_ids.clear();
                    rows = 0;
                }
            }
        }
        if expected_entity != u128::from(entities) {
            return Err(CarryError::NotDense);
        }
        if rows > 0 {
            page_ids.append(&mut page_changed);
            pages.append(&page_ids)?;
        }
        let mut before = None;
        for rec in live.finish()? {
            let (id, _) = rec?;
            if before == Some(id) {
                return Err(IdentityError::BadId.into());
            }
            before = Some(id);
        }

        let mut header = IdentityHeader {
            lineage,
            ordinal,
            parent,
            next_id,
            scheme,
            id_map: [0; 32],
            page_encoding: 0,
            flags: if embed { 8 } else { 0 },
        };
        let mut digest = Sha256::new();
        let fixed = map_fixed(scheme, ordinal, next_id, &lineage, entities);
        digest.update(&fixed);
        map_out.put(&fixed).map_err(CarryError::Map)?;
        let mut map_pages = if embed { Some(Log::create(&store)?) } else { None };
        let mut page = Vec::new();
        let mut in_page = 0u32;
        for rec in by_key.finish()? {
            let (key, kept) = rec?;
            let mut row = Vec::with_capacity(2 + key.len() + 20);
            row.extend_from_slice(&(key.len() as u16).to_le_bytes());
            row.extend_from_slice(&key);
            row.extend_from_slice(&kept[12..20]);
            row.extend_from_slice(&kept[..8]);
            row.extend_from_slice(&kept[8..12]);
            digest.update(&row);
            map_out.put(&row).map_err(CarryError::Map)?;
            if let Some(log) = &mut map_pages {
                page.extend_from_slice(&row);
                in_page += 1;
                if in_page == IDS_PER_PAGE {
                    log.append(&page)?;
                    page.clear();
                    in_page = 0;
                }
            }
        }
        if let (Some(log), true) = (&mut map_pages, in_page > 0) {
            log.append(&page)?;
        }
        header.id_map = digest.finalize();
        Ok(SpilledIdentity { header, entities: u64::from(entities), pages, map_pages })
    }
}
