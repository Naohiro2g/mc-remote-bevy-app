//! Minecraft-compatible personal day/night cycle (`0..24000` ticks) and sky lighting model.

use std::f32::consts::TAU;

use crate::coords::Vec3f;

pub const TICKS_PER_DAY: f32 = 24_000.0;
pub const DEFAULT_TICKS_PER_SEC: f32 = 20.0;
pub const DEFAULT_START_TICK: f32 = 1_000.0;
/// Maximum solar/lunar culmination altitude above the southern horizon in degrees.
pub const CULMINATION_ALTITUDE_DEG: f32 = 55.0;
/// Interval in ticks (20 ticks = 1.0 second) at which directional shadow geometry steps during playback.
pub const SHADOW_STEP_TICKS: f32 = 20.0;

pub const TICK_MORNING: f32 = 1_000.0;
pub const TICK_NOON: f32 = 6_000.0;
pub const TICK_SUNSET: f32 = 12_000.0;
pub const TICK_NIGHT: f32 = 18_000.0;

pub const DEFAULT_FOG_START: f32 = 160.0;
pub const DEFAULT_FOG_END: f32 = 300.0;
pub const MIN_FOG_START: f32 = 20.0;
pub const MAX_FOG_START: f32 = 600.0;
pub const MIN_FOG_END: f32 = 40.0;
pub const MAX_FOG_END: f32 = 800.0;
pub const MIN_FOG_SPAN: f32 = 20.0;

/// Linear distance-fog parameters for the viewer camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogConfig {
    pub enabled: bool,
    pub start: f32,
    pub end: f32,
}

impl Default for FogConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl FogConfig {
    pub fn new() -> Self {
        Self {
            enabled: true,
            start: DEFAULT_FOG_START,
            end: DEFAULT_FOG_END,
        }
    }

    pub fn with_distances(enabled: bool, start: f32, end: f32) -> Self {
        let clamped_start = if start.is_finite() {
            start.clamp(MIN_FOG_START, MAX_FOG_START)
        } else {
            DEFAULT_FOG_START
        };
        let mut clamped_end = if end.is_finite() {
            end.clamp(MIN_FOG_END, MAX_FOG_END)
        } else {
            DEFAULT_FOG_END
        };
        if clamped_end < clamped_start + MIN_FOG_SPAN {
            clamped_end = (clamped_start + MIN_FOG_SPAN).min(MAX_FOG_END);
        }
        let clamped_start = if clamped_start > clamped_end - MIN_FOG_SPAN {
            (clamped_end - MIN_FOG_SPAN).max(MIN_FOG_START)
        } else {
            clamped_start
        };
        Self {
            enabled,
            start: clamped_start,
            end: clamped_end,
        }
    }

    pub fn set_range(&mut self, start: f32, end: f32) {
        let clamped = Self::with_distances(self.enabled, start, end);
        self.start = clamped.start;
        self.end = clamped.end;
    }

    pub fn toggle_enabled(&mut self) {
        self.enabled = !self.enabled;
    }

    pub fn reset_defaults(&mut self) {
        *self = Self::new();
    }

    pub fn start_u32(&self) -> u32 {
        self.start.round() as u32
    }

    pub fn end_u32(&self) -> u32 {
        self.end.round() as u32
    }
}

/// Wraps any tick value cleanly into `[0.0, 24000.0)`.
pub fn wrap_tick(tick: f32) -> f32 {
    if !tick.is_finite() {
        return DEFAULT_START_TICK;
    }
    tick.rem_euclid(TICKS_PER_DAY)
}

/// Snaps `tick` down to whole 1-second (`20` tick) steps while time progression is running
/// so directional shadow-map texels do not crawl continuously every frame.
pub fn quantize_shadow_tick(tick: f32, is_running: bool) -> f32 {
    let wrapped = wrap_tick(tick);
    if is_running {
        (wrapped / SHADOW_STEP_TICKS).floor() * SHADOW_STEP_TICKS
    } else {
        wrapped
    }
}

