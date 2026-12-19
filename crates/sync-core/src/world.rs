//! Axis-aligned box world representation with `16x16x16` sparse-chunk greedy merging and initial terrain.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::coords::{
    Int3, MAX_X, MAX_Z, MIN_X, MIN_Z, PLOT_COUNT, PLOT_GRASS_HALF, Vec3f, Y_MIN, Y_SEA, floor_cell,
    normalize_bounds, plot_origin,
};
use crate::protocol::{ActiveStream, BlockDeltaPayload, SnapshotPayload, SyncBlock};

pub const CHUNK_SIZE: i32 = 16;
const CHUNK_DIM: usize = CHUNK_SIZE as usize;
const CHUNK_CELLS: usize = CHUNK_DIM * CHUNK_DIM * CHUNK_DIM;
const CHUNK_WORDS: usize = CHUNK_CELLS / 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WoolColor {
    White,
    Orange,
    Magenta,
    LightBlue,
    Yellow,
    Lime,
    Pink,
    Gray,
    LightGray,
    Cyan,
    Purple,
    Blue,
    Brown,
    Green,
    Red,
    Black,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrickKind {
    Red,
    Stone,
    Deepslate,
    Mud,
    Quartz,
    Prismarine,
    EndStone,
}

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
    Wool(WoolColor),
    TintedGlass,
    Ice,
    PackedIce,
    BlueIce,
    Slime,
    Honey,
    Brick(BrickKind),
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
            "minecraft:white_wool" => Self::Wool(WoolColor::White),
            "minecraft:orange_wool" => Self::Wool(WoolColor::Orange),
            "minecraft:magenta_wool" => Self::Wool(WoolColor::Magenta),
            "minecraft:light_blue_wool" => Self::Wool(WoolColor::LightBlue),
            "minecraft:yellow_wool" => Self::Wool(WoolColor::Yellow),
            "minecraft:lime_wool" => Self::Wool(WoolColor::Lime),
            "minecraft:pink_wool" => Self::Wool(WoolColor::Pink),
            "minecraft:gray_wool" => Self::Wool(WoolColor::Gray),
            "minecraft:light_gray_wool" => Self::Wool(WoolColor::LightGray),
            "minecraft:cyan_wool" => Self::Wool(WoolColor::Cyan),
            "minecraft:purple_wool" => Self::Wool(WoolColor::Purple),
            "minecraft:blue_wool" => Self::Wool(WoolColor::Blue),
            "minecraft:brown_wool" => Self::Wool(WoolColor::Brown),
            "minecraft:green_wool" => Self::Wool(WoolColor::Green),
            "minecraft:red_wool" => Self::Wool(WoolColor::Red),
            "minecraft:black_wool" => Self::Wool(WoolColor::Black),
            "minecraft:tinted_glass" => Self::TintedGlass,
            "minecraft:ice" => Self::Ice,
            "minecraft:packed_ice" => Self::PackedIce,
            "minecraft:blue_ice" => Self::BlueIce,
            "minecraft:slime_block" => Self::Slime,
            "minecraft:honey_block" => Self::Honey,
            "minecraft:bricks" => Self::Brick(BrickKind::Red),
            "minecraft:stone_bricks" => Self::Brick(BrickKind::Stone),
            "minecraft:deepslate_bricks" => Self::Brick(BrickKind::Deepslate),
            "minecraft:mud_bricks" => Self::Brick(BrickKind::Mud),
            "minecraft:quartz_bricks" => Self::Brick(BrickKind::Quartz),
            "minecraft:prismarine_bricks" => Self::Brick(BrickKind::Prismarine),
            "minecraft:end_stone_bricks" => Self::Brick(BrickKind::EndStone),
            _ => Self::Unknown,
        }
    }

    /// Returns true if this block emits light visibly at night.
    pub const fn is_luminous(self) -> bool {
        matches!(self, Self::SeaLantern)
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
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty()
    }

    pub fn merge(&mut self, other: WorldDiff) {
        for id in other.removed {
            self.record_removed(id);
        }
        for b in other.added {
            self.record_added(b);
        }
    }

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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PaletteKey {
    block_id: String,
    kind: BlockKind,
    snowy: bool,
    unstable: bool,
}

