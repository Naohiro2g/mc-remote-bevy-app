//! Minecraft 1.21.11 right-handed Y-up coordinates and Bevy Euler YXZ conversions.

use serde::{Deserialize, Serialize};

pub const MIN_X: i32 = -400;
pub const MAX_X: i32 = 399;
pub const MIN_Z: i32 = -400;
pub const MAX_Z: i32 = 399;
pub const Y_MIN: i32 = -64;
pub const Y_MAX: i32 = 319;
pub const Y_SEA: i32 = 62;
pub const Y_GROUND: i32 = 63;

pub const PLAYER_MIN_XZ: f32 = -399.7;
pub const PLAYER_MAX_XZ: f32 = 399.7;
pub const RESPAWN_VOID_Y: f32 = -100.0;

pub const PLOT_GRID_SIZE: usize = 5;
pub const PLOT_COUNT: usize = PLOT_GRID_SIZE * PLOT_GRID_SIZE;
pub const DEFAULT_INTRO_PLOT_INDEX: usize = 18;
pub const PLOT_GRASS_HALF: i32 = 48;

pub const DEFAULT_SPAWN_FEET: Vec3f = Vec3f {
    x: 100.5,
    y: 63.04,
    z: 114.5,
};
pub const EYE_HEIGHT: f32 = 1.6;
pub const DEFAULT_SPAWN_YAW_DEG: f32 = -180.0;
pub const DEFAULT_SPAWN_PITCH_DEG: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Int3 {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Int3 {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub const fn from_array(a: [i32; 3]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
        }
    }

    pub const fn to_array(self) -> [i32; 3] {
        [self.x, self.y, self.z]
    }
}

impl From<[i32; 3]> for Int3 {
    fn from(value: [i32; 3]) -> Self {
        Self::from_array(value)
    }
}

