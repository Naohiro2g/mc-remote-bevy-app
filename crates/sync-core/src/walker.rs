//! First-person walker physics, flight toggle, plot warps, and out-of-bounds reset.

use crate::coords::{
    DEFAULT_SPAWN_FEET, DEFAULT_SPAWN_PITCH_DEG, DEFAULT_SPAWN_YAW_DEG, EYE_HEIGHT, Int3,
    PLAYER_MAX_XZ, PLAYER_MIN_XZ, RESPAWN_VOID_Y, Vec3f, look_at_mc_yaw_pitch, mc_horizontal_basis,
    normalize_mc_yaw, plot_origin,
};
use crate::world::WorldState;

pub const DOUBLE_TAP_THRESHOLD_SECS: f64 = 0.35;
pub const WALK_SPEED: f32 = 6.0;
pub const FLY_HORIZONTAL_SPEED: f32 = 8.5;
pub const FLY_VERTICAL_SPEED: f32 = 7.5;
pub const FAST_WALK_MULTIPLIER: f32 = 2.0;
pub const FAST_FLY_HORIZONTAL_MULTIPLIER: f32 = 2.2;
pub const FAST_FLY_VERTICAL_MULTIPLIER: f32 = 2.0;
pub const JUMP_SPEED: f32 = 6.2;
pub const GRAVITY: f32 = -9.81;
pub const PLAYER_RADIUS: f32 = 0.28;
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const MAX_TARGET_DISTANCE: f32 = 16.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct WalkerInput {
    pub forward: f32,
    pub right: f32,
    pub jump_held: bool,
    pub jump_just_pressed: bool,
    pub descend_held: bool,
    pub descend_just_pressed: bool,
}

#[derive(Clone, Debug)]
pub struct WalkerState {
    pub feet: Vec3f,
    pub mc_yaw: f32,
    pub mc_pitch: f32,
    pub vertical_speed: f32,
    pub is_grounded: bool,
    pub is_flying: bool,
    pub is_fast_speed: bool,
    last_space_down_secs: f64,
    last_shift_down_secs: f64,
}

impl Default for WalkerState {
    fn default() -> Self {
        Self::new()
    }
}

impl WalkerState {
    pub fn new() -> Self {
        Self {
            feet: DEFAULT_SPAWN_FEET,
            mc_yaw: DEFAULT_SPAWN_YAW_DEG,
            mc_pitch: DEFAULT_SPAWN_PITCH_DEG,
            vertical_speed: 0.0,
            is_grounded: false,
            is_flying: false,
            is_fast_speed: false,
            last_space_down_secs: -10.0,
            last_shift_down_secs: -10.0,
        }
    }

    pub fn eye_position(&self) -> Vec3f {
        Vec3f::new(self.feet.x, self.feet.y + EYE_HEIGHT, self.feet.z)
    }

    /// Applies pointer delta (`dx > 0` turns right, `dy > 0` pitches down).
    pub fn apply_mouse_delta(&mut self, dx: f32, dy: f32, sensitivity_deg_per_px: f32) {
        if dx != 0.0 {
            self.mc_yaw = normalize_mc_yaw(self.mc_yaw + dx * sensitivity_deg_per_px);
        }
        if dy != 0.0 {
            self.mc_pitch = (self.mc_pitch + dy * sensitivity_deg_per_px).clamp(-90.0, 90.0);
        }
    }

    pub fn reset_pose(&mut self) {
        self.feet = DEFAULT_SPAWN_FEET;
        self.mc_yaw = DEFAULT_SPAWN_YAW_DEG;
        self.mc_pitch = DEFAULT_SPAWN_PITCH_DEG;
        self.vertical_speed = 0.0;
        self.is_grounded = false;
        self.is_flying = false;
    }

    pub fn apply_remote_pose(
        &mut self,
        has_pos: bool,
        pos: Option<[f64; 3]>,
        has_rotation: bool,
        yaw: Option<f64>,
        pitch: Option<f64>,
    ) {
        if has_pos && let Some(p) = pos {
            self.feet = Vec3f::new(p[0] as f32, p[1] as f32, p[2] as f32);
            self.vertical_speed = 0.0;
            self.is_grounded = false;
        }
        if has_rotation {
            if let Some(y) = yaw {
                self.mc_yaw = normalize_mc_yaw(y as f32);
            }
            if let Some(p) = pitch {
                self.mc_pitch = (p as f32).clamp(-90.0, 90.0);
            }
        }
    }

