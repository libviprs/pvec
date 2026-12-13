//! Issue #410: tile lookups of one raster plan, counted.

use pvec_container::BlockId;
use pvec_stream::{Aabb, RasterGrid, TileSlot, ViewportQuery, plan_raster};
use std::cell::Cell;

const WORK_LIMIT: u64 = 1 << 16;

fn stored(level: u32, col: u32, row: u32) -> TileSlot {
    let h = (u64::from(level) << 40 ^ u64::from(col) << 20 ^ u64::from(row))
        .wrapping_add(6)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    match h >> 61 {
        0 => TileSlot::NotStored,
        1 => TileSlot::Inline,
        _ => {
            let index = (h >> 20) & 0xF_FFFF;
            TileSlot::Stored {
                block: BlockId((h >> 40) as u32 & 0xFF),
                offset: 1_000_000 + index * 0x4_0000,
                len: 1 + (index.wrapping_mul(2_654_435_761) & 0x3_FFFF) as u32,
            }
        }
    }
}

#[test]
fn the_fuzz_input_of_410_makes_the_plan_look_at_most_the_work_limit_of_tiles() {
    let grid =
        RasterGrid { width: 4_294_967_295, height: 4_294_967_076, tile_edge: 256, levels: 32, channels: 4 };
    let map =
        [1.0, f64::from_bits(0x0004_0000_0000_0000), f64::from_bits(0xc500_0000_0000_0000), 1.0, 0.0, 0.0];
    let bounds = Aabb::new(
        [f64::from_bits(0x00cd_cd65_0000_0000), -1_000_000_000.0],
        [1_004_194_304.0, 1_000_000_000.0],
    )
    .unwrap();
    let query = ViewportQuery::new(bounds, f64::from_bits(0x3e11_2e0b_e826_d695));
    let lookups = Cell::new(0u64);
    let plan = plan_raster(&grid, &map, &query, u64::MAX - 0xff00, 0, 131_072, |level, col, row| {
        lookups.set(lookups.get() + 1);
        stored(level, col, row)
    })
    .expect("the input plans");
    assert!(plan.level < grid.levels);
    assert!(lookups.get() <= WORK_LIMIT, "{} tile lookups for one plan, over {WORK_LIMIT}", lookups.get());
}

#[test]
fn a_window_of_forty_thousand_cells_is_still_planned_whole() {
    let grid = RasterGrid { width: 51_200, height: 51_200, tile_edge: 256, levels: 1, channels: 4 };
    let map = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let bounds = Aabb::new([0.0, 0.0], [51_200.0, 51_200.0]).unwrap();
    let query = ViewportQuery::new(bounds, 1.0);
    let lookups = Cell::new(0u64);
    let plan = plan_raster(&grid, &map, &query, u64::MAX, 0, 131_072, |level, col, row| {
        lookups.set(lookups.get() + 1);
        stored(level, col, row)
    })
    .expect("plans");
    assert_eq!(lookups.get(), 200 * 200);
    assert_eq!(plan.level, 0);
}
