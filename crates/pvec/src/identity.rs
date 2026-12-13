//! The read side of stable ids at the facade root (issue #348, from the container's identity section of #347). The
//! writer side (`push_keyed`, `PvecWriter::identity`) is the facade step of #347 and is not here.

use crate::reader::container;
use crate::{EntityId, PvecError, PvecReader};
use pvec_container::identity::{IDENTITY_IDS_KIND, IDS_PER_PAGE, IdentityHeader, Resolution};
use pvec_entity::StableId;
use std::ops::Range;

impl PvecReader {
    /// The identity header of the file: its lineage, its revision number and the next id to be handed out. `None`
    /// when the file has no identity section or this reader skipped it. It is read the first time it is asked for,
    /// never at open, and a section the rules refuse is an error here only: the file stays open.
    pub fn identity(&self) -> Result<Option<IdentityHeader>, PvecError> {
        self.inner.identity().map_err(container)
    }

    /// The stable id of every entity, in ascending entity id order. Empty when the file has no identity section.
    pub fn stable_ids(&self) -> Result<Vec<(EntityId, StableId)>, PvecError> {
        let Some(table) = self.inner.identity_table().map_err(container)? else {
            return Ok(Vec::new());
        };
        Ok((0..table.len() as u32)
            .filter_map(|i| {
                let e = EntityId::new(i).ok()?;
                table.stable_id(e).map(|s| (e, s))
            })
            .collect())
    }

    /// What became of `id`, read at revision `seen` of `lineage`: live and unchanged, live and changed since, retired,
    /// or unknown (another lineage, an id this artifact never handed out, a later revision, or no identity at all).
    /// Nothing is answered by position.
    pub fn resolve(&self, lineage: &[u8; 16], seen: u32, id: StableId) -> Result<Resolution, PvecError> {
        Ok(match self.inner.identity_table().map_err(container)? {
            Some(table) => table.resolve(lineage, seen, id),
            None => Resolution::Unknown,
        })
    }

    /// The byte ranges of the file that hold the ids of these entities, or the entities of these ids, sorted, for a
    /// host that fetches them itself. An entity is held by the id page that covers it. An id is found through every
    /// page, because the file has no lookup pages yet. Empty when both lists are empty, or the file has no id pages
    /// (the first revision of a lineage: its ids are the entity ids).
    pub fn identity_ranges(
        &self,
        entities: &[EntityId],
        ids: &[StableId],
    ) -> Result<Vec<Range<u64>>, PvecError> {
        let pages = self.inner.entries().iter().filter(|e| e.kind == IDENTITY_IDS_KIND);
        let mut out: Vec<Range<u64>> = pages
            .filter(|p| !ids.is_empty() || entities.iter().any(|e| e.index() / IDS_PER_PAGE == p.cell))
            .map(|p| p.offset..p.offset + u64::from(p.stored_length))
            .collect();
        out.sort_by_key(|r| r.start);
        out.dedup();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds2, Curve, Manifest, Point2, PvecWriter};
    use pvec_container::identity::{Keyed, Previous, carry};
    use pvec_geometry::Polyline;

    fn manifest() -> Manifest {
        Manifest {
            metres_per_unit: 0.001,
            bounds: Bounds2 { min: [0.0, 0.0], max: [10.0, 10.0] },
            capabilities: Vec::new(),
            producer_id: "issue-e41".into(),
            producer_version: "1".into(),
        }
    }

    /// Two revisions of a lineage over the same two entities, the second with the entity at key "b" edited. The
    /// facade has no writer call for identity yet, so the table goes in through the container writer.
    fn revisions() -> (Vec<u8>, Vec<u8>, IdentityHeader) {
        let keys: [&[u8]; 2] = [b"a", b"b"];
        let line = |x: f64| {
            Curve::Polyline(Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x, y: 5.0 }]).unwrap())
        };
        let write = |t: &pvec_container::identity::IdentityTable| {
            let mut w = PvecWriter::new(manifest()).unwrap();
            w.push(EntityId::new(0).unwrap(), &line(1.0)).unwrap();
            w.push(EntityId::new(1).unwrap(), &line(2.0)).unwrap();
            w.inner.identity(t).unwrap();
            w.finish().unwrap()
        };
        let first_keys: Vec<Keyed<'_>> = keys.iter().map(|k| Keyed { key: k, digest: 1 }).collect();
        let first = carry(5, b"plan", None, &first_keys).unwrap();
        let second_keys = [Keyed { key: b"a", digest: 1 }, Keyed { key: b"b", digest: 2 }];
        let second = carry(
            5,
            b"",
            Some(Previous { header: &first.0.header, artifact_digest: [9; 32], map: &first.1 }),
            &second_keys,
        )
        .unwrap();
        (write(&first.0), write(&second.0), first.0.header.clone())
    }

    #[test]
    fn issue_348_first_revision_has_a_header_and_ids_equal_to_entity_ids() {
        let (bytes, _, header) = revisions();
        let r = PvecReader::open(bytes).unwrap();
        assert_eq!(r.identity().unwrap(), Some(header));
        let ids = r.stable_ids().unwrap();
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|(e, s)| u64::from(e.index()) == s.get()));
        assert_eq!(r.identity_ranges(&[EntityId::new(0).unwrap()], &[]).unwrap(), Vec::<Range<u64>>::new());
    }

    #[test]
    fn issue_348_second_revision_resolves_exact_and_changed_and_has_one_page_range() {
        let (_, bytes, first) = revisions();
        let r = PvecReader::open(bytes).unwrap();
        let h = r.identity().unwrap().unwrap();
        assert_eq!(h.ordinal, 1);
        let ids = r.stable_ids().unwrap();
        assert_eq!(r.resolve(&first.lineage, 0, ids[0].1).unwrap(), Resolution::Exact(ids[0].0));
        assert_eq!(r.resolve(&first.lineage, 0, ids[1].1).unwrap(), Resolution::Changed(ids[1].0));
        assert_eq!(r.resolve(&[0; 16], 0, ids[0].1).unwrap(), Resolution::Unknown);
        let by_entity = r.identity_ranges(&[ids[1].0], &[]).unwrap();
        assert_eq!(by_entity.len(), 1);
        assert_eq!(r.identity_ranges(&[], &[ids[0].1]).unwrap(), by_entity);
        assert_eq!(r.identity_ranges(&[], &[]).unwrap(), Vec::<Range<u64>>::new());
    }
}
