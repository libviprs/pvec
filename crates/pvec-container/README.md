# pvec-container

The PVec container: the fixed header, the artifact manifest, the blocks, the block directory and the deterministic writer.
Everything parses from a byte slice fetched with one bounded range read, and every offset and length is checked before use.
This is the encoding layer, and most consumers want `pvec-facade` instead.

Part of [pvec](https://github.com/libviprs/pvec). Licensed under the MIT license, see `LICENSE`.
