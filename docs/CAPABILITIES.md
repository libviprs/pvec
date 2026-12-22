# PVec capabilities

This file is generated from the registry in `crates/pvec-capabilities`. I do not edit it by hand: the gate regenerates it and fails if the committed file differs by a single byte. To change it I change the registry and run `PVEC_BLESS_CAPABILITIES=1 cargo test -p pvec-checks --test capabilities_doc`.

The STEP and GIS columns are what the semantic profile declares for each capability. Whether a declared exact form really round-trips to the same locus is measured in phases 2 and 6, not here.

## Registry

| id | name | class | version | ISO 10303-42 construct | profile section | requirement | STEP | GIS | min reader | ADR | restriction |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | `cartesian_point` | geometry | 1.0.0 | `cartesian_point` | 1 | required | exact form | exact | 1.0.0 | none | exactly two finite f64 coordinates; negative zero is stored as positive zero |
| 2 | `direction_vector` | geometry | 1.0.0 | `direction`, `vector` | 2 | required | exact form | not applicable | 1.0.0 | none | a unit direction, or a direction plus a strictly positive magnitude |
| 3 | `axis_placement_2d` | geometry | 1.0.0 | `axis2_placement_2d` | 3 | required | exact form | not applicable | 1.0.0 | none | a location and a unit reference direction; always right-handed |
| 4 | `line` | geometry | 1.0.0 | `line` | 4 | required | exact form | not applicable | 1.0.0 | none | unit direction, so the parameter is arc length; bounded only through a trimmed curve |
| 5 | `polyline` | geometry | 1.0.0 | `polyline` | 5 | required | exact form | exact | 1.0.0 | none | 2 to 1048576 vertices, vertex i at t = i, no zero-length segment |
| 6 | `circle` | geometry | 1.0.0 | `circle` | 6 | required | exact form | densified, error reported | 1.0.0 | none | radius strictly positive; canonical domain from 0 to 2 pi |
| 7 | `ellipse` | geometry | 1.0.0 | `ellipse` | 7 | required | exact form | densified, error reported | 1.0.0 | none | semi-axes are not reordered; axis ratio at most one million |
| 8 | `trimmed_curve` | geometry | 1.0.0 | `trimmed_curve` | 8 | required | exact form | densified, error reported | 1.0.0 | none | basis is a line, circle, ellipse, Bezier or B-spline; parameter trims only; exact in GIS only over a line |
| 9 | `composite_curve` | geometry | 1.0.0 | `composite_curve` | 9 | required | exact form | densified, error reported | 1.0.0 | none | segments join end to start; at most 65536 segments; exact in GIS only when every segment is straight |
| 10 | `bezier_curve` | geometry | 1.0.0 | `bezier_curve` | 10 | required | exact form | densified, error reported | 1.0.0 | none | degree 1 to 16, non-rational, domain 0 to 1 |
| 11 | `b_spline_curve` | geometry | 1.0.0 | `b_spline_curve_with_knots` | 11 | required | exact form | densified, error reported | 1.0.0 | none | degree 1 to 16, explicit knots, non-rational; a periodic spline is unwrapped to this form, never stored wrapped |
| 12 | `rational_b_spline_curve` | geometry | 1.0.0 | `rational_b_spline_curve` | 12 | required | exact form | densified, error reported | 1.0.0 | none | a B-spline plus strictly positive weights; equal weights stay rational |
| 13 | `affine_transform_2d` | geometry | 1.0.0 | `cartesian_transformation_operator_2d` | 13 | required | exact form | not applicable | 1.0.0 | none | any invertible 2x3 affine map; only the similarity subset has a Part 21 operator |
| 14 | `layer` | component | 2.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | a layer table and a layer index per entity, by EntityId |
| 15 | `line_style` | component | 2.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | a dash pattern table and a style index per entity, by EntityId |
| 16 | `text` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | text records anchored at a point, each referring to an entity by EntityId |
| 17 | `hatch` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | boundary by EntityId references plus fill parameters; embeds no curve |
| 18 | `source_provenance` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | source handle bytes per EntityId; never inside the id |
| 19 | `dwg_semantics` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | reserved space for future DWG semantics; opaque to a reader that does not know it |
| 20 | `semantic_class` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | element classes (wall, column) by EntityId and room and corridor regions bounded by EntityId rings; embeds no curve |
| 21 | `raster` | raster | 1.0.0 | none | none | optional | not applicable | not applicable | 1.1.0 | none | image placements in source space and the encoded tiles of block kinds 9 and 10, stored untouched, never required; see ADR 0018 |
| 22 | `calibration` | calibration | 1.0.0 | none | none | optional | not applicable | not applicable | 1.2.0 | none | a scale claim and a georeference for the whole artifact in one block of kind 11, never applied to coordinates, never required; see ADR 0019 |
| 23 | `paint_order` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | runs of paint items (stroke, fill, raster, text) in the order a page was painted; embeds no curve; see ADR 0021 |
| 24 | `stroke_paint` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | a table of RGBA words and a colour index per entity, by EntityId; embeds no curve; see ADR 0021 |
| 25 | `fill_paint` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | fill rule, gradient and tiling fills per hatch record, the flat colour staying in the hatch record as the fallback; embeds no curve; see ADR 0021 |
| 26 | `clip` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | clip regions as rings of entities with a rule and a parent, and the paint items each applies to; embeds no curve; see ADR 0021 |
| 27 | `background_fill` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | hatch records painted as the background the viewer shows behind the drawing, the record's own colour staying as the fallback; embeds no curve; see issue 324 |
| 28 | `entity_link` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | a URI (http, https or mailto) and a description on an entity; embeds no curve; see issue 324 |
| 29 | `source_revision` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | what the artifact was compiled from, as the digest and length of the source, the digest of the conversion parameters and a display label, in one block of kind 12 read at open; embeds no curve; see issue 346 |
| 30 | `identity` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | an id for each entity that survives a recompile of the same source, as a header block of kind 13 read on first use and, from the second revision of a lineage, id pages of kind 14 (deflated when that is smaller), with kinds 15 and 16 for the lookup pages and the index, and the weak list; embeds no curve; see issues 347 and 400 |
| 32 | `text_font` | component | 1.0.0 | none | none | optional | not applicable | not applicable | 1.0.0 | none | a table of faces (family class, bold, italic and narrow, an optional weight and width, a name hint of at most 127 bytes) and runs of text records that name a face; never changes layout, embeds no curve; see issue 551 and ADR 0025 |

## Retired ids

| id | name | reason |
|---|---|---|
| 31 | `leaf_subblocks` | failed the index gate on counts, withdrawn before any release, ADR 0024 addendum, pvec#488 |
