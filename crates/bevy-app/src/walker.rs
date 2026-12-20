//! Bevy first-person walker, Pointer Lock handling, raycast target, chat input lock, and pose sync.

#[cfg(not(target_arch = "wasm32"))]
use bevy::input::ButtonState;
#[cfg(not(target_arch = "wasm32"))]
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use bevy::window::CursorGrabMode;
use bevy::window::{CursorOptions, PrimaryWindow};
use sync_core::coords::{EYE_HEIGHT, mc_direction_unit, mc_yaw_pitch_to_bevy_yxz};
#[cfg(not(target_arch = "wasm32"))]
use sync_core::protocol::MAX_CHAT_CHARS;
use sync_core::walker::{
    DOUBLE_TAP_THRESHOLD_SECS, MAX_TARGET_DISTANCE, PoseSyncTracker, WalkerInput, WalkerState,
};
use sync_core::world::RaycastHit;

use crate::hud_bridge::{consume_virtual_input, is_web_chat_focused, is_web_pointer_locked};
use crate::scene::{ChatState, DayNightState, WorldRenderState};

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
    pub is_typing_chat: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub native_chat_input: String,
    pub pose_sync: PoseSyncTracker,
}

impl Default for PlayerWalker {
    fn default() -> Self {
        Self {
            state: WalkerState::new(),
            hud_target_mode: false,
            last_q_down_secs: -10.0,
            target_hit: None,
            pointer_locked: false,
            is_typing_chat: false,
            #[cfg(not(target_arch = "wasm32"))]
            native_chat_input: String::new(),
            pose_sync: PoseSyncTracker::default(),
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
    #[cfg(not(target_arch = "wasm32"))] mut key_events: MessageReader<KeyboardInput>,
    render_state: Res<WorldRenderState>,
    mut chat_state: ResMut<ChatState>,
    mut day_night: ResMut<DayNightState>,
    mut walker: ResMut<PlayerWalker>,
    mut cursor_query: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut camera_query: Query<&mut Transform, With<MainCamera>>,
) {
    let now = time.elapsed_secs_f64();
    let dt = time.delta_secs();
    let virt = consume_virtual_input();

    #[cfg(target_arch = "wasm32")]
    {
        let _ = (
            &mouse_buttons,
            &mut cursor_query,
            &mut chat_state,
            &mut day_night,
        );
        walker.pointer_locked = is_web_pointer_locked();
        walker.is_typing_chat = is_web_chat_focused();
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (is_web_pointer_locked(), is_web_chat_focused());
        handle_native_chat_typing(&mut key_events, &mut walker, &mut chat_state);
        if let Ok(mut cursor) = cursor_query.single_mut() {
            if walker.is_typing_chat {
                if walker.pointer_locked {
                    cursor.grab_mode = CursorGrabMode::None;
                    cursor.visible = true;
                    walker.pointer_locked = false;
                }
            } else if keys.just_pressed(KeyCode::Escape) && walker.pointer_locked {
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

    if walker.is_typing_chat {
        // Keep gravity active while typing chat; suppress movement and look controls.
        walker
            .state
            .step(&render_state.world, WalkerInput::default(), dt, now);
    } else {
        if walker.pointer_locked {
            let delta = mouse_motion.delta;
            walker
                .state
                .apply_mouse_delta(delta.x, delta.y, MOUSE_SENSITIVITY_DEG_PER_PX);
        }
        if virt.look_dx.abs() > 1e-4 || virt.look_dy.abs() > 1e-4 {
            walker.state.apply_mouse_delta(
                virt.look_dx,
                virt.look_dy,
                MOUSE_SENSITIVITY_DEG_PER_PX,
            );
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
                    walker
                        .state
                        .warp_to_plot(sync_core::coords::DEFAULT_INTRO_PLOT_INDEX);
                }
            }
            if keys.just_pressed(KeyCode::KeyV) {
                walker.state.is_fast_speed = !walker.state.is_fast_speed;
            }
            if keys.just_pressed(KeyCode::KeyP) {
                day_night.state.toggle_running();
                day_night.force_shadow_sync = true;
            }
            if keys.just_pressed(KeyCode::BracketLeft) {
                let next = day_night.state.tick - 1_000.0;
                day_night.state.set_tick(next);
                day_night.force_shadow_sync = true;
            }
            if keys.just_pressed(KeyCode::BracketRight) {
                let next = day_night.state.tick + 1_000.0;
                day_night.state.set_tick(next);
                day_night.force_shadow_sync = true;
            }
        }

        let mut forward = 0.0_f32;
        if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
            forward += 1.0;
        }
        if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
            forward -= 1.0;
        }
        forward = (forward + virt.forward).clamp(-1.0, 1.0);

        let mut right = 0.0_f32;
        if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
            right += 1.0;
        }
        if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
            right -= 1.0;
        }
        right = (right + virt.right).clamp(-1.0, 1.0);

        let input = WalkerInput {
            forward,
            right,
            jump_held: keys.pressed(KeyCode::Space) || virt.jump_held,
            jump_just_pressed: keys.just_pressed(KeyCode::Space) || virt.jump_just_pressed,
            descend_held: keys.pressed(KeyCode::ShiftLeft)
                || keys.pressed(KeyCode::ShiftRight)
                || virt.descend_held,
            descend_just_pressed: keys.just_pressed(KeyCode::ShiftLeft)
                || keys.just_pressed(KeyCode::ShiftRight)
                || virt.descend_just_pressed,
        };

        walker.state.step(&render_state.world, input, dt, now);
    }

    let eye = walker.state.eye_position();
    let dir = mc_direction_unit(walker.state.mc_yaw, walker.state.mc_pitch);
    walker.target_hit = render_state
        .world
        .raycast_solid(eye, dir, MAX_TARGET_DISTANCE);

    if let Ok(mut cam_transform) = camera_query.single_mut() {
        walker.sync_camera_transform(&mut cam_transform);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn handle_native_chat_typing(
    key_events: &mut MessageReader<KeyboardInput>,
    walker: &mut PlayerWalker,
    chat_state: &mut ChatState,
) {
    for ev in key_events.read() {
        if ev.state != ButtonState::Pressed {
            continue;
        }

        if !walker.is_typing_chat {
            if ev.key_code == KeyCode::KeyT {
                walker.is_typing_chat = true;
                continue;
            }
            if ev.key_code == KeyCode::Slash {
                walker.is_typing_chat = true;
                if walker.native_chat_input.is_empty() {
                    walker.native_chat_input.push('/');
                }
                continue;
            }
            continue;
        }

        match ev.key_code {
            KeyCode::Escape => {
                walker.is_typing_chat = false;
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                let submitted = std::mem::take(&mut walker.native_chat_input);
                if !submitted.trim().is_empty() {
                    chat_state.pending_native_submits.push(submitted);
                }
                walker.is_typing_chat = false;
            }
            KeyCode::Backspace => {
                walker.native_chat_input.pop();
            }
            _ => {
                if let Some(text) = &ev.text {
                    for ch in text.chars() {
                        if !ch.is_control()
                            && walker.native_chat_input.chars().count() < MAX_CHAT_CHARS
                        {
                            walker.native_chat_input.push(ch);
                        }
                    }
                }
            }
        }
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