impl From<Int3> for [i32; 3] {
    fn from(value: Int3) -> Self {
        value.to_array()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3f {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3f {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
}

/// Returns the `(x, 0, z)` origin of plot `index` (`0..25`).
pub fn plot_origin(index: usize) -> Option<Int3> {
    if index >= PLOT_COUNT {
        return None;
    }
    let col = (index % PLOT_GRID_SIZE) as i32 - 2;
    let row = (index / PLOT_GRID_SIZE) as i32 - 2;
    Some(Int3::new(col * 100, 0, row * 100))
}

/// Normalizes inclusive bounds so `min <= max` on every axis.
pub fn normalize_bounds(a: Int3, b: Int3) -> (Int3, Int3) {
    (
        Int3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
        Int3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
    )
}

/// Converts inclusive Minecraft cell bounds `(min, max)` into right-handed Y-up `(center, size)`.
pub fn box_center_and_size(min: Int3, max: Int3) -> (Vec3f, Vec3f) {
    let (lo, hi) = normalize_bounds(min, max);
    let sx = (hi.x - lo.x + 1) as f32;
    let sy = (hi.y - lo.y + 1) as f32;
    let sz = (hi.z - lo.z + 1) as f32;
    let cx = (lo.x as f32 + hi.x as f32 + 1.0) * 0.5;
    let cy = (lo.y as f32 + hi.y as f32 + 1.0) * 0.5;
    let cz = (lo.z as f32 + hi.z as f32 + 1.0) * 0.5;
    (Vec3f::new(cx, cy, cz), Vec3f::new(sx, sy, sz))
}

/// Normalizes Minecraft yaw (degrees) into `[-180.0, 180.0)`.
pub fn normalize_mc_yaw(yaw_deg: f32) -> f32 {
    let mut yaw = (yaw_deg + 180.0).rem_euclid(360.0) - 180.0;
    if yaw >= 180.0 {
        yaw -= 360.0;
    }
    if yaw == -0.0 { 0.0 } else { yaw }
}

/// Converts Minecraft `(yaw_deg, pitch_deg)` to Bevy `EulerRot::YXZ` `(bevy_yaw_rad, bevy_pitch_rad)`.
///
/// Both Minecraft and Bevy use right-handed Y-up (`+X` east, `+Y` up, `-Z` north, `+Z` south),
/// so no axis reflection is applied.
pub fn mc_yaw_pitch_to_bevy_yxz(mc_yaw_deg: f32, mc_pitch_deg: f32) -> (f32, f32) {
    let bevy_yaw = -(mc_yaw_deg + 180.0).to_radians();
    let bevy_pitch = -mc_pitch_deg.to_radians();
    (bevy_yaw, bevy_pitch)
}

/// Converts Bevy `EulerRot::YXZ` `(bevy_yaw_rad, bevy_pitch_rad)` back to Minecraft `(yaw_deg, pitch_deg)`.
pub fn bevy_yxz_to_mc_yaw_pitch(bevy_yaw_rad: f32, bevy_pitch_rad: f32) -> (f32, f32) {
    let mc_yaw = normalize_mc_yaw(-bevy_yaw_rad.to_degrees() - 180.0);
    let mut mc_pitch = (-bevy_pitch_rad.to_degrees()).clamp(-90.0, 90.0);
    if mc_pitch == -0.0 {
        mc_pitch = 0.0;
    }
    (mc_yaw, mc_pitch)
}

/// Returns the Minecraft forward unit vector `(-sin(ψ)cos(θ), -sin(θ), cos(ψ)cos(θ))`.
pub fn mc_direction_unit(mc_yaw_deg: f32, mc_pitch_deg: f32) -> Vec3f {
    let psi = mc_yaw_deg.to_radians();
    let theta = mc_pitch_deg.to_radians();
    let cos_theta = theta.cos();
    Vec3f::new(-psi.sin() * cos_theta, -theta.sin(), psi.cos() * cos_theta)
}

/// Returns the forward unit vector (`-Z` rotated by `R_y(bevy_yaw) * R_x(bevy_pitch)`).
pub fn bevy_forward_from_yxz(bevy_yaw_rad: f32, bevy_pitch_rad: f32) -> Vec3f {
    let cos_pitch = bevy_pitch_rad.cos();
    Vec3f::new(
        -bevy_yaw_rad.sin() * cos_pitch,
        bevy_pitch_rad.sin(),
        -bevy_yaw_rad.cos() * cos_pitch,
    )
}

/// Floors a continuous world position to its enclosing Minecraft block cell.
pub fn floor_cell(pos: Vec3f) -> Int3 {
    Int3::new(
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    )
}

/// Returns the coordinate relative to `origin`.
pub fn relative_cell(cell: Int3, origin: Int3) -> Int3 {
    Int3::new(cell.x - origin.x, cell.y - origin.y, cell.z - origin.z)
}

/// Returns compass azimuth in `[0, 360)` where North (`-Z`) = 0°, East (`+X`) = 90°, South (`+Z`) = 180°, West (`-X`) = 270°.
pub fn compass_azimuth_deg(mc_yaw_deg: f32) -> f32 {
    let az = (mc_yaw_deg + 180.0).rem_euclid(360.0);
    if az >= 360.0 || az == -0.0 { 0.0 } else { az }
}

/// Maps compass azimuth degrees (`[0, 360)`) to an 8-direction index (`0..8`, starting at North clockwise).
pub fn compass_dir_index(azimuth_deg: f32) -> usize {
    (((azimuth_deg + 22.5) / 45.0).floor() as i32).rem_euclid(8) as usize
}

pub fn compass_label_ja(index: usize) -> &'static str {
    const LABELS: [&str; 8] = ["北", "北東", "東", "南東", "南", "南西", "西", "北西"];
    LABELS[index % 8]
}

pub fn compass_label_en(index: usize) -> &'static str {
    const LABELS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    LABELS[index % 8]
}

/// Returns horizontal `(forward, right)` unit vectors on the XZ plane for `mc_yaw_deg`.
pub fn mc_horizontal_basis(mc_yaw_deg: f32) -> (Vec3f, Vec3f) {
    let psi = mc_yaw_deg.to_radians();
    let forward = Vec3f::new(-psi.sin(), 0.0, psi.cos());
    let right = Vec3f::new(-psi.cos(), 0.0, -psi.sin());
    (forward, right)
}

/// Computes `(mc_yaw_deg, mc_pitch_deg)` looking from `eye` toward `target`.
pub fn look_at_mc_yaw_pitch(eye: Vec3f, target: Vec3f) -> (f32, f32) {
    let dx = target.x - eye.x;
    let dy = target.y - eye.y;
    let dz = target.z - eye.z;
    let mc_yaw = if dx * dx + dz * dz > 1e-6 {
        normalize_mc_yaw((-dx).atan2(dz).to_degrees())
    } else {
        DEFAULT_SPAWN_YAW_DEG
    };
    let flat_dist = (dx * dx + dz * dz).sqrt().max(0.1);
    let mut mc_pitch = (-dy.atan2(flat_dist).to_degrees()).clamp(-85.0, 85.0);
    if mc_pitch == -0.0 {
        mc_pitch = 0.0;
    }
    (mc_yaw, mc_pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_vec_near(a: Vec3f, b: Vec3f, eps: f32, context: &str) {
        assert!(
            (a.x - b.x).abs() <= eps && (a.y - b.y).abs() <= eps && (a.z - b.z).abs() <= eps,
            "{context}: expected ({:.6}, {:.6}, {:.6}), got ({:.6}, {:.6}, {:.6})",
            b.x,
            b.y,
            b.z,
            a.x,
            a.y,
            a.z
        );
    }

    fn all_directions_match(to_bevy: fn(f32, f32) -> (f32, f32)) -> Result<(), String> {
        let eps = 1e-5;
        let pitches = [
            -90.0, -75.0, -60.0, -45.0, -30.0, -15.0, -8.0, 0.0, 8.0, 15.0, 30.0, 45.0, 60.0, 75.0,
            90.0,
        ];
        for yaw_step in -12..=12 {
            let mc_yaw = yaw_step as f32 * 15.0;
            for &mc_pitch in &pitches {
                let expected = mc_direction_unit(mc_yaw, mc_pitch);
                let (byaw, bpitch) = to_bevy(mc_yaw, mc_pitch);
                let actual = bevy_forward_from_yxz(byaw, bpitch);
                if (actual.x - expected.x).abs() > eps
                    || (actual.y - expected.y).abs() > eps
                    || (actual.z - expected.z).abs() > eps
                {
                    return Err(format!(
                        "mismatch at yaw={mc_yaw}, pitch={mc_pitch}: expected={expected:?}, actual={actual:?}"
                    ));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn cardinal_and_vertical_directions_match_minecraft() {
        // North (-Z): yaw = -180, pitch = 0
        let (by, bp) = mc_yaw_pitch_to_bevy_yxz(-180.0, 0.0);
        assert_vec_near(
            bevy_forward_from_yxz(by, bp),
            Vec3f::new(0.0, 0.0, -1.0),
            1e-6,
            "north",
        );

        // East (+X): yaw = -90, pitch = 0
        let (by, bp) = mc_yaw_pitch_to_bevy_yxz(-90.0, 0.0);
        assert_vec_near(
            bevy_forward_from_yxz(by, bp),
            Vec3f::new(1.0, 0.0, 0.0),
            1e-6,
            "east",
        );

        // South (+Z): yaw = 0, pitch = 0
        let (by, bp) = mc_yaw_pitch_to_bevy_yxz(0.0, 0.0);
        assert_vec_near(
            bevy_forward_from_yxz(by, bp),
            Vec3f::new(0.0, 0.0, 1.0),
            1e-6,
            "south",
        );

        // West (-X): yaw = 90, pitch = 0
        let (by, bp) = mc_yaw_pitch_to_bevy_yxz(90.0, 0.0);
        assert_vec_near(
            bevy_forward_from_yxz(by, bp),
            Vec3f::new(-1.0, 0.0, 0.0),
            1e-6,
            "west",
        );

        // Down (-Y): pitch = +90
        let (by, bp) = mc_yaw_pitch_to_bevy_yxz(-180.0, 90.0);
        assert_vec_near(
            bevy_forward_from_yxz(by, bp),
            Vec3f::new(0.0, -1.0, 0.0),
            1e-6,
            "down",
        );

        // Up (+Y): pitch = -90
        let (by, bp) = mc_yaw_pitch_to_bevy_yxz(-180.0, -90.0);
        assert_vec_near(
            bevy_forward_from_yxz(by, bp),
            Vec3f::new(0.0, 1.0, 0.0),
            1e-6,
            "up",
        );
    }

    #[test]
    fn all_orientations_match_and_roundtrip() {
        all_directions_match(mc_yaw_pitch_to_bevy_yxz).expect("all orientations should match");

        for yaw_step in -12..12 {
            let mc_yaw = yaw_step as f32 * 15.0;
            for pitch_step in -5..=5 {
                let mc_pitch = pitch_step as f32 * 15.0;
                let (by, bp) = mc_yaw_pitch_to_bevy_yxz(mc_yaw, mc_pitch);
                let (rt_yaw, rt_pitch) = bevy_yxz_to_mc_yaw_pitch(by, bp);
                assert!(
                    (rt_yaw - normalize_mc_yaw(mc_yaw)).abs() < 1e-4,
                    "yaw roundtrip failed for {mc_yaw}: got {rt_yaw}"
                );
                assert!(
                    (rt_pitch - mc_pitch).abs() < 1e-4,
                    "pitch roundtrip failed for {mc_pitch}: got {rt_pitch}"
                );
            }
        }
    }

    #[test]
    fn sign_flip_is_caught_by_orientation_check() {
        fn flipped_yaw(mc_yaw_deg: f32, mc_pitch_deg: f32) -> (f32, f32) {
            let (by, bp) = mc_yaw_pitch_to_bevy_yxz(mc_yaw_deg, mc_pitch_deg);
            (-by, bp)
        }
        fn flipped_pitch(mc_yaw_deg: f32, mc_pitch_deg: f32) -> (f32, f32) {
            let (by, bp) = mc_yaw_pitch_to_bevy_yxz(mc_yaw_deg, mc_pitch_deg);
            (by, -bp)
        }
        fn missing_180(mc_yaw_deg: f32, mc_pitch_deg: f32) -> (f32, f32) {
            (-mc_yaw_deg.to_radians(), -mc_pitch_deg.to_radians())
        }

        assert!(all_directions_match(flipped_yaw).is_err());
        assert!(all_directions_match(flipped_pitch).is_err());
        assert!(all_directions_match(missing_180).is_err());
    }

    #[test]
    fn plot_origins_and_box_center_size_match_spec() {
        assert_eq!(plot_origin(0), Some(Int3::new(-200, 0, -200)));
        assert_eq!(plot_origin(12), Some(Int3::new(0, 0, 0)));
        assert_eq!(plot_origin(18), Some(Int3::new(100, 0, 100)));
        assert_eq!(plot_origin(24), Some(Int3::new(200, 0, 200)));
        assert_eq!(plot_origin(25), None);

        let (center, size) = box_center_and_size(Int3::new(100, 62, 100), Int3::new(100, 62, 100));
        assert_eq!(center, Vec3f::new(100.5, 62.5, 100.5));
        assert_eq!(size, Vec3f::new(1.0, 1.0, 1.0));

        let (center, size) = box_center_and_size(Int3::new(102, 65, 104), Int3::new(100, 63, 100));
        assert_eq!(center, Vec3f::new(101.5, 64.5, 102.5));
        assert_eq!(size, Vec3f::new(3.0, 3.0, 5.0));
    }

    #[test]
    fn compass_basis_and_look_at_align_with_minecraft() {
        assert_eq!(compass_dir_index(compass_azimuth_deg(-180.0)), 0);
        assert_eq!(compass_label_ja(0), "北");
        assert_eq!(compass_dir_index(compass_azimuth_deg(-90.0)), 2);
        assert_eq!(compass_label_ja(2), "東");
        assert_eq!(compass_dir_index(compass_azimuth_deg(0.0)), 4);
        assert_eq!(compass_label_ja(4), "南");
        assert_eq!(compass_dir_index(compass_azimuth_deg(90.0)), 6);
        assert_eq!(compass_label_ja(6), "西");

        // North: forward = -Z, right = +X
        let (fwd, right) = mc_horizontal_basis(-180.0);
        assert_vec_near(fwd, Vec3f::new(0.0, 0.0, -1.0), 1e-6, "north fwd");
        assert_vec_near(right, Vec3f::new(1.0, 0.0, 0.0), 1e-6, "north right");

        // East: forward = +X, right = +Z
        let (fwd_e, right_e) = mc_horizontal_basis(-90.0);
        assert_vec_near(fwd_e, Vec3f::new(1.0, 0.0, 0.0), 1e-6, "east fwd");
        assert_vec_near(right_e, Vec3f::new(0.0, 0.0, 1.0), 1e-6, "east right");

        // look_at north and slightly down
        let (yaw, pitch) =
            look_at_mc_yaw_pitch(Vec3f::new(0.0, 10.0, 10.0), Vec3f::new(0.0, 0.0, 0.0));
        assert!((yaw - (-180.0)).abs() < 1e-4);
        assert!((pitch - 45.0).abs() < 1e-4);
    }
}
