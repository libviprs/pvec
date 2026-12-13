# pvec-capabilities

The capability registry of PVec: one entry per capability, with a stable numeric id, a semantic version, the ISO 10303-42 construct it aligns to and the minimum reader version.
It is plain data with a few checks and no dependencies, and the capability table in the PVec docs is generated from it.
Readers and writers use it to decide what an older reader does when it meets a newer file.

Part of [pvec](https://github.com/libviprs/pvec). Licensed under the MIT license, see `LICENSE`.