/// Converts a Minecraft day tick (`0 = 06:00`, `6000 = 12:00`, `18000 = 00:00`) to `(hour, minute)`.
pub fn tick_to_clock_hm(tick: f32) -> (u8, u8) {
    let wrapped = wrap_tick(tick);
    let total_minutes = ((wrapped / TICKS_PER_DAY) * 1440.0 + 360.0)
        .rem_euclid(1440.0)
        .floor() as u32;
    ((total_minutes / 60) as u8, (total_minutes % 60) as u8)
}

/// Local personal time-of-day state (progresses at 20 ticks/sec by default).
#[derive(Clone, Debug, PartialEq)]
pub struct DayTimeState {
    pub tick: f32,
    pub is_running: bool,
    pub ticks_per_sec: f32,
}

impl Default for DayTimeState {
    fn default() -> Self {
        Self::new()
    }
}

impl DayTimeState {
    pub fn new() -> Self {
        Self {
            tick: DEFAULT_START_TICK,
            is_running: true,
            ticks_per_sec: DEFAULT_TICKS_PER_SEC,
        }
    }

    pub fn step(&mut self, dt_secs: f32) {
        if self.is_running && dt_secs.is_finite() && dt_secs > 0.0 {
            self.tick = wrap_tick(self.tick + dt_secs.min(0.5) * self.ticks_per_sec);
        }
    }

    /// Sets the current tick without changing whether progression is running.
    pub fn set_tick(&mut self, tick: f32) {
        self.tick = wrap_tick(tick);
    }

    pub fn toggle_running(&mut self) {
        self.is_running = !self.is_running;
    }

    pub fn tick_u32(&self) -> u32 {
        (wrap_tick(self.tick).floor() as u32) % 24_000
    }

    pub fn clock_hm(&self) -> (u8, u8) {
        tick_to_clock_hm(self.tick)
    }

    pub fn sample(&self) -> SkySample {
        sample_sky(self.tick)
    }
}

/// Evaluated sky, sun/moon orientation, directional/ambient light, and night-glow factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkySample {
    /// Unit vector pointing from the world toward the sun (`+X` East at tick 0, `+Y` at 6000, `-X` West at 12000).
    pub sun_dir: Vec3f,
    /// Unit vector pointing from the world toward the moon (`-sun_dir`).
    pub moon_dir: Vec3f,
    /// Unit vector pointing toward the active primary directional light (sun by day, moon by night).
    pub light_dir: Vec3f,
    /// `0.0` in full daytime, `1.0` in full night.
    pub night_factor: f32,
    pub sky_rgb: [f32; 3],
    pub light_rgb: [f32; 3],
    pub light_illuminance: f32,
    pub ambient_rgb: [f32; 3],
    pub ambient_brightness: f32,
    /// Emissive intensity multiplier for luminous blocks such as `minecraft:sea_lantern`.
    pub emissive_boost: f32,
}

