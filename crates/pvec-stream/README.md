# pvec-stream

Viewport streaming over a PVec container: the spatial directory that says which cells of a drawing a viewport touches.
It is built over source-space bounds only, so one file serves any display zoom, and drawing-spanning entities are kept out of the cells.
It opens no file or socket and reads through `pvec_container::ContainerReader`.

Part of [pvec](https://github.com/libviprs/pvec). Licensed under the MIT license, see `LICENSE`.
