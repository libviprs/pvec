# pvec-entity

The file-local stable `EntityId` of PVec and the dense table that resolves an id to its kind and bounds.
An id is only a number, dense from zero and stable inside one artifact, so picking and viewport queries need no geometry decoding.
Source handles and provenance live in a component stream, never inside an id.

Part of [pvec](https://github.com/libviprs/pvec). Licensed under the MIT license, see `LICENSE`.