pub fn sample_sky(tick: f32) -> SkySample {
    let t = wrap_tick(tick);
    // Angle: 0 rad = sunrise East (+X), PI/2 = noon zenith (+Y), PI = sunset West (-X), 3PI/2 = midnight (-Y).
    let angle = (t / TICKS_PER_DAY) * TAU;
    let raw_x = angle.cos();
    let raw_y = angle.sin();
    // Orbital plane tilted around X axis so sunrise (t=0) is pure East (+1, 0, 0), sunset (t=12000) is pure West (-1, 0, 0),
    // and noon culmination (t=6000) reaches CULMINATION_ALTITUDE_DEG (55 deg) in the southern sky (+Y, +Z).
    let elev_rad = CULMINATION_ALTITUDE_DEG.to_radians();
    let sun_dir = normalize3(Vec3f::new(
        raw_x,
        raw_y * elev_rad.sin(),
        raw_y * elev_rad.cos(),
    ));
    let moon_dir = Vec3f::new(-sun_dir.x, -sun_dir.y, -sun_dir.z);

    // Horizon transitions: sun_y in [-0.22, 0.24] smoothly shifts day <-> twilight <-> night.
    let sun_y = sun_dir.y;
    let day_factor = smoothstep(-0.08, 0.24, sun_y);
    let night_factor = 1.0 - smoothstep(-0.22, 0.08, sun_y);
    // Dusk/dawn twilight band peaks right when the sun crosses the horizon.
    let twilight = (1.0 - (sun_y.abs() / 0.28).clamp(0.0, 1.0)).powf(1.3);

    let day_sky = [0.54, 0.76, 0.97];
    let dusk_sky = [0.88, 0.49, 0.30];
    let night_sky = [0.03, 0.05, 0.12];
    let sky_base = lerp_rgb(night_sky, day_sky, day_factor);
    let sky_rgb = lerp_rgb(sky_base, dusk_sky, twilight * 0.78);

    let day_light_rgb = [1.0, 0.98, 0.94];
    let dusk_light_rgb = [1.0, 0.64, 0.36];
    let moon_light_rgb = [0.58, 0.72, 0.98];
    let light_rgb = if sun_y >= -0.02 {
        lerp_rgb(day_light_rgb, dusk_light_rgb, twilight * 0.85)
    } else {
        lerp_rgb(
            dusk_light_rgb,
            moon_light_rgb,
            smoothstep(-0.02, -0.18, sun_y),
        )
    };

    let active_body = if sun_y >= -0.02 { sun_dir } else { moon_dir };
    // Keep shadow-casting directional light above a grazing angle to avoid horizon shadow acne.
    let light_dir = normalize3(Vec3f::new(
        active_body.x,
        active_body.y.max(0.24),
        active_body.z,
    ));

    let light_illuminance = lerp(1_250.0, 10_200.0, day_factor) + twilight * 1_200.0;

    let day_ambient = [0.96, 0.98, 1.0];
    let dusk_ambient = [0.92, 0.68, 0.56];
    let night_ambient = [0.42, 0.52, 0.78];
    let ambient_rgb = lerp_rgb(
        lerp_rgb(night_ambient, day_ambient, day_factor),
        dusk_ambient,
        twilight * 0.6,
    );
    let ambient_brightness = lerp(95.0, 540.0, day_factor) + twilight * 45.0;

    let emissive_boost = lerp(0.18, 2.40, night_factor);

    SkySample {
        sun_dir,
        moon_dir,
        light_dir,
        night_factor,
        sky_rgb,
        light_rgb,
        light_illuminance,
        ambient_rgb,
        ambient_brightness,
        emissive_boost,
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn normalize3(v: Vec3f) -> Vec3f {
    let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if len < 1e-6 {
        Vec3f::new(0.0, 1.0, 0.0)
    } else {
        Vec3f::new(v.x / len, v.y / len, v.z / len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_tick_and_clock_match_minecraft_spec() {
        assert_eq!(tick_to_clock_hm(0.0), (6, 0));
        assert_eq!(tick_to_clock_hm(1_000.0), (7, 0));
        assert_eq!(tick_to_clock_hm(6_000.0), (12, 0));
        assert_eq!(tick_to_clock_hm(12_000.0), (18, 0));
        assert_eq!(tick_to_clock_hm(18_000.0), (0, 0));
        assert_eq!(tick_to_clock_hm(23_000.0), (5, 0));
        assert!((wrap_tick(25_000.0) - 1_000.0).abs() < 1e-4);
        assert!((wrap_tick(-1_000.0) - 23_000.0).abs() < 1e-4);
    }

    #[test]
    fn sun_rises_east_peaks_noon_sets_west_and_moon_opposes() {
        let sunrise = sample_sky(0.0);
        assert!(sunrise.sun_dir.x > 0.99);
        assert!(sunrise.sun_dir.y.abs() < 1e-5);

        let elev_rad = CULMINATION_ALTITUDE_DEG.to_radians();
        let noon = sample_sky(TICK_NOON);
        assert!((noon.sun_dir.y - elev_rad.sin()).abs() < 1e-4);
        assert!((noon.sun_dir.z - elev_rad.cos()).abs() < 1e-4);
        assert!(noon.sun_dir.x.abs() < 1e-5);
        assert!((noon.sun_dir.y.atan2(noon.sun_dir.z).to_degrees() - 55.0).abs() < 0.05);
        assert!(noon.moon_dir.y < -0.8);

        let sunset = sample_sky(12_000.0);
        assert!(sunset.sun_dir.x < -0.99);
        assert!(sunset.sun_dir.y.abs() < 1e-5);

        let midnight = sample_sky(TICK_NIGHT);
        assert!((midnight.moon_dir.y - elev_rad.sin()).abs() < 1e-4);
        assert!((midnight.moon_dir.z - elev_rad.cos()).abs() < 1e-4);
        assert!((midnight.moon_dir.y.atan2(midnight.moon_dir.z).to_degrees() - 55.0).abs() < 0.05);
        assert!(midnight.sun_dir.y < -0.8);
    }

    #[test]
    fn night_factor_and_lighting_vary_smoothly() {
        let noon = sample_sky(TICK_NOON);
        let sunset = sample_sky(TICK_SUNSET);
        let midnight = sample_sky(TICK_NIGHT);

        assert!(noon.night_factor < 1e-4);
        assert!(midnight.night_factor > 0.99);
        assert!(noon.light_illuminance > midnight.light_illuminance * 5.0);
        assert!(noon.ambient_brightness > midnight.ambient_brightness * 3.0);
        assert!(midnight.emissive_boost > noon.emissive_boost * 5.0);
        // Sunset sky carries noticeably more red warmth than midnight sky.
        assert!(sunset.sky_rgb[0] > midnight.sky_rgb[0] + 0.3);
    }

    #[test]
    fn default_state_runs_forward_and_set_tick_preserves_running_flag() {
        let mut time = DayTimeState::new();
        assert!(time.is_running);
        assert_eq!(time.tick_u32(), 1_000);

        time.step(0.5);
        assert_eq!(time.tick_u32(), 1_010);

        time.set_tick(TICK_NIGHT);
        assert!(time.is_running);
        assert_eq!(time.tick_u32(), 18_000);

        time.toggle_running();
        assert!(!time.is_running);
        time.step(0.5);
        assert_eq!(time.tick_u32(), 18_000);
    }

    #[test]
    fn quantize_shadow_tick_steps_every_20_ticks_when_running() {
        assert!((quantize_shadow_tick(1_019.9, true) - 1_000.0).abs() < 1e-4);
        assert!((quantize_shadow_tick(1_020.0, true) - 1_020.0).abs() < 1e-4);
        assert!((quantize_shadow_tick(1_013.5, false) - 1_013.5).abs() < 1e-4);
    }

    #[test]
    fn fog_config_clamps_bounds_and_enforces_min_span() {
        let def = FogConfig::new();
        assert!(def.enabled);
        assert_eq!(def.start_u32(), 160);
        assert_eq!(def.end_u32(), 300);

        let clamped = FogConfig::with_distances(true, 5.0, 1200.0);
        assert_eq!(clamped.start_u32(), MIN_FOG_START as u32);
        assert_eq!(clamped.end_u32(), MAX_FOG_END as u32);

        let overlap = FogConfig::with_distances(true, 260.0, 200.0);
        assert_eq!(overlap.start_u32(), 260);
        assert_eq!(overlap.end_u32(), 280);
        assert!(overlap.end - overlap.start >= MIN_FOG_SPAN);

        let mut fog = FogConfig::with_distances(false, f32::NAN, f32::INFINITY);
        assert!(!fog.enabled);
        assert_eq!(fog.start_u32(), DEFAULT_FOG_START as u32);
        assert_eq!(fog.end_u32(), DEFAULT_FOG_END as u32);

        fog.set_range(120.0, 240.0);
        assert!(!fog.enabled);
        assert_eq!(fog.start_u32(), 120);
        assert_eq!(fog.end_u32(), 240);

        fog.toggle_enabled();
        assert!(fog.enabled);
        fog.reset_defaults();
        assert_eq!(fog, FogConfig::new());
    }
}
