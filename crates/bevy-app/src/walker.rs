//! Bevy first-person walker, Pointer Lock handling, raycast target, and target outline gizmo.

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use bevy::window::CursorGrabMode;
use bevy::window::{CursorOptions, PrimaryWindow};
use sync_core::coords::{EYE_HEIGHT, mc_direction_unit, mc_yaw_pitch_to_bevy_yxz};
use sync_core::walker::{DOUBLE_TAP_THRESHOLD_SECS, MAX_TARGET_DISTANCE, WalkerInput, WalkerState};
use sync_core::world::RaycastHit;

use crate::hud_bridge::is_web_pointer_locked;
use crate::scene::WorldRenderState;

const MOUSE_SENSITIVITY_DEG_PER_PX: f32 = 0.16;

#[derive(Component)]
pub struct MainCamera;

#[derive(Resource)]
pub struct PlayerWalker {
    pub state: WalkerState,
    pub hud_target_mode: bool,
    pub last_q_down_secs: f64,
    pub target_hit: Option<RaycastHit>,
    pub pointer_locked: bool,
}

impl Default for PlayerWalker {
    fn default() -> Self {
        Self {
            state: WalkerState::new(),
            hud_target_mode: false,
            last_q_down_secs: -10.0,
            target_hit: None,
            pointer_locked: false,
        }
    }
}

impl PlayerWalker {
    pub fn sync_camera_transform(&self, transform: &mut Transform) {
        let eye = self.state.eye_position();
        let (bevy_yaw, bevy_pitch) =
            mc_yaw_pitch_to_bevy_yxz(self.state.mc_yaw, self.state.mc_pitch);
        transform.translation = Vec3::new(eye.x, eye.y, eye.z);
        transform.rotation = Quat::from_euler(EulerRot::YXZ, bevy_yaw, bevy_pitch, 0.0);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn walker_input_and_move_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    render_state: Res<WorldRenderState>,
    mut walker: ResMut<PlayerWalker>,
    mut cursor_query: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut camera_query: Query<&mut Transform, With<MainCamera>>,
) {
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs();

    #[cfg(target_arch = "wasm32")]
    {
        let _ = (&mouse_buttons, &mut cursor_query);
        walker.pointer_locked = is_web_pointer_locked();
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = is_web_pointer_locked();
        if let Ok(mut cursor) = cursor_query.single_mut() {
            if keys.just_pressed(KeyCode::Escape) && walker.pointer_locked {
                cursor.grab_mode = CursorGrabMode::None;
                cursor.visible = true;
                walker.pointer_locked = false;
            } else if mouse_buttons.just_pressed(MouseButton::Left) && !walker.pointer_locked {
                cursor.grab_mode = CursorGrabMode::Locked;
                cursor.visible = false;
                walker.pointer_locked = true;
            }
        }
    }

    if walker.pointer_locked {
        let delta = mouse_motion.delta;
        walker
            .state
            .apply_mouse_delta(delta.x, delta.y, MOUSE_SENSITIVITY_DEG_PER_PX);
    }

    if keys.just_pressed(KeyCode::KeyR) {
        walker.state.reset_pose();
    }

    if keys.just_pressed(KeyCode::KeyQ) {
        if now - walker.last_q_down_secs <= DOUBLE_TAP_THRESHOLD_SECS {
            walker.hud_target_mode = !walker.hud_target_mode;
            walker.last_q_down_secs = -10.0;
        } else {
            walker.last_q_down_secs = now;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        const PLOT_KEYS: [KeyCode; 9] = [
            KeyCode::Digit0,
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
        ];
        for (idx, key) in PLOT_KEYS.into_iter().enumerate() {
            if keys.just_pressed(key) {
                walker.state.warp_to_plot(idx);
            }
        }
        if keys.just_pressed(KeyCode::KeyL) {
            if let Some(cell) = render_state.world.last_placed_cell {
                walker.state.warp_near_cell(cell);
            } else {
                walker.state.warp_to_plot(8);
            }
        }
        if keys.just_pressed(KeyCode::KeyV) {
            walker.state.is_fast_speed = !walker.state.is_fast_speed;
        }
    }

    let mut forward = 0.0_f32;
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        forward += 1.0;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        forward -= 1.0;
    }
    let mut right = 0.0_f32;
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        right += 1.0;
    }
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        right -= 1.0;
    }

    let input = WalkerInput {
        forward,
        right,
        jump_held: keys.pressed(KeyCode::Space),
        jump_just_pressed: keys.just_pressed(KeyCode::Space),
        descend_held: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        descend_just_pressed: keys.just_pressed(KeyCode::ShiftLeft)
            || keys.just_pressed(KeyCode::ShiftRight),
    };

    walker.state.step(&render_state.world, input, dt, now);

    let eye = walker.state.eye_position();
    let dir = mc_direction_unit(walker.state.mc_yaw, walker.state.mc_pitch);
    walker.target_hit = render_state
        .world
        .raycast_solid(eye, dir, MAX_TARGET_DISTANCE);

    if let Ok(mut cam_transform) = camera_query.single_mut() {
        walker.sync_camera_transform(&mut cam_transform);
    }
}

pub fn draw_target_outline_system(walker: Res<PlayerWalker>, mut gizmos: Gizmos) {
    let Some(hit) = walker.target_hit else {
        return;
    };
    let eye = walker.state.eye_position();
    let _ = EYE_HEIGHT;
    let cx = hit.cell.x as f32 + 0.5;
    let cz = hit.cell.z as f32 + 0.5;
    let center_y = hit.cell.y as f32 + if hit.is_grass { 0.505 } else { 0.5 };
    let dist = ((eye.x - cx).powi(2) + (eye.y - center_y).powi(2) + (eye.z - cz).powi(2)).sqrt();
    let pad = (dist * 0.0014).clamp(0.004, 0.025);

    let sx = 1.0 + pad * 2.0;
    let sy = if hit.is_grass { 1.01 } else { 1.0 } + pad * 2.0;
    let sz = 1.0 + pad * 2.0;

    gizmos.cube(
        Transform::from_xyz(cx, center_y, cz).with_scale(Vec3::new(sx, sy, sz)),
        Color::srgba(0.02, 0.03, 0.05, 0.85),
    );
}