    pub fn warp_to_plot(&mut self, plot_index: usize) {
        let Some(origin) = plot_origin(plot_index) else {
            return;
        };
        let target_feet = Vec3f::new(origin.x as f32 + 5.5, 96.0, origin.z as f32 + 40.5);
        let look_target = Vec3f::new(origin.x as f32 + 0.5, 96.0, origin.z as f32 + 0.5);
        self.is_flying = true;
        self.warp_to(target_feet, look_target);
    }

    pub fn warp_near_cell(&mut self, cell: Int3) {
        let min_warp = PLAYER_MIN_XZ + 1.0;
        let max_warp = PLAYER_MAX_XZ - 1.0;
        let target_feet = Vec3f::new(
            (cell.x as f32 + 0.5).clamp(min_warp, max_warp),
            63.04_f32.max(cell.y as f32 + 1.04),
            (cell.z as f32 + 8.5).clamp(min_warp, max_warp),
        );
        let look_target = Vec3f::new(
            cell.x as f32 + 0.5,
            cell.y as f32 + 0.5,
            cell.z as f32 + 0.5,
        );
        self.warp_to(target_feet, look_target);
    }

    fn warp_to(&mut self, target_feet: Vec3f, look_target: Vec3f) {
        self.feet = target_feet;
        self.vertical_speed = 0.0;
        self.is_grounded = false;
        let eye = self.eye_position();
        let (yaw, pitch) = look_at_mc_yaw_pitch(eye, look_target);
        self.mc_yaw = yaw;
        self.mc_pitch = pitch;
    }

    pub fn step(&mut self, world: &WorldState, input: WalkerInput, dt: f32, now_secs: f64) {
        let dt = dt.clamp(0.0, 0.05);

        if input.jump_just_pressed {
            if !self.is_flying && now_secs - self.last_space_down_secs <= DOUBLE_TAP_THRESHOLD_SECS
            {
                self.is_flying = true;
                self.vertical_speed = 0.0;
                self.last_space_down_secs = -10.0;
                self.last_shift_down_secs = -10.0;
            } else {
                self.last_space_down_secs = now_secs;
            }
        }

        if input.descend_just_pressed {
            if self.is_flying && now_secs - self.last_shift_down_secs <= DOUBLE_TAP_THRESHOLD_SECS {
                self.is_flying = false;
                self.vertical_speed = 0.0;
                self.last_shift_down_secs = -10.0;
                self.last_space_down_secs = -10.0;
            } else {
                self.last_shift_down_secs = now_secs;
            }
        }

        let (fwd, right) = mc_horizontal_basis(self.mc_yaw);
        let mut h_x = fwd.x * input.forward + right.x * input.right;
        let mut h_z = fwd.z * input.forward + right.z * input.right;
        let h_len = (h_x * h_x + h_z * h_z).sqrt();
        if h_len > 1.0 {
            h_x /= h_len;
            h_z /= h_len;
        }

        let horiz_speed = if self.is_flying {
            FLY_HORIZONTAL_SPEED
                * if self.is_fast_speed {
                    FAST_FLY_HORIZONTAL_MULTIPLIER
                } else {
                    1.0
                }
        } else {
            WALK_SPEED
                * if self.is_fast_speed {
                    FAST_WALK_MULTIPLIER
                } else {
                    1.0
                }
        };

        if self.is_flying {
            let mut v_dir = 0.0_f32;
            if input.jump_held && self.feet.y < 340.0 {
                v_dir += 1.0;
            }
            if input.descend_held {
                v_dir -= 1.0;
            }
            let vert_speed = FLY_VERTICAL_SPEED
                * if self.is_fast_speed {
                    FAST_FLY_VERTICAL_MULTIPLIER
                } else {
                    1.0
                };
            self.vertical_speed = v_dir * vert_speed;
        } else {
            if self.is_grounded && self.vertical_speed < 0.0 {
                self.vertical_speed = -2.0;
                if input.jump_just_pressed {
                    self.vertical_speed = JUMP_SPEED;
                    self.is_grounded = false;
                }
            }
            self.vertical_speed += GRAVITY * dt;
        }

        let delta = Vec3f::new(
            h_x * horiz_speed * dt,
            self.vertical_speed * dt,
            h_z * horiz_speed * dt,
        );
        if !(self.is_flying && delta.x == 0.0 && delta.y == 0.0 && delta.z == 0.0) {
            let (next_feet, grounded) =
                world.resolve_axis_move(self.feet, delta, PLAYER_RADIUS, PLAYER_HEIGHT);
            self.feet = next_feet;
            self.is_grounded = grounded;
            if grounded && self.vertical_speed < 0.0 {
                self.vertical_speed = 0.0;
            }
        }

        self.feet.x = self.feet.x.clamp(PLAYER_MIN_XZ, PLAYER_MAX_XZ);
        self.feet.z = self.feet.z.clamp(PLAYER_MIN_XZ, PLAYER_MAX_XZ);

        if self.feet.y <= RESPAWN_VOID_Y {
            self.reset_pose();
        }
    }
}

