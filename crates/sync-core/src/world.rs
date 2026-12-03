//! Axis-aligned box world representation with 6-way carving and initial 1.21.11 terrain.

use std::collections::HashSet;

use crate::coords::{
    Int3, MAX_X, MAX_Z, MIN_X, MIN_Z, PLOT_COUNT, PLOT_GRASS_HALF, Vec3f, Y_MIN, Y_SEA, floor_cell,
    normalize_bounds, plot_origin,
};
use crate::protocol::{ActiveStream, BlockDeltaPayload, SnapshotPayload, SyncBlock};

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RaycastHit {
    pub cell: Int3,
    pub distance: f32,
    pub is_grass: bool,
}

#[derive(Clone, Debug)]
pub struct WorldState {
    next_box_id: u64,
    boxes: Vec<WorldBox>,
    revealed_eggs: HashSet<Int3>,
    pub world_epoch: i64,
    pub seq: i64,
    pub modified_block_count: u64,
    pub last_placed_cell: Option<Int3>,
    pub active_stream: Option<ActiveStream>,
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
            last_placed_cell: None,
            active_stream: None,
        };
        let mut diff = WorldDiff::default();
        state.populate_initial_terrain(&mut diff);
        (state, diff)
    }

    pub fn boxes(&self) -> &[WorldBox] {
        &self.boxes
    }

    pub fn apply_stream_updated(&mut self, active_stream: Option<ActiveStream>) {
        self.active_stream = active_stream;
    }

    /// Resets the world to initial terrain and applies every region from a `snapshot` message.
    pub fn apply_snapshot(&mut self, snapshot: &SnapshotPayload) -> WorldDiff {
        let removed: Vec<BoxId> = self.boxes.iter().map(|b| b.id).collect();
        self.boxes.clear();
        self.revealed_eggs.clear();
        self.modified_block_count = 0;
        self.last_placed_cell = None;
        self.world_epoch = snapshot.world_epoch;
        self.seq = snapshot.seq;
        self.active_stream = snapshot.active_stream.clone();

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
        let (min, max) = normalize_bounds(
            Int3::from_array(delta.bounds.min),
            Int3::from_array(delta.bounds.max),
        );
        let block = BlockAppearance::from_sync_block(&delta.block);
        let is_air = block.kind == BlockKind::Air;
        self.last_placed_cell = Some(Int3::new(
            (min.x + max.x) / 2,
            if is_air { min.y } else { max.y },
            (min.z + max.z) / 2,
        ));
        self.apply_region(min, max, block, true)
    }

    /// Casts a ray against all solid world boxes and returns the closest hit within `max_distance`.
    pub fn raycast_solid(
        &self,
        origin: Vec3f,
        direction: Vec3f,
        max_distance: f32,
    ) -> Option<RaycastHit> {
        let len_sq =
            direction.x * direction.x + direction.y * direction.y + direction.z * direction.z;
        if len_sq < 1e-12 {
            return None;
        }
        let inv_len = len_sq.sqrt().recip();
        let dir = Vec3f::new(
            direction.x * inv_len,
            direction.y * inv_len,
            direction.z * inv_len,
        );

        let mut best: Option<(f32, &WorldBox, Vec3f)> = None;
        for b in &self.boxes {
            if b.block.kind == BlockKind::Air {
                continue;
            }
            let b_min = [b.min.x as f32, b.min.y as f32, b.min.z as f32];
            let b_max = [
                b.max.x as f32 + 1.0,
                b.max.y as f32 + 1.0,
                b.max.z as f32 + 1.0,
            ];
            let Some((t, normal)) = ray_aabb_intersect(origin, dir, b_min, b_max, max_distance)
            else {
                continue;
            };
            if best.is_none_or(|(best_t, _, _)| t < best_t) {
                best = Some((t, b, normal));
            }
        }

        let (distance, hit_box, normal) = best?;
        let sample = Vec3f::new(
            origin.x + dir.x * distance - normal.x * 0.001,
            origin.y + dir.y * distance - normal.y * 0.001,
            origin.z + dir.z * distance - normal.z * 0.001,
        );
        let raw_cell = floor_cell(sample);
        let cell = Int3::new(
            raw_cell.x.clamp(hit_box.min.x, hit_box.max.x),
            raw_cell.y.clamp(hit_box.min.y, hit_box.max.y),
            raw_cell.z.clamp(hit_box.min.z, hit_box.max.z),
        );
        Some(RaycastHit {
            cell,
            distance,
            is_grass: hit_box.block.kind == BlockKind::Grass,
        })
    }

    /// Resolves axis-separated AABB movement for a player cylinder/box centered at `feet`.
    pub fn resolve_axis_move(
        &self,
        feet: Vec3f,
        delta: Vec3f,
        radius: f32,
        height: f32,
    ) -> (Vec3f, bool) {
        const EPS: f32 = 1e-4;
        let mut x = feet.x;
        let mut y = feet.y;
        let mut z = feet.z;

        // X axis
        if delta.x.abs() > 1e-7 {
            let mut target_x = x + delta.x;
            for b in &self.boxes {
                if b.block.kind == BlockKind::Air {
                    continue;
                }
                let by_min = b.min.y as f32;
                let by_max = b.max.y as f32 + 1.0;
                let bz_min = b.min.z as f32;
                let bz_max = b.max.z as f32 + 1.0;
                if y + height <= by_min + EPS || y >= by_max - EPS {
                    continue;
                }
                if z + radius <= bz_min + EPS || z - radius >= bz_max - EPS {
                    continue;
                }
                let bx_min = b.min.x as f32;
                let bx_max = b.max.x as f32 + 1.0;
                if delta.x > 0.0 && x + radius <= bx_min + EPS && target_x + radius > bx_min {
                    target_x = target_x.min(bx_min - radius);
                } else if delta.x < 0.0 && x - radius >= bx_max - EPS && target_x - radius < bx_max
                {
                    target_x = target_x.max(bx_max + radius);
                }
            }
            x = target_x;
        }

        // Z axis
        if delta.z.abs() > 1e-7 {
            let mut target_z = z + delta.z;
            for b in &self.boxes {
                if b.block.kind == BlockKind::Air {
                    continue;
                }
                let by_min = b.min.y as f32;
                let by_max = b.max.y as f32 + 1.0;
                let bx_min = b.min.x as f32;
                let bx_max = b.max.x as f32 + 1.0;
                if y + height <= by_min + EPS || y >= by_max - EPS {
                    continue;
                }
                if x + radius <= bx_min + EPS || x - radius >= bx_max - EPS {
                    continue;
                }
                let bz_min = b.min.z as f32;
                let bz_max = b.max.z as f32 + 1.0;
                if delta.z > 0.0 && z + radius <= bz_min + EPS && target_z + radius > bz_min {
                    target_z = target_z.min(bz_min - radius);
                } else if delta.z < 0.0 && z - radius >= bz_max - EPS && target_z - radius < bz_max
                {
                    target_z = target_z.max(bz_max + radius);
                }
            }
            z = target_z;
        }

        // Y axis
        let mut grounded = false;
        let mut target_y = y + delta.y;
        for b in &self.boxes {
            if b.block.kind == BlockKind::Air {
                continue;
            }
            let bx_min = b.min.x as f32;
            let bx_max = b.max.x as f32 + 1.0;
            let bz_min = b.min.z as f32;
            let bz_max = b.max.z as f32 + 1.0;
            if x + radius <= bx_min + EPS || x - radius >= bx_max - EPS {
                continue;
            }
            if z + radius <= bz_min + EPS || z - radius >= bz_max - EPS {
                continue;
            }
            let by_min = b.min.y as f32;
            let by_max = b.max.y as f32 + 1.0;
            if delta.y <= 0.0 && y >= by_max - EPS && target_y <= by_max + EPS {
                target_y = target_y.max(by_max);
                grounded = true;
            } else if delta.y > 0.0 && y + height <= by_min + EPS && target_y + height > by_min {
                target_y = target_y.min(by_min - height);
            }
        }
        y = target_y;

        (Vec3f::new(x, y, z), grounded)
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

fn ray_aabb_intersect(
    origin: Vec3f,
    dir: Vec3f,
    b_min: [f32; 3],
    b_max: [f32; 3],
    max_distance: f32,
) -> Option<(f32, Vec3f)> {
    let o = [origin.x, origin.y, origin.z];
    let d = [dir.x, dir.y, dir.z];

    let mut t_min = 0.0_f32;
    let mut t_max = max_distance;
    let mut hit_normal = [0.0_f32; 3];

    for axis in 0..3 {
        if d[axis].abs() < 1e-8 {
            if o[axis] < b_min[axis] || o[axis] > b_max[axis] {
                return None;
            }
        } else {
            let inv_d = 1.0 / d[axis];
            let mut t1 = (b_min[axis] - o[axis]) * inv_d;
            let mut t2 = (b_max[axis] - o[axis]) * inv_d;
            let mut n = -1.0_f32;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
                n = 1.0;
            }
            if t1 > t_min {
                t_min = t1;
                hit_normal = [0.0; 3];
                hit_normal[axis] = n;
            }
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
    }

    if t_min > 1e-4 && t_min <= max_distance {
        Some((
            t_min,
            Vec3f::new(hit_normal[0], hit_normal[1], hit_normal[2]),
        ))
    } else {
        None
    }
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

    #[test]
    fn raycast_and_collision_work_on_terrain_and_walls() {
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let gold = BlockAppearance::from_block_id("minecraft:gold_block", false, false);
        state.apply_region(Int3::new(100, 63, 100), Int3::new(100, 64, 100), gold, true);

        // Raycast from south looking north at the gold pillar (within 16m)
        let hit = state
            .raycast_solid(
                Vec3f::new(100.5, 64.6, 110.5),
                Vec3f::new(0.0, 0.0, -1.0),
                16.0,
            )
            .expect("should hit gold block");
        assert_eq!(hit.cell, Int3::new(100, 64, 100));
        assert!(!hit.is_grass);

        // Beyond 16m should miss
        assert!(
            state
                .raycast_solid(
                    Vec3f::new(100.5, 64.6, 120.5),
                    Vec3f::new(0.0, 0.0, -1.0),
                    16.0
                )
                .is_none()
        );

        // Gravity onto grass y=62 lands at y=63.0
        let (landed, grounded) = state.resolve_axis_move(
            Vec3f::new(100.5, 63.04, 114.5),
            Vec3f::new(0.0, -0.2, 0.0),
            0.28,
            1.8,
        );
        assert!(grounded);
        assert!((landed.y - 63.0).abs() < 1e-5);

        // Walking north into the gold pillar stops at z = 101.0 + 0.28
        let (blocked, _) = state.resolve_axis_move(
            Vec3f::new(100.5, 63.0, 101.5),
            Vec3f::new(0.0, 0.0, -2.0),
            0.28,
            1.8,
        );
        assert!((blocked.z - 101.28).abs() < 1e-4, "got z={}", blocked.z);
    }

    #[test]
    fn large_scene_split_and_raycast_stay_consistent() {
        let t0 = std::time::Instant::now();
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let solid = BlockAppearance::from_block_id("minecraft:stone_bricks", false, false);
        // 20 x 10 x 20 = 4,000 blocks placed in plot 0
        state.apply_region(Int3::new(90, 64, 90), Int3::new(109, 73, 109), solid, true);
        let fill_ms = t0.elapsed().as_secs_f64() * 1000.0;

        // Carve 10 x 6 x 10 = 600 air blocks inside (3,400 remaining placed blocks)
        let t1 = std::time::Instant::now();
        let carve_diff = state.apply_region(
            Int3::new(95, 66, 95),
            Int3::new(104, 71, 104),
            BlockAppearance::from_block_id("minecraft:air", false, false),
            true,
        );
        let carve_ms = t1.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(state.modified_block_count, 3400);
        assert!(!carve_diff.added.is_empty());
        assert_boxes_disjoint(&state);

        // Inside carved hollow should have no solid block; shooting out hits the inner wall.
        let t2 = std::time::Instant::now();
        let mut hits = 0_usize;
        for i in 0..100 {
            let x = 96.5 + (i % 8) as f32 * 0.5;
            if state
                .raycast_solid(Vec3f::new(x, 68.5, 100.0), Vec3f::new(0.0, 0.0, -1.0), 16.0)
                .is_some_and(|h| h.cell.z == 94)
            {
                hits += 1;
            }
        }
        let raycast_ms = t2.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(hits, 100);
        eprintln!(
            "sync-core perf: fill4000={fill_ms:.2}ms carve600={carve_ms:.2}ms raycast100={raycast_ms:.2}ms boxes={}",
            state.boxes().len()
        );
    }

    #[test]
    fn unknown_block_ids_render_as_unknown_and_carve_cleanly() {
        let snap = SnapshotPayload {
            world_epoch: 5,
            seq: 1,
            world_constants: None,
            regions: vec![SyncRegion {
                bounds: crate::protocol::SyncBounds {
                    min: [90, 63, 90],
                    max: [92, 65, 92],
                },
                block: SyncBlock {
                    block_id: "minecraft:cherry_planks".into(),
                    state: None,
                },
            }],
            active_stream: None,
        };
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let snap_diff = state.apply_snapshot(&snap);
        assert!(!snap_diff.added.is_empty());
        assert_eq!(state.modified_block_count, 27);
        assert!(
            state
                .boxes()
                .iter()
                .any(|b| b.block.kind == BlockKind::Unknown
                    && b.block.block_id == "minecraft:cherry_planks")
        );

        // Add another unknown block ID via blockDelta, then carve center with air
        let delta_place = BlockDeltaPayload {
            world_epoch: 5,
            seq: 2,
            stream_id: "s1".into(),
            bounds: crate::protocol::SyncBounds {
                min: [94, 63, 94],
                max: [94, 64, 94],
            },
            block: SyncBlock {
                block_id: "minecraft:copper_bulb".into(),
                state: None,
            },
        };
        let d1 = state.apply_block_delta(&delta_place);
        assert_eq!(d1.added.len(), 1);
        assert_eq!(d1.added[0].block.kind, BlockKind::Unknown);
        assert_eq!(state.modified_block_count, 29);

        let delta_carve = BlockDeltaPayload {
            world_epoch: 5,
            seq: 3,
            stream_id: "s1".into(),
            bounds: crate::protocol::SyncBounds {
                min: [91, 64, 91],
                max: [91, 64, 91],
            },
            block: SyncBlock {
                block_id: "minecraft:air".into(),
                state: None,
            },
        };
        let _d2 = state.apply_block_delta(&delta_carve);
        assert_eq!(state.modified_block_count, 28);
        assert_boxes_disjoint(&state);

        let hit = state
            .raycast_solid(
                Vec3f::new(94.5, 64.5, 99.0),
                Vec3f::new(0.0, 0.0, -1.0),
                16.0,
            )
            .expect("should hit unknown block");
        assert_eq!(hit.cell, Int3::new(94, 64, 94));
    }
}