#[derive(Clone, Debug)]
struct ChunkData {
    cells: Box<[u32]>,
    tracked_mask: [u64; CHUNK_WORDS],
    non_empty_count: u16,
    boxes: Vec<WorldBox>,
}

impl ChunkData {
    fn new() -> Self {
        Self {
            cells: vec![0; CHUNK_CELLS].into_boxed_slice(),
            tracked_mask: [0; CHUNK_WORDS],
            non_empty_count: 0,
            boxes: Vec::new(),
        }
    }

    #[inline]
    fn idx(lx: usize, ly: usize, lz: usize) -> usize {
        (ly << 8) | (lz << 4) | lx
    }

    #[inline]
    fn is_tracked(&self, idx: usize) -> bool {
        (self.tracked_mask[idx >> 6] & (1u64 << (idx & 63))) != 0
    }

    #[inline]
    fn set_tracked(&mut self, idx: usize, tracked: bool) {
        let word = &mut self.tracked_mask[idx >> 6];
        let bit = 1u64 << (idx & 63);
        if tracked {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }
}

#[derive(Clone, Debug)]
pub struct WorldState {
    next_box_id: u64,
    base_boxes: Vec<WorldBox>,
    chunks: HashMap<(i32, i32, i32), ChunkData>,
    dirty_chunks: BTreeSet<(i32, i32, i32)>,
    pending_diff: WorldDiff,
    palette: Vec<BlockAppearance>,
    palette_index: HashMap<PaletteKey, u32>,
    revealed_eggs: HashSet<Int3>,
    pub world_epoch: i64,
    pub seq: i64,
    pub modified_block_count: u64,
    pub last_placed_cell: Option<Int3>,
    pub active_stream: Option<ActiveStream>,
}

impl WorldState {
    /// Builds the initial flat terrain (`y=-64..59` stone, `60..61` dirt, 25 grass plots at `y=62`).
    pub fn new_with_initial_terrain() -> (Self, WorldDiff) {
        let mut state = Self {
            next_box_id: 1,
            base_boxes: Vec::with_capacity(64),
            chunks: HashMap::new(),
            dirty_chunks: BTreeSet::new(),
            pending_diff: WorldDiff::default(),
            palette: vec![BlockAppearance::from_block_id(
                "minecraft:air",
                false,
                false,
            )],
            palette_index: HashMap::new(),
            revealed_eggs: HashSet::new(),
            world_epoch: 0,
            seq: 0,
            modified_block_count: 0,
            last_placed_cell: None,
            active_stream: None,
        };
        state.populate_initial_terrain();
        let diff = state.flush_dirty_chunks();
        (state, diff)
    }

    pub fn boxes(&self) -> Vec<WorldBox> {
        let mut out = Vec::with_capacity(self.box_count());
        out.extend(self.base_boxes.iter().cloned());
        for chunk in self.chunks.values() {
            out.extend(chunk.boxes.iter().cloned());
        }
        out
    }

    pub fn box_count(&self) -> usize {
        self.base_boxes.len()
            + self
                .chunks
                .values()
                .map(|chunk| chunk.boxes.len())
                .sum::<usize>()
    }

    pub fn apply_stream_updated(&mut self, active_stream: Option<ActiveStream>) {
        self.active_stream = active_stream;
    }