pub const POSE_SEND_INTERVAL_SECS: f64 = 0.05;

/// Tracks `poseSeq` acknowledgements and 20 Hz throttled `playerPose` reporting.
#[derive(Clone, Debug, Default)]
pub struct PoseSyncTracker {
    pub last_acked_pose_seq: i64,
    has_sent_since_connect: bool,
    last_sent_pos: Option<Vec3f>,
    last_sent_yaw: f32,
    last_sent_pitch: f32,
    next_send_at_secs: f64,
    force_send_immediate: bool,
}

impl PoseSyncTracker {
    pub fn on_connected(&mut self) {
        self.last_acked_pose_seq = 0;
        self.has_sent_since_connect = false;
        self.last_sent_pos = None;
        self.next_send_at_secs = 0.0;
        self.force_send_immediate = false;
    }

    pub fn on_remote_pose(&mut self, pose_seq: i64) {
        self.last_acked_pose_seq = pose_seq;
        self.force_send_immediate = true;
    }

    pub fn should_send(&self, pos: Vec3f, mc_yaw: f32, mc_pitch: f32, now_secs: f64) -> bool {
        if self.force_send_immediate {
            return true;
        }
        if now_secs < self.next_send_at_secs {
            return false;
        }
        if !self.has_sent_since_connect {
            return true;
        }
        let Some(prev) = self.last_sent_pos else {
            return true;
        };
        let dx = pos.x - prev.x;
        let dy = pos.y - prev.y;
        let dz = pos.z - prev.z;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        dist_sq > 1e-6
            || angle_delta_deg(mc_yaw, self.last_sent_yaw).abs() > 0.01
            || (mc_pitch - self.last_sent_pitch).abs() > 0.01
    }

    pub fn mark_sent(&mut self, pos: Vec3f, mc_yaw: f32, mc_pitch: f32, now_secs: f64) {
        self.has_sent_since_connect = true;
        self.last_sent_pos = Some(pos);
        self.last_sent_yaw = mc_yaw;
        self.last_sent_pitch = mc_pitch;
        self.force_send_immediate = false;
        self.next_send_at_secs = now_secs + POSE_SEND_INTERVAL_SECS;
    }
}

