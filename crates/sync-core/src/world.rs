//! Axis-aligned box world representation with 6-way carving and initial 1.21.11 terrain.

use std::collections::HashSet;

use crate::coords::{
    Int3, MAX_X, MAX_Z, MIN_X, MIN_Z, PLOT_COUNT, PLOT_GRASS_HALF, Y_MIN, Y_SEA, normalize_bounds,
    plot_origin,
};
use crate::protocol::{BlockDeltaPayload, SnapshotPayload, SyncBlock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Air,
    Gold,
    Iron,
    SeaLantern,
    Glass,
    Diamond,
    Grass,
    Dirt,
    Stone,
    Tnt,
    Unknown,
}

impl BlockKind {
    pub fn from_block_id(block_id: &str) -> Self {
        match block_id {
            "minecraft:air" => Self::Air,
            "minecraft:gold_block" => Self::Gold,
            "minecraft:iron_block" => Self::Iron,
            "minecraft:sea_lantern" => Self::SeaLantern,
            "minecraft:glass" => Self::Glass,
            "minecraft:diamond_block" => Self::Diamond,
            "minecraft:grass_block" => Self::Grass,
            "minecraft:dirt" => Self::Dirt,
            "minecraft:stone" => Self::Stone,
            "minecraft:tnt" => Self::Tnt,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockAppearance {
    pub block_id: String,
    pub kind: BlockKind,
    pub snowy: bool,
    pub unstable: bool,
}

impl BlockAppearance {
    pub fn from_block_id(block_id: &str, snowy: bool, unstable: bool) -> Self {
        Self {
            block_id: block_id.to_owned(),
            kind: BlockKind::from_block_id(block_id),
            snowy,
            unstable,
        }
    }

    pub fn from_sync_block(block: &SyncBlock) -> Self {
        let (snowy, unstable) = match &block.state {
            Some(st) => (st.snowy, st.unstable),
            None => (false, false),
        };
        Self::from_block_id(&block.block_id, snowy, unstable)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoxId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldBox {
    pub id: BoxId,
    pub min: Int3,
    pub max: Int3,
    pub block: BlockAppearance,
    pub is_terrain: bool,
}

impl WorldBox {
    pub fn volume(&self) -> i64 {
        box_volume(self.min, self.max)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldDiff {
    pub removed: Vec<BoxId>,
    pub added: Vec<WorldBox>,
}

impl WorldDiff {
    fn record_removed(&mut self, id: BoxId) {
        if let Some(pos) = self.added.iter().position(|b| b.id == id) {
            self.added.swap_remove(pos);
        } else {
            self.removed.push(id);
        }
    }

    fn record_added(&mut self, b: WorldBox) {
        self.added.push(b);
    }
}

#[derive(Clone, Debug)]
pub struct WorldState {
    next_box_id: u64,
    boxes: Vec<WorldBox>,
    revealed_eggs: HashSet<Int3>,
    pub world_epoch: i64,
    pub seq: i64,
    pub modified_block_count: u64,
}

impl WorldState {
    /// Builds the initial flat terrain (`y=-64..59` stone, `60..61` dirt, 9 grass plots at `y=62`).
    pub fn new_with_initial_terrain() -> (Self, WorldDiff) {
        let mut state = Self {
            next_box_id: 1,
            boxes: Vec::with_capacity(64),
            revealed_eggs: HashSet::new(),
            world_epoch: 0,
            seq: 0,
            modified_block_count: 0,
        };
        let mut diff = WorldDiff::default();
        state.populate_initial_terrain(&mut diff);
        (state, diff)
    }

    pub fn boxes(&self) -> &[WorldBox] {
        &self.boxes
    }

    /// Resets the world to initial terrain and applies every region from a `snapshot` message.
    pub fn apply_snapshot(&mut self, snapshot: &SnapshotPayload) -> WorldDiff {
        let removed: Vec<BoxId> = self.boxes.iter().map(|b| b.id).collect();
        self.boxes.clear();
        self.revealed_eggs.clear();
        self.modified_block_count = 0;
        self.world_epoch = snapshot.world_epoch;
        self.seq = snapshot.seq;

        let mut scratch_diff = WorldDiff::default();
        self.populate_initial_terrain(&mut scratch_diff);

        for region in &snapshot.regions {
            let block = BlockAppearance::from_sync_block(&region.block);
            self.apply_region_into(
                Int3::from_array(region.bounds.min),
                Int3::from_array(region.bounds.max),
                block,
                true,
                &mut scratch_diff,
            );
        }

        WorldDiff {
            removed,
            added: self.boxes.clone(),
        }
    }

    /// Applies a single `blockDelta` update and returns the resulting box diff.
    pub fn apply_block_delta(&mut self, delta: &BlockDeltaPayload) -> WorldDiff {
        self.world_epoch = delta.world_epoch;
        self.seq = delta.seq;
        let block = BlockAppearance::from_sync_block(&delta.block);
        self.apply_region(
            Int3::from_array(delta.bounds.min),
            Int3::from_array(delta.bounds.max),
            block,
            true,
        )
    }

    /// Carves and optionally places a box region, returning the box diff.
    pub fn apply_region(
        &mut self,
        min: Int3,
        max: Int3,
        block: BlockAppearance,
        count_as_modified: bool,
    ) -> WorldDiff {
        let mut diff = WorldDiff::default();
        self.apply_region_into(min, max, block, count_as_modified, &mut diff);
        diff
    }

    fn apply_region_into(
        &mut self,
        a: Int3,
        b: Int3,
        block: BlockAppearance,
        count_as_modified: bool,
        diff: &mut WorldDiff,
    ) {
        let (min, max) = normalize_bounds(a, b);
        let is_air = block.kind == BlockKind::Air;

        if is_air && min.y <= 59 {
            self.reveal_nearby_easter_eggs(min, max, diff);
        }

        self.carve_box(min, max, count_as_modified, diff);

        if !is_air {
            self.push_box(min, max, block, false, diff);
            if count_as_modified {
                self.modified_block_count = self
                    .modified_block_count
                    .saturating_add(box_volume(min, max) as u64);
            }
        }
    }

    fn populate_initial_terrain(&mut self, diff: &mut WorldDiff) {
        self.push_box(
            Int3::new(MIN_X, Y_MIN, MIN_Z),
            Int3::new(MAX_X, 59, MAX_Z),
            BlockAppearance::from_block_id("minecraft:stone", false, false),
            true,
            diff,
        );
        self.push_box(
            Int3::new(MIN_X, 60, MIN_Z),
            Int3::new(MAX_X, 61, MAX_Z),
            BlockAppearance::from_block_id("minecraft:dirt", false, false),
            true,
            diff,
        );
        for plot_index in 0..PLOT_COUNT {
            if let Some(origin) = plot_origin(plot_index) {
                self.push_box(
                    Int3::new(
                        origin.x - PLOT_GRASS_HALF,
                        Y_SEA,
                        origin.z - PLOT_GRASS_HALF,
                    ),
                    Int3::new(
                        origin.x + PLOT_GRASS_HALF,
                        Y_SEA,
                        origin.z + PLOT_GRASS_HALF,
                    ),
                    BlockAppearance::from_block_id("minecraft:grass_block", false, false),
                    true,
                    diff,
                );
            }
        }
    }

    fn reveal_nearby_easter_eggs(&mut self, cut_min: Int3, cut_max: Int3, diff: &mut WorldDiff) {
        for plot_index in 0..PLOT_COUNT {
            let Some(origin) = plot_origin(plot_index) else {
                continue;
            };
            if cut_max.x < origin.x - 4
                || cut_min.x > origin.x + 4
                || cut_max.z < origin.z - 4
                || cut_min.z > origin.z + 4
            {
                continue;
            }
            let mut y = -60;
            while y <= 50 {
                if y >= cut_min.y - 3 && y <= cut_max.y + 3 {
                    let key = Int3::new(origin.x, y, origin.z);
                    if self.revealed_eggs.insert(key) {
                        let plate_min = Int3::new(origin.x - 1, y, origin.z - 1);
                        let plate_max = Int3::new(origin.x + 1, y, origin.z + 1);
                        self.carve_box(plate_min, plate_max, false, diff);
                        self.push_box(
                            plate_min,
                            plate_max,
                            BlockAppearance::from_block_id(easter_egg_block_for_y(y), false, false),
                            true,
                            diff,
                        );
                    }
                }
                y += 10;
            }
        }
    }

    fn carve_box(
        &mut self,
        cut_min: Int3,
        cut_max: Int3,
        count_as_modified: bool,
        diff: &mut WorldDiff,
    ) {
        let mut i = self.boxes.len();
        while i > 0 {
            i -= 1;
            let Some((ix_min, ix_max)) =
                intersect(self.boxes[i].min, self.boxes[i].max, cut_min, cut_max)
            else {
                continue;
            };

            let existing = self.boxes.swap_remove(i);
            if count_as_modified && !existing.is_terrain {
                let overlap = box_volume(ix_min, ix_max) as u64;
                self.modified_block_count = self.modified_block_count.saturating_sub(overlap);
            }
            diff.record_removed(existing.id);
            self.push_split_remains(&existing, ix_min, ix_max, diff);
        }
    }

    fn push_split_remains(
        &mut self,
        orig: &WorldBox,
        ix_min: Int3,
        ix_max: Int3,
        diff: &mut WorldDiff,
    ) {
        let min = orig.min;
        let max = orig.max;

        if min.x < ix_min.x {
            self.push_box(
                Int3::new(min.x, min.y, min.z),
                Int3::new(ix_min.x - 1, max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
                diff,
            );
        }
        if ix_max.x < max.x {
            self.push_box(
                Int3::new(ix_max.x + 1, min.y, min.z),
                Int3::new(max.x, max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
                diff,
            );
        }
        if min.y < ix_min.y {
            self.push_box(
                Int3::new(ix_min.x, min.y, min.z),
                Int3::new(ix_max.x, ix_min.y - 1, max.z),
                orig.block.clone(),
                orig.is_terrain,
                diff,
            );
        }
        if ix_max.y < max.y {
            self.push_box(
                Int3::new(ix_min.x, ix_max.y + 1, min.z),
                Int3::new(ix_max.x, max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
                diff,
            );
        }
        if min.z < ix_min.z {
            self.push_box(
                Int3::new(ix_min.x, ix_min.y, min.z),
                Int3::new(ix_max.x, ix_max.y, ix_min.z - 1),
                orig.block.clone(),
                orig.is_terrain,
                diff,
            );
        }
        if ix_max.z < max.z {
            self.push_box(
                Int3::new(ix_min.x, ix_min.y, ix_max.z + 1),
                Int3::new(ix_max.x, ix_max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
                diff,
            );
        }
    }

    fn push_box(
        &mut self,
        min: Int3,
        max: Int3,
        block: BlockAppearance,
        is_terrain: bool,
        diff: &mut WorldDiff,
    ) {
        let id = BoxId(self.next_box_id);
        self.next_box_id += 1;
        let entry = WorldBox {
            id,
            min,
            max,
            block,
            is_terrain,
        };
        diff.record_added(entry.clone());
        self.boxes.push(entry);
    }
}

fn easter_egg_block_for_y(y: i32) -> &'static str {
    match y {
        50 | -10 => "minecraft:iron_block",
        30 | -30 => "minecraft:sea_lantern",
        20 => "minecraft:glass",
        0 | -40 => "minecraft:diamond_block",
        -60 => "minecraft:tnt",
        _ => "minecraft:gold_block",
    }
}

fn intersect(a_min: Int3, a_max: Int3, b_min: Int3, b_max: Int3) -> Option<(Int3, Int3)> {
    let ix_min = Int3::new(
        a_min.x.max(b_min.x),
        a_min.y.max(b_min.y),
        a_min.z.max(b_min.z),
    );
    let ix_max = Int3::new(
        a_max.x.min(b_max.x),
        a_max.y.min(b_max.y),
        a_max.z.min(b_max.z),
    );
    if ix_min.x <= ix_max.x && ix_min.y <= ix_max.y && ix_min.z <= ix_max.z {
        Some((ix_min, ix_max))
    } else {
        None
    }
}

pub fn box_volume(min: Int3, max: Int3) -> i64 {
    i64::from(max.x - min.x + 1) * i64::from(max.y - min.y + 1) * i64::from(max.z - min.z + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{SyncBlock, SyncBounds, SyncRegion};

    fn total_volume(state: &WorldState) -> i64 {
        state.boxes().iter().map(WorldBox::volume).sum()
    }

    fn assert_boxes_disjoint(state: &WorldState) {
        let boxes = state.boxes();
        for i in 0..boxes.len() {
            for j in (i + 1)..boxes.len() {
                assert!(
                    intersect(boxes[i].min, boxes[i].max, boxes[j].min, boxes[j].max).is_none(),
                    "overlapping boxes: {:?} and {:?}",
                    boxes[i],
                    boxes[j]
                );
            }
        }
    }

    #[test]
    fn initial_terrain_has_expected_boxes_and_volume() {
        let (state, diff) = WorldState::new_with_initial_terrain();
        assert_eq!(state.boxes().len(), 11);
        assert_eq!(diff.added.len(), 11);
        assert!(diff.removed.is_empty());
        assert_eq!(state.modified_block_count, 0);
        assert_boxes_disjoint(&state);

        // 400*400 * (124 stone + 2 dirt) + 9 * (97*97 grass)
        let expected_vol = 400 * 400 * 126 + 9 * (97 * 97);
        assert_eq!(total_volume(&state), expected_vol);
    }

    #[test]
    fn carve_box_splits_into_six_pieces_and_preserves_volume() {
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let base_vol = total_volume(&state);

        // Place a 5x5x5 cube of gold above terrain.
        let gold = BlockAppearance::from_block_id("minecraft:gold_block", false, false);
        state.apply_region(Int3::new(100, 65, 100), Int3::new(104, 69, 104), gold, true);
        assert_eq!(state.modified_block_count, 125);
        assert_eq!(total_volume(&state), base_vol + 125);

        // Carve the center 3x3x3 with air -> 5x5x5 minus 3x3x3 = 98 remaining, split into 6 boxes.
        let air = BlockAppearance::from_block_id("minecraft:air", false, false);
        let diff = state.apply_region(Int3::new(101, 66, 101), Int3::new(103, 68, 103), air, true);
        assert_eq!(diff.removed.len(), 1);
        assert_eq!(diff.added.len(), 6);
        assert_eq!(state.modified_block_count, 98);
        assert_eq!(total_volume(&state), base_vol + 98);
        assert_boxes_disjoint(&state);
    }

    #[test]
    fn air_carve_at_y59_reveals_easter_egg_once() {
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let air = BlockAppearance::from_block_id("minecraft:air", false, false);
        state.apply_region(Int3::new(100, 50, 100), Int3::new(100, 62, 100), air, true);

        let has_iron_egg = state.boxes().iter().any(|b| {
            b.block.kind == BlockKind::Iron
                && b.min == Int3::new(99, 50, 99)
                && b.max == Int3::new(101, 50, 101)
        });
        assert!(
            !has_iron_egg,
            "egg at (100,50,100) should have center carved out by air"
        );
        assert!(
            state
                .boxes()
                .iter()
                .any(|b| b.block.kind == BlockKind::Iron),
            "remaining iron egg ring around (100,50,100) should exist"
        );
        assert_boxes_disjoint(&state);
    }

    #[test]
    fn snapshot_resets_and_restores_modified_regions() {
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let delta = BlockDeltaPayload {
            world_epoch: 1,
            seq: 1,
            stream_id: "s1".into(),
            bounds: SyncBounds {
                min: [100, 63, 100],
                max: [100, 63, 100],
            },
            block: SyncBlock {
                block_id: "minecraft:diamond_block".into(),
                state: None,
            },
        };
        state.apply_block_delta(&delta);
        assert_eq!(state.modified_block_count, 1);

        let snap = SnapshotPayload {
            world_epoch: 2,
            seq: 5,
            world_constants: None,
            regions: vec![SyncRegion {
                bounds: SyncBounds {
                    min: [102, 63, 102],
                    max: [103, 64, 103],
                },
                block: SyncBlock {
                    block_id: "minecraft:sea_lantern".into(),
                    state: None,
                },
            }],
            active_stream: None,
        };
        let diff = state.apply_snapshot(&snap);
        assert_eq!(state.world_epoch, 2);
        assert_eq!(state.seq, 5);
        assert_eq!(state.modified_block_count, 8);
        assert_eq!(diff.added.len(), state.boxes().len());
        assert!(!diff.removed.is_empty());
        assert!(
            !state
                .boxes()
                .iter()
                .any(|b| b.block.kind == BlockKind::Diamond)
        );
        assert_boxes_disjoint(&state);
    }
}
