//! Capability 28, `entity_link` (issue 324). Stub: the codec is written after the red tests.

use crate::error::ComponentError as E;
use crate::frame::Stream;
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
    /// The target, scheme http, https or mailto.
    pub uri: String,
    /// A description, possibly empty.
    pub description: String,
}

/// Links by entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityLinkStream {
    /// The links, entities strictly ascending.
    pub links: Vec<EntityLink>,
}

impl EntityLinkStream {
    /// The registry capability.
    pub const CAPABILITY: CapabilityId = ids::ENTITY_LINK;

    /// The link of an entity, if it has one.
    pub fn link_of(&self, _entity: EntityId) -> Option<&EntityLink> {
        None
    }

    /// The payload bytes.
    pub fn encode(&self) -> Res<Vec<u8>> {
        Ok(Vec::new())
    }

    /// Reads a payload, which must be consumed exactly.
    pub fn decode(_bytes: &[u8]) -> Res<EntityLinkStream> {
        Err(E::Truncated)
    }

    /// COMP-22: every entity exists.
    pub fn validate(&self, _exists: impl Fn(EntityId) -> bool) -> Res<()> {
        Ok(())
    }

    /// The stream, with the version the registry gives this capability.
    pub fn into_stream(&self, _registry: &Registry) -> Res<Stream> {
        Err(E::Truncated)
    }
}