fn angle_delta_deg(a: f32, b: f32) -> f32 {
    normalize_mc_yaw(a - b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BlockAppearance;

    #[test]
    fn lands_on_grass_and_blocks_against_walls() {
        let (mut world, _) = WorldState::new_with_initial_terrain();
        let mut walker = WalkerState::new();

        // Settle onto grass at y=63.0
        for i in 0..10 {
            walker.step(&world, WalkerInput::default(), 0.02, i as f64 * 0.02);
        }
        assert!(walker.is_grounded);
        assert!((walker.feet.y - 63.0).abs() < 1e-4);

        // Build a wall north of the walker at z=112
        let stone = BlockAppearance::from_block_id("minecraft:stone", false, false);
        world.apply_region(Int3::new(98, 63, 112), Int3::new(102, 66, 112), stone, true);

        let walk_north = WalkerInput {
            forward: 1.0,
            ..Default::default()
        };
        for i in 10..60 {
            walker.step(&world, walk_north, 0.02, i as f64 * 0.02);
        }
        assert!(
            walker.feet.z >= 113.28 - 1e-3,
            "walker penetrated wall: z={}",
            walker.feet.z
        );
    }

    #[test]
    fn double_tap_space_flies_and_double_tap_shift_exits_flight() {
        let (world, _) = WorldState::new_with_initial_terrain();
        let mut walker = WalkerState::new();

        // First tap
        walker.step(
            &world,
            WalkerInput {
                jump_just_pressed: true,
                jump_held: true,
                ..Default::default()
            },
            0.016,
            1.0,
        );
        assert!(!walker.is_flying);

        // Second tap within 0.35s enters flight
        walker.step(
            &world,
            WalkerInput {
                jump_just_pressed: true,
                jump_held: true,
                ..Default::default()
            },
            0.016,
            1.2,
        );
        assert!(walker.is_flying);
        assert!(walker.feet.y > 63.04);

        // Double tap shift exits flight
        walker.step(
            &world,
            WalkerInput {
                descend_just_pressed: true,
                descend_held: true,
                ..Default::default()
            },
            0.016,
            2.0,
        );
        walker.step(
            &world,
            WalkerInput {
                descend_just_pressed: true,
                descend_held: true,
                ..Default::default()
            },
            0.016,
            2.15,
        );
        assert!(!walker.is_flying);
    }

    #[test]
    fn warp_out_of_bounds_resets_and_mouse_delta_rotates() {
        let (world, _) = WorldState::new_with_initial_terrain();
        let mut walker = WalkerState::new();
        walker.apply_mouse_delta(100.0, 20.0, 0.2);
        assert!((walker.mc_yaw - (-160.0)).abs() < 1e-4);
        assert!((walker.mc_pitch - 12.0).abs() < 1e-4);

        walker.warp_to_plot(12);
        assert!(walker.is_flying);
        assert!((walker.feet.x - 5.5).abs() < 1e-4);

        // Perimeter wall clamps XZ without resetting pose.
        walker.feet.x = 500.0;
        walker.step(&world, WalkerInput::default(), 0.016, 5.0);
        assert!((walker.feet.x - PLAYER_MAX_XZ).abs() < 1e-4);
        assert!(walker.is_flying);

        // Void fall (feet.y <= RESPAWN_VOID_Y) resets pose.
        walker.feet.y = RESPAWN_VOID_Y;
        walker.step(&world, WalkerInput::default(), 0.016, 5.1);
        assert_eq!(walker.feet, DEFAULT_SPAWN_FEET);
        assert!(!walker.is_flying);
    }

    #[test]
    fn remote_pose_and_throttle_tracker_prevent_rewind() {
        let mut walker = WalkerState::new();
        let mut tracker = PoseSyncTracker::default();
        tracker.on_connected();

        assert!(tracker.should_send(walker.feet, walker.mc_yaw, walker.mc_pitch, 0.0));
        tracker.mark_sent(walker.feet, walker.mc_yaw, walker.mc_pitch, 0.0);

        // Unchanged pose within/after interval is skipped
        assert!(!tracker.should_send(walker.feet, walker.mc_yaw, walker.mc_pitch, 0.02));
        assert!(!tracker.should_send(walker.feet, walker.mc_yaw, walker.mc_pitch, 0.10));

        // Moved after interval sends
        let moved = Vec3f::new(101.0, 63.04, 114.5);
        assert!(!tracker.should_send(moved, walker.mc_yaw, walker.mc_pitch, 0.02));
        assert!(tracker.should_send(moved, walker.mc_yaw, walker.mc_pitch, 0.06));
        tracker.mark_sent(moved, walker.mc_yaw, walker.mc_pitch, 0.06);

        // Remote teleport updates poseSeq and forces immediate ack report
        walker.apply_remote_pose(
            true,
            Some([110.5, 72.0, 95.5]),
            true,
            Some(-90.0),
            Some(0.0),
        );
        tracker.on_remote_pose(42);
        assert_eq!(walker.feet, Vec3f::new(110.5, 72.0, 95.5));
        assert!((walker.mc_yaw - (-90.0)).abs() < 1e-4);
        assert_eq!(tracker.last_acked_pose_seq, 42);
        assert!(tracker.should_send(walker.feet, walker.mc_yaw, walker.mc_pitch, 0.065));
    }
}
