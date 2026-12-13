# pvec-codec

The geometry codecs of PVec: curves from `pvec-geometry` to the type-batched block payload and back.
The round trip is bit-exact and kind-preserving, with no `f32` on the path, and a curve kind with no codec is refused instead of approximated.
Block framing, compression and checksums live in `pvec-container`.

Part of [pvec](https://github.com/libviprs/pvec). Licensed under the MIT license, see `LICENSE`.