    /// Resets the world to initial terrain and applies every region from a `snapshot` message.
    pub fn apply_snapshot(&mut self, snapshot: &SnapshotPayload) -> WorldDiff {
        let base_ids: Vec<BoxId> = self.base_boxes.iter().map(|b| b.id).collect();
        for id in base_ids {
            self.pending_diff.record_removed(id);
        }
        let chunk_ids: Vec<BoxId> = self
            .chunks
            .values()
            .flat_map(|c| c.boxes.iter().map(|b| b.id))
            .collect();
        for id in chunk_ids {
            self.pending_diff.record_removed(id);
        }

        self.base_boxes.clear();
        self.chunks.clear();
        self.dirty_chunks.clear();
        self.palette.truncate(1);
        self.palette_index.clear();
        self.revealed_eggs.clear();
        self.modified_block_count = 0;
        self.last_placed_cell = None;
        self.world_epoch = snapshot.world_epoch;
        self.seq = snapshot.seq;
        self.active_stream = snapshot.active_stream.clone();

        self.populate_initial_terrain();

        for region in &snapshot.regions {
            let block = BlockAppearance::from_sync_block(&region.block);
            self.apply_region_deferred(
                Int3::from_array(region.bounds.min),
                Int3::from_array(region.bounds.max),
                block,
                true,
            );
        }

        self.flush_dirty_chunks()
    }

    /// Enqueues a single `blockDelta` update into sparse chunks without greedy-merging yet.
    /// Call [`Self::flush_dirty_chunks`] at the end of a frame/batch to emit merged `WorldDiff`s.
    pub fn apply_block_delta_deferred(&mut self, delta: &BlockDeltaPayload) {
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
        self.apply_region_deferred(min, max, block, true);
    }

    /// Applies a single `blockDelta` update immediately and returns the resulting box diff.
    pub fn apply_block_delta(&mut self, delta: &BlockDeltaPayload) -> WorldDiff {
        self.apply_block_delta_deferred(delta);
        self.flush_dirty_chunks()
    }

    /// Re-meshes any dirty `16x16x16` chunks into greedy-merged boxes and returns accumulated diffs.
    pub fn flush_dirty_chunks(&mut self) -> WorldDiff {
        let mut diff = std::mem::take(&mut self.pending_diff);
        let dirty = std::mem::take(&mut self.dirty_chunks);
        for ck in dirty {
            let Some(mut chunk) = self.chunks.remove(&ck) else {
                continue;
            };
            for old in chunk.boxes.drain(..) {
                diff.record_removed(old.id);
            }
            if chunk.non_empty_count == 0 {
                continue;
            }
            self.greedy_mesh_chunk(ck, &mut chunk, &mut diff);
            self.chunks.insert(ck, chunk);
        }
        diff
    }

