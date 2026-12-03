//! Capability 28, `entity_link` (issue 324): a URI and a description on an entity, the AutoCAD hyperlink. The
//! target is one of three schemes, so a link that reaches a viewer or a PDF can never run a script or read a file.

use crate::error::ComponentError as E;
use crate::frame::Stream;
use crate::payloads::{R, W, into_stream};
use pvec_capabilities::{CapabilityId, Registry, ids};
use pvec_entity::EntityId;

type Res<T> = Result<T, E>;

/// Most links in one stream.
pub const MAX_LINKS: usize = 1 << 20;
/// Longest URI, in bytes.
pub const MAX_URI: usize = 2_048;
/// Longest description, in bytes.
pub const MAX_LINK_DESCRIPTION: usize = 1_024;

/// One link on one entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityLink {
    /// The entity the link is attached to.
    pub entity: EntityId,
    /// The target: scheme http, https or mailto (any case), no control character or space.
    pub uri: String,
    /// A description, possibly empty.
    pub description: String,
}

/// Links by entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityLinkStream {
    /// The links, entities strictly ascending, so one link an entity.
    pub links: Vec<EntityLink>,
}

fn check_uri(uri: &str) -> Res<()> {
    if uri.is_empty() {
        return Err(E::BadCount);
    }
    if uri.len() > MAX_URI {
        return Err(E::TooLong);
    }
    let scheme = uri.split_once(':').map(|(s, _)| s).unwrap_or("");
    if !["http", "https", "mailto"].iter().any(|a| scheme.eq_ignore_ascii_case(a)) {
        return Err(E::BadUri);
    }
    if uri.chars().any(|c| c.is_control() || c == ' ') {
        return Err(E::BadUri);
    }
    Ok(())
}

impl EntityLinkStream {
    /// The registry capability.
    pub const CAPABILITY: CapabilityId = ids::ENTITY_LINK;

    /// The link of an entity, if it has one.
    pub fn link_of(&self, entity: EntityId) -> Option<&EntityLink> {
        self.links.binary_search_by_key(&entity.index(), |l| l.entity.index()).ok().map(|i| &self.links[i])
    }

    /// COMP-03, 04, 05, 28 and 29, shared by the writer and the reader.
    fn check(&self) -> Res<()> {
        if self.links.len() > MAX_LINKS {
            return Err(E::TooMany);
        }
        if self.links.windows(2).any(|w| w[0].entity.index() >= w[1].entity.index()) {
            return Err(E::NotAscending);
        }
        for l in &self.links {
            check_uri(&l.uri)?;
            if l.description.len() > MAX_LINK_DESCRIPTION {
                return Err(E::TooLong);
            }
        }
        Ok(())
    }

    /// The payload bytes.
    pub fn encode(&self) -> Res<Vec<u8>> {
        self.check()?;
        let mut w = W::default();
        w.u32(self.links.len() as u32);
        for l in &self.links {
            w.u32(l.entity.index());
            for s in [&l.uri, &l.description] {
                w.u16(s.len() as u16);
                w.0.extend_from_slice(s.as_bytes());
            }
        }
        Ok(w.0)
    }

    /// Reads a payload, which must be consumed exactly.
    pub fn decode(bytes: &[u8]) -> Res<EntityLinkStream> {
        let mut r = R::new(bytes);
        // a record is at least an entity and two lengths
        let n = r.count(MAX_LINKS, 8)?;
        let mut links = Vec::with_capacity(n);
        for _ in 0..n {
            let entity = r.entity()?;
            let mut s = [String::new(), String::new()];
            for (k, max) in [MAX_URI, MAX_LINK_DESCRIPTION].into_iter().enumerate() {
                let len = r.u16()? as usize;
                if len > max {
                    return Err(E::TooLong);
                }
                s[k] = String::from_utf8(r.take(len)?.to_vec()).map_err(|_| E::BadUtf8)?;
            }
            let [uri, description] = s;
            links.push(EntityLink { entity, uri, description });
        }
        r.done()?;
        let s = EntityLinkStream { links };
        s.check()?;
        Ok(s)
    }

    /// COMP-22: every entity exists.
    pub fn validate(&self, exists: impl Fn(EntityId) -> bool) -> Res<()> {
        if self.links.iter().any(|l| !exists(l.entity)) {
            return Err(E::MissingItem);
        }
        Ok(())
    }

    /// The stream, with the version the registry gives this capability.
    pub fn into_stream(&self, registry: &Registry) -> Res<Stream> {
        into_stream(registry, Self::CAPABILITY, self.encode()?)
    }
}
