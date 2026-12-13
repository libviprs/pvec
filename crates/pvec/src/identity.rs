use crate::reader::container;
use crate::{EntityId, PvecError, PvecReader};
use pvec_container::identity::{IDENTITY_IDS_KIND, IDS_PER_PAGE, IdentityHeader, Resolution};
use pvec_entity::StableId;
use std::ops::Range;

impl PvecReader {
    /// The identity header, `None` when the file has none.
    pub fn identity(&self) -> Result<Option<IdentityHeader>, PvecError> {
        self.inner.identity().map_err(container)
    }
    /// The stable id of every entity, in entity order.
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
    /// What became of `id` read at revision `seen` of `lineage`.
    pub fn resolve(&self, lineage: &[u8; 16], seen: u32, id: StableId) -> Result<Resolution, PvecError> {
        Ok(match self.inner.identity_table().map_err(container)? {
            Some(table) => table.resolve(lineage, seen, id),
            None => Resolution::Unknown,
        })
    }
    /// The byte ranges of the id pages that hold these entities or the entities of these ids, sorted.
    pub fn identity_ranges(
        &self,
        entities: &[EntityId],
        ids: &[StableId],
    ) -> Result<Vec<Range<u64>>, PvecError> {
        let mut cells: Vec<u32> = entities.iter().map(|e| e.index() / IDS_PER_PAGE).collect();
        let lazy =
            if ids.is_empty() { None } else { self.inner.identity_entities(ids).map_err(container)? };
        if let Some(found) = &lazy {
            cells.extend(found.iter().flatten().map(|e| e.index() / IDS_PER_PAGE));
        }
        let all = !ids.is_empty() && lazy.is_none();
        let pages = self.inner.entries().iter().filter(|e| e.kind == IDENTITY_IDS_KIND);
        let mut out: Vec<Range<u64>> = pages
            .filter(|p| all || cells.contains(&p.cell))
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

    fn revisions() -> (Vec<u8>, Vec<u8>, IdentityHeader) {
        let keys: [&[u8]; 2] = [b"a", b"b"];
        let line = |x: f64| {
            Curve::Polyline(Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x, y: 5.0 }]).unwrap())
        };
        let write = |t: &pvec_container::identity::IdentityTable| {
            let mut w = PvecWriter::new(manifest()).unwrap();
            w.push(EntityId::new(0).unwrap(), &line(1.0)).unwrap();
            w.push(EntityId::new(1).unwrap(), &line(2.0)).unwrap();
            w.inner.identity(t.clone()).unwrap();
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

    fn big() -> Vec<u8> {
        const N: u32 = IDS_PER_PAGE * 2 + 5;
        let ks: Vec<Vec<u8>> = (0..N).map(|i| format!("h{i}").into_bytes()).collect();
        let e: Vec<Keyed<'_>> = ks.iter().map(|k| Keyed { key: k, digest: 0 }).collect();
        let first = carry(1, b"big", None, &e).unwrap();
        let rev: Vec<Keyed<'_>> = e.iter().rev().copied().collect();
        let (mut t, _) = carry(
            1,
            b"",
            Some(Previous { header: &first.0.header, artifact_digest: [1; 32], map: &first.1 }),
            &rev,
        )
        .unwrap();
        t.header.flags = 1;
        let mut w = PvecWriter::new(manifest()).unwrap();
        let c = Curve::Polyline(
            Polyline::new(vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: 1.0, y: 5.0 }]).unwrap(),
        );
        for i in 0..N {
            w.push(EntityId::new(i).unwrap(), &c).unwrap();
        }
        w.inner.identity(t).unwrap();
        w.finish().unwrap()
    }

    #[test]
    fn issue_426_ids_find_their_one_id_page_through_the_lookup() {
        let r = PvecReader::open(big()).unwrap();
        let all = r
            .identity_ranges(
                &[EntityId::new(0).unwrap(), EntityId::new(40_000).unwrap(), EntityId::new(65_540).unwrap()],
                &[],
            )
            .unwrap();
        assert_eq!(all.len(), 3);
        let by_id = |i: u64| r.identity_ranges(&[], &[StableId::new(i)]).unwrap();
        assert_eq!(by_id(0), vec![all[2].clone()]);
        assert_eq!(by_id(40_000), vec![all[0].clone()]);
        assert_eq!(by_id(30_000), vec![all[1].clone()]);
        assert_eq!(r.identity_ranges(&[], &[StableId::new(u64::MAX)]).unwrap(), Vec::<Range<u64>>::new());
    }

    #[test]
    fn issue_426_resolving_ranges_for_r_ids_reads_the_index_and_at_most_r_lookup_pages() {
        let bytes = big();
        let reads = |ids: &[u64]| {
            let r = PvecReader::open(bytes.clone()).unwrap();
            let before = r.inner.stats().cache_misses;
            let ids: Vec<StableId> = ids.iter().copied().map(StableId::new).collect();
            r.identity_ranges(&[], &ids).unwrap();
            r.inner.stats().cache_misses - before
        };
        assert_eq!(reads(&[7]), 2);
        assert_eq!(reads(&[7, 8, 30_000]), 2);
        assert_eq!(reads(&[7, 40_000]), 3);
        assert_eq!(reads(&[]), 0);
    }
}