    fn greedy_mesh_chunk(
        &mut self,
        ck: (i32, i32, i32),
        chunk: &mut ChunkData,
        diff: &mut WorldDiff,
    ) {
        let mut visited = [false; CHUNK_CELLS];
        let base_x = ck.0 * CHUNK_SIZE;
        let base_y = ck.1 * CHUNK_SIZE;
        let base_z = ck.2 * CHUNK_SIZE;

        for ly in 0..CHUNK_DIM {
            for lz in 0..CHUNK_DIM {
                for lx in 0..CHUNK_DIM {
                    let start_idx = ChunkData::idx(lx, ly, lz);
                    if visited[start_idx] {
                        continue;
                    }
                    let key = chunk.cells[start_idx];
                    if key == 0 {
                        continue;
                    }

                    let mut dx = 1;
                    while lx + dx < CHUNK_DIM {
                        let i = ChunkData::idx(lx + dx, ly, lz);
                        if visited[i] || chunk.cells[i] != key {
                            break;
                        }
                        dx += 1;
                    }

                    let mut dz = 1;
                    'expand_z: while lz + dz < CHUNK_DIM {
                        for ix in lx..(lx + dx) {
                            let i = ChunkData::idx(ix, ly, lz + dz);
                            if visited[i] || chunk.cells[i] != key {
                                break 'expand_z;
                            }
                        }
                        dz += 1;
                    }

                    let mut dy = 1;
                    'expand_y: while ly + dy < CHUNK_DIM {
                        for iz in lz..(lz + dz) {
                            for ix in lx..(lx + dx) {
                                let i = ChunkData::idx(ix, ly + dy, iz);
                                if visited[i] || chunk.cells[i] != key {
                                    break 'expand_y;
                                }
                            }
                        }
                        dy += 1;
                    }

                    for iy in ly..(ly + dy) {
                        for iz in lz..(lz + dz) {
                            for ix in lx..(lx + dx) {
                                visited[ChunkData::idx(ix, iy, iz)] = true;
                            }
                        }
                    }

                    let id = BoxId(self.next_box_id);
                    self.next_box_id += 1;
                    let min = Int3::new(base_x + lx as i32, base_y + ly as i32, base_z + lz as i32);
                    let max = Int3::new(
                        min.x + dx as i32 - 1,
                        min.y + dy as i32 - 1,
                        min.z + dz as i32 - 1,
                    );
                    let entry = WorldBox {
                        id,
                        min,
                        max,
                        block: self.palette[key as usize].clone(),
                        is_terrain: false,
                    };
                    diff.record_added(entry.clone());
                    chunk.boxes.push(entry);
                }
            }
        }
    }

    fn collect_chunks_in_cell_range(&self, min: Int3, max: Int3) -> Vec<&ChunkData> {
        if self.chunks.is_empty() {
            return Vec::new();
        }
        let cx0 = min.x.div_euclid(CHUNK_SIZE);
        let cx1 = max.x.div_euclid(CHUNK_SIZE);
        let cy0 = min.y.div_euclid(CHUNK_SIZE);
        let cy1 = max.y.div_euclid(CHUNK_SIZE);
        let cz0 = min.z.div_euclid(CHUNK_SIZE);
        let cz1 = max.z.div_euclid(CHUNK_SIZE);
        let mut out = Vec::new();
        for cy in cy0..=cy1 {
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    if let Some(chunk) = self.chunks.get(&(cx, cy, cz)) {
                        out.push(chunk);
                    }
                }
            }
        }
        out
    }

    /// Finds up to `max_count` nearest light-anchor positions on luminous boxes within `radius` of `center`.
    /// Each anchor is slightly offset toward `center` outside the box surface so point lights illuminate nearby faces.
    pub fn nearby_luminous_points(
        &self,
        center: Vec3f,
        radius: f32,
        max_count: usize,
    ) -> Vec<Vec3f> {
        if max_count == 0 || radius <= 0.0 {
            return Vec::new();
        }
        let r_ceil = radius.ceil() as i32;
        let min_c = Int3::new(
            center.x.floor() as i32 - r_ceil,
            center.y.floor() as i32 - r_ceil,
            center.z.floor() as i32 - r_ceil,
        );
        let max_c = Int3::new(
            center.x.floor() as i32 + r_ceil,
            center.y.floor() as i32 + r_ceil,
            center.z.floor() as i32 + r_ceil,
        );
        let radius_sq = radius * radius;
        let nearby_chunks = self.collect_chunks_in_cell_range(min_c, max_c);
        let mut candidates: Vec<(f32, Vec3f)> = Vec::new();

        for b in self
            .base_boxes
            .iter()
            .chain(nearby_chunks.iter().flat_map(|c| c.boxes.iter()))
        {
            if !b.block.kind.is_luminous() {
                continue;
            }
            let min_x = b.min.x as f32;
            let max_x = b.max.x as f32 + 1.0;
            let min_y = b.min.y as f32;
            let max_y = b.max.y as f32 + 1.0;
            let min_z = b.min.z as f32;
            let max_z = b.max.z as f32 + 1.0;

            let closest = Vec3f::new(
                center.x.clamp(min_x, max_x),
                center.y.clamp(min_y, max_y),
                center.z.clamp(min_z, max_z),
            );
            let dx = center.x - closest.x;
            let dy = center.y - closest.y;
            let dz = center.z - closest.z;
            let dist_sq = dx * dx + dy * dy + dz * dz;
            if dist_sq > radius_sq {
                continue;
            }
            let anchor = if dist_sq > 1e-4 {
                let inv = dist_sq.sqrt().recip() * 0.35;
                Vec3f::new(
                    closest.x + dx * inv,
                    closest.y + dy * inv,
                    closest.z + dz * inv,
                )
            } else {
                Vec3f::new((min_x + max_x) * 0.5, max_y + 0.35, (min_z + max_z) * 0.5)
            };
            candidates.push((dist_sq, anchor));
        }

        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        candidates
            .into_iter()
            .take(max_count)
            .map(|(_, pos)| pos)
            .collect()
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

        let end = Vec3f::new(
            origin.x + dir.x * max_distance,
            origin.y + dir.y * max_distance,
            origin.z + dir.z * max_distance,
        );
        let min_c = Int3::new(
            origin.x.min(end.x).floor() as i32 - 1,
            origin.y.min(end.y).floor() as i32 - 1,
            origin.z.min(end.z).floor() as i32 - 1,
        );
        let max_c = Int3::new(
            origin.x.max(end.x).floor() as i32 + 1,
            origin.y.max(end.y).floor() as i32 + 1,
            origin.z.max(end.z).floor() as i32 + 1,
        );
        let nearby_chunks = self.collect_chunks_in_cell_range(min_c, max_c);

        let mut best: Option<(f32, &WorldBox, Vec3f)> = None;
        for b in self
            .base_boxes
            .iter()
            .chain(nearby_chunks.iter().flat_map(|c| c.boxes.iter()))
        {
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

        let min_c = Int3::new(
            (x - radius).min(x + delta.x - radius).floor() as i32 - 1,
            y.min(y + delta.y).floor() as i32 - 1,
            (z - radius).min(z + delta.z - radius).floor() as i32 - 1,
        );
        let max_c = Int3::new(
            (x + radius).max(x + delta.x + radius).floor() as i32 + 1,
            (y + height).max(y + delta.y + height).floor() as i32 + 1,
            (z + radius).max(z + delta.z + radius).floor() as i32 + 1,
        );
        let nearby_chunks = self.collect_chunks_in_cell_range(min_c, max_c);

        // X axis
        if delta.x.abs() > 1e-7 {
            let mut target_x = x + delta.x;
            for b in self
                .base_boxes
                .iter()
                .chain(nearby_chunks.iter().flat_map(|c| c.boxes.iter()))
            {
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
            for b in self
                .base_boxes
                .iter()
                .chain(nearby_chunks.iter().flat_map(|c| c.boxes.iter()))
            {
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
        for b in self
            .base_boxes
            .iter()
            .chain(nearby_chunks.iter().flat_map(|c| c.boxes.iter()))
        {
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

    /// Carves and optionally places a box region, returning the merged box diff.
    pub fn apply_region(
        &mut self,
        min: Int3,
        max: Int3,
        block: BlockAppearance,
        count_as_modified: bool,
    ) -> WorldDiff {
        self.apply_region_deferred(min, max, block, count_as_modified);
        self.flush_dirty_chunks()
    }

    fn intern_appearance(&mut self, block: &BlockAppearance) -> u32 {
        let key = PaletteKey {
            block_id: block.block_id.clone(),
            kind: block.kind,
            snowy: block.snowy,
            unstable: block.unstable,
        };
        if let Some(&id) = self.palette_index.get(&key) {
            return id;
        }
        let id = self.palette.len() as u32;
        self.palette.push(block.clone());
        self.palette_index.insert(key, id);
        id
    }

    fn apply_region_deferred(
        &mut self,
        a: Int3,
        b: Int3,
        block: BlockAppearance,
        count_as_modified: bool,
    ) {
        let (min, max) = normalize_bounds(a, b);
        let is_air = block.kind == BlockKind::Air;

        if is_air && min.y <= 59 {
            self.reveal_nearby_easter_eggs(min, max);
        }

        if min.y <= Y_SEA {
            self.carve_base_boxes(min, max);
        }

        let palette_id = if is_air {
            0
        } else {
            self.intern_appearance(&block)
        };
        self.write_chunk_region(min, max, palette_id, !is_air && count_as_modified);
    }

    fn write_chunk_region(&mut self, min: Int3, max: Int3, key: u32, tracked: bool) {
        let cx0 = min.x.div_euclid(CHUNK_SIZE);
        let cx1 = max.x.div_euclid(CHUNK_SIZE);
        let cy0 = min.y.div_euclid(CHUNK_SIZE);
        let cy1 = max.y.div_euclid(CHUNK_SIZE);
        let cz0 = min.z.div_euclid(CHUNK_SIZE);
        let cz1 = max.z.div_euclid(CHUNK_SIZE);

        for cy in cy0..=cy1 {
            let chunk_min_y = cy * CHUNK_SIZE;
            let ly0 = (min.y.max(chunk_min_y) - chunk_min_y) as usize;
            let ly1 = (max.y.min(chunk_min_y + CHUNK_SIZE - 1) - chunk_min_y) as usize;

            for cz in cz0..=cz1 {
                let chunk_min_z = cz * CHUNK_SIZE;
                let lz0 = (min.z.max(chunk_min_z) - chunk_min_z) as usize;
                let lz1 = (max.z.min(chunk_min_z + CHUNK_SIZE - 1) - chunk_min_z) as usize;

                for cx in cx0..=cx1 {
                    let ck = (cx, cy, cz);
                    if key == 0 && !self.chunks.contains_key(&ck) {
                        continue;
                    }
                    let chunk_min_x = cx * CHUNK_SIZE;
                    let lx0 = (min.x.max(chunk_min_x) - chunk_min_x) as usize;
                    let lx1 = (max.x.min(chunk_min_x + CHUNK_SIZE - 1) - chunk_min_x) as usize;

                    let chunk = self.chunks.entry(ck).or_insert_with(ChunkData::new);
                    let mut changed = false;
                    for ly in ly0..=ly1 {
                        for lz in lz0..=lz1 {
                            for lx in lx0..=lx1 {
                                let idx = ChunkData::idx(lx, ly, lz);
                                let old_key = chunk.cells[idx];
                                let was_tracked = chunk.is_tracked(idx);
                                if old_key == key && was_tracked == tracked {
                                    continue;
                                }
                                chunk.cells[idx] = key;
                                chunk.set_tracked(idx, tracked);
                                if old_key == 0 && key != 0 {
                                    chunk.non_empty_count += 1;
                                } else if old_key != 0 && key == 0 {
                                    chunk.non_empty_count -= 1;
                                }
                                if !was_tracked && tracked {
                                    self.modified_block_count =
                                        self.modified_block_count.saturating_add(1);
                                } else if was_tracked && !tracked {
                                    self.modified_block_count =
                                        self.modified_block_count.saturating_sub(1);
                                }
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.dirty_chunks.insert(ck);
                    }
                }
            }
        }
    }

    fn populate_initial_terrain(&mut self) {
        self.push_base_box(
            Int3::new(MIN_X, Y_MIN, MIN_Z),
            Int3::new(MAX_X, 59, MAX_Z),
            BlockAppearance::from_block_id("minecraft:stone", false, false),
            true,
        );
        self.push_base_box(
            Int3::new(MIN_X, 60, MIN_Z),
            Int3::new(MAX_X, 61, MAX_Z),
            BlockAppearance::from_block_id("minecraft:dirt", false, false),
            true,
        );
        for plot_index in 0..PLOT_COUNT {
            if let Some(origin) = plot_origin(plot_index) {
                self.push_base_box(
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
                );
            }
        }
    }

    fn reveal_nearby_easter_eggs(&mut self, cut_min: Int3, cut_max: Int3) {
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
                        self.carve_base_boxes(plate_min, plate_max);
                        self.write_chunk_region(plate_min, plate_max, 0, false);
                        self.push_base_box(
                            plate_min,
                            plate_max,
                            BlockAppearance::from_block_id(easter_egg_block_for_y(y), false, false),
                            true,
                        );
                    }
                }
                y += 10;
            }
        }
    }

    fn carve_base_boxes(&mut self, cut_min: Int3, cut_max: Int3) {
        let mut i = self.base_boxes.len();
        while i > 0 {
            i -= 1;
            let Some((ix_min, ix_max)) = intersect(
                self.base_boxes[i].min,
                self.base_boxes[i].max,
                cut_min,
                cut_max,
            ) else {
                continue;
            };

            let existing = self.base_boxes.swap_remove(i);
            self.pending_diff.record_removed(existing.id);
            self.push_split_remains(&existing, ix_min, ix_max);
        }
    }

    fn push_split_remains(&mut self, orig: &WorldBox, ix_min: Int3, ix_max: Int3) {
        let min = orig.min;
        let max = orig.max;

        if min.x < ix_min.x {
            self.push_base_box(
                Int3::new(min.x, min.y, min.z),
                Int3::new(ix_min.x - 1, max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
            );
        }
        if ix_max.x < max.x {
            self.push_base_box(
                Int3::new(ix_max.x + 1, min.y, min.z),
                Int3::new(max.x, max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
            );
        }
        if min.y < ix_min.y {
            self.push_base_box(
                Int3::new(ix_min.x, min.y, min.z),
                Int3::new(ix_max.x, ix_min.y - 1, max.z),
                orig.block.clone(),
                orig.is_terrain,
            );
        }
        if ix_max.y < max.y {
            self.push_base_box(
                Int3::new(ix_min.x, ix_max.y + 1, min.z),
                Int3::new(ix_max.x, max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
            );
        }
        if min.z < ix_min.z {
            self.push_base_box(
                Int3::new(ix_min.x, ix_min.y, min.z),
                Int3::new(ix_max.x, ix_max.y, ix_min.z - 1),
                orig.block.clone(),
                orig.is_terrain,
            );
        }
        if ix_max.z < max.z {
            self.push_base_box(
                Int3::new(ix_min.x, ix_min.y, ix_max.z + 1),
                Int3::new(ix_max.x, ix_max.y, max.z),
                orig.block.clone(),
                orig.is_terrain,
            );
        }
    }

    fn push_base_box(&mut self, min: Int3, max: Int3, block: BlockAppearance, is_terrain: bool) {
        let id = BoxId(self.next_box_id);
        self.next_box_id += 1;
        let entry = WorldBox {
            id,
            min,
            max,
            block,
            is_terrain,
        };
        self.pending_diff.record_added(entry.clone());
        self.base_boxes.push(entry);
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
        assert_eq!(state.boxes().len(), 27);
        assert_eq!(diff.added.len(), 27);
        assert!(diff.removed.is_empty());
        assert_eq!(state.modified_block_count, 0);
        assert_boxes_disjoint(&state);

        // 800*800 * (124 stone + 2 dirt) + 25 * (97*97 grass)
        let expected_vol = 800 * 800 * 126 + 25 * (97 * 97);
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
        assert!(d1.added.iter().any(|b| {
            b.block.kind == BlockKind::Unknown && b.block.block_id == "minecraft:copper_bulb"
        }));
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

    #[test]
    fn catalog_39_blocks_all_resolve_to_known_kinds() {
        let ids = [
            "minecraft:air",
            "minecraft:gold_block",
            "minecraft:iron_block",
            "minecraft:sea_lantern",
            "minecraft:glass",
            "minecraft:diamond_block",
            "minecraft:grass_block",
            "minecraft:dirt",
            "minecraft:stone",
            "minecraft:tnt",
            "minecraft:white_wool",
            "minecraft:orange_wool",
            "minecraft:magenta_wool",
            "minecraft:light_blue_wool",
            "minecraft:yellow_wool",
            "minecraft:lime_wool",
            "minecraft:pink_wool",
            "minecraft:gray_wool",
            "minecraft:light_gray_wool",
            "minecraft:cyan_wool",
            "minecraft:purple_wool",
            "minecraft:blue_wool",
            "minecraft:brown_wool",
            "minecraft:green_wool",
            "minecraft:red_wool",
            "minecraft:black_wool",
            "minecraft:tinted_glass",
            "minecraft:ice",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:slime_block",
            "minecraft:honey_block",
            "minecraft:bricks",
            "minecraft:stone_bricks",
            "minecraft:deepslate_bricks",
            "minecraft:mud_bricks",
            "minecraft:quartz_bricks",
            "minecraft:prismarine_bricks",
            "minecraft:end_stone_bricks",
        ];
        assert_eq!(ids.len(), 39);
        for id in ids {
            assert_ne!(
                BlockKind::from_block_id(id),
                BlockKind::Unknown,
                "{id} should be a known catalog block"
            );
        }
    }

    #[test]
    fn sequential_20k_set_blocks_greedy_merges_into_few_boxes() {
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let base_vol = total_volume(&state);

        // Sequentially enqueue 20,000 single-cell deltas across a 50x10x40 region.
        let mut seq = 1_i64;
        for y in 64..74 {
            for z in 100..140 {
                for x in 100..150 {
                    let delta = BlockDeltaPayload {
                        world_epoch: 1,
                        seq,
                        stream_id: "bulk".into(),
                        bounds: SyncBounds {
                            min: [x, y, z],
                            max: [x, y, z],
                        },
                        block: SyncBlock {
                            block_id: "minecraft:light_blue_wool".into(),
                            state: None,
                        },
                    };
                    state.apply_block_delta_deferred(&delta);
                    seq += 1;
                }
            }
        }

        let diff = state.flush_dirty_chunks();
        assert_eq!(state.modified_block_count, 20_000);
        assert_eq!(total_volume(&state), base_vol + 20_000);
        assert_boxes_disjoint(&state);
        assert!(
            diff.added.len() <= 24 && state.box_count() <= 64,
            "expected greedy-merged boxes to stay compact, got added={} total={}",
            diff.added.len(),
            state.box_count()
        );
    }

    #[test]
    fn nearby_luminous_points_returns_closest_sea_lanterns_only() {
        let (mut state, _) = WorldState::new_with_initial_terrain();
        let lantern = BlockAppearance::from_block_id("minecraft:sea_lantern", false, false);
        let stone = BlockAppearance::from_block_id("minecraft:stone", false, false);
        state.apply_region(
            Int3::new(100, 64, 108),
            Int3::new(100, 64, 108),
            lantern.clone(),
            true,
        );
        state.apply_region(
            Int3::new(100, 64, 102),
            Int3::new(100, 64, 102),
            lantern.clone(),
            true,
        );
        state.apply_region(
            Int3::new(100, 64, 112),
            Int3::new(100, 64, 112),
            stone,
            true,
        );
        state.apply_region(
            Int3::new(200, 64, 200),
            Int3::new(200, 64, 200),
            lantern,
            true,
        );

        let pts = state.nearby_luminous_points(Vec3f::new(100.5, 64.5, 114.5), 20.0, 4);
        assert_eq!(pts.len(), 2);
        // Closer lantern (z=108) must precede farther lantern (z=102).
        assert!(pts[0].z > pts[1].z);
    }
}
