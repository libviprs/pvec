# pvec-components

Independent component streams for PVec: layer, line style, text, hatch, provenance, raster placement, calibration and source revisions.
Each stream has its own capability id and version, refers to entities by `EntityId` and never embeds a curve.
A reader steps over a stream it does not know by its declared length, without reading the payload.

Part of [pvec](https://github.com/libviprs/pvec). Licensed under the MIT license, see `LICENSE`.
