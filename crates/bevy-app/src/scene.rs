//! Scene setup, `/ws/sync` world/chat/pairing/pose synchronization, placement highlight, and HUD sync.

use std::collections::{HashMap, VecDeque};

use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster, ShadowFilteringMethod};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use sync_core::coords::{
    Int3, PLOT_COUNT, box_center_and_size, compass_azimuth_deg, compass_dir_index, floor_cell,
    normalize_bounds, plot_origin, relative_cell,
};
use sync_core::protocol::{
    ClientMessage, ServerMessage, parse_server_message, sanitize_chat_message,
};
use sync_core::sky::{DayTimeState, FogConfig};
use sync_core::world::{BlockKind, BoxId, WorldBox, WorldDiff, WorldState};

use crate::config::AppConfig;
use crate::hud_bridge::{
    ChatEntry, HudAction, HudViewModel, PerfViewModel, drain_hud_actions, push_hud_state,
    push_perf_stats,
};
use crate::mesh::{BoxMeshCache, build_repeated_cuboid_mesh};
use crate::palette::BlockPalette;
use crate::transport::{SyncTransport, TransportEvent, TransportStatus};
use crate::walker::{MainCamera, PlayerWalker};

const HIGHLIGHT_DURATION_SECS: f32 = 0.5;
const MAX_CHAT_LOG_LINES: usize = 80;
const DEFAULT_DISPLAY_ORIGIN: Int3 = Int3::new(100, 0, 100);
const CELESTIAL_SKY_DISTANCE: f32 = 420.0;
const NIGHT_GLOW_LIGHT_COUNT: usize = 6;
const NIGHT_GLOW_LIGHT_RADIUS: f32 = 26.0;

#[derive(Resource)]
pub struct DayNightState {
    pub state: DayTimeState,
    pub last_applied_night: f32,
    pub last_shadow_tick: f32,
    pub force_shadow_sync: bool,
}

impl Default for DayNightState {
    fn default() -> Self {
        Self {
            state: DayTimeState::new(),
            last_applied_night: -1.0,
            last_shadow_tick: -1.0,
            force_shadow_sync: true,
        }
    }
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct ShadowState {
    pub enabled: bool,
}

impl Default for ShadowState {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct FogState {
    pub config: FogConfig,
}

fn build_distance_fog(fog: FogConfig, sky_rgb: [f32; 3]) -> DistanceFog {
    if fog.enabled {
        DistanceFog {
            color: Color::srgb(sky_rgb[0], sky_rgb[1], sky_rgb[2]),
            directional_light_color: Color::NONE,
            falloff: FogFalloff::Linear {
                start: fog.start,
                end: fog.end,
            },
            ..default()
        }
    } else {
        DistanceFog {
            color: Color::srgba(sky_rgb[0], sky_rgb[1], sky_rgb[2], 0.0),
            directional_light_color: Color::NONE,
            falloff: FogFalloff::Linear {
                start: 100_000.0,
                end: 100_001.0,
            },
            ..default()
        }
    }
}

#[derive(Component)]
pub struct PrimaryCelestialLight;

#[derive(Component)]
pub struct SunDisc;

#[derive(Component)]
pub struct MoonDisc;

#[derive(Component)]
pub struct NightGlowLight {
    pub slot: usize,
}

#[derive(Resource)]
pub struct WorldRenderState {
    pub world: WorldState,
    pub entities: HashMap<BoxId, Entity>,
    pub has_online_snapshot: bool,
}

#[derive(Resource)]
pub struct ChatState {
    pub entries: VecDeque<ChatEntry>,
    pub pending_native_submits: Vec<String>,
    pub has_logged_disconnect: bool,
}

impl Default for ChatState {
    fn default() -> Self {
        let mut entries = VecDeque::with_capacity(MAX_CHAT_LOG_LINES);
        entries.push_back(ChatEntry::Welcome);
        Self {
            entries,
            pending_native_submits: Vec::new(),
            has_logged_disconnect: false,
        }
    }
}

impl ChatState {
    pub fn push_entry(&mut self, entry: ChatEntry) {
        self.entries.push_back(entry);
        while self.entries.len() > MAX_CHAT_LOG_LINES {
            self.entries.pop_front();
        }
    }
}

#[derive(Component)]
pub struct PlacementHighlight;

#[derive(Resource)]
pub struct HighlightState {
    pub enabled: bool,
    pub remaining_secs: f32,
    pub entity: Entity,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Component)]
pub struct StatusHudText;

#[derive(Resource, Default)]
pub struct HudCache {
    last: Option<HudViewModel>,
    #[cfg(not(target_arch = "wasm32"))]
    last_native_typing: bool,
    #[cfg(not(target_arch = "wasm32"))]
    last_native_input: String,
}

#[derive(Resource, Default)]
pub struct PerfTracker {
    pub elapsed_secs: f32,
    pub frames: u32,
    pub fps: f32,
    pub frame_ms: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn setup_scene(
    mut commands: Commands,
    config: Res<AppConfig>,
    day_night: Res<DayNightState>,
    shadow_state: Res<ShadowState>,
    fog_state: Res<FogState>,
    walker: Res<PlayerWalker>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let palette = BlockPalette::build(&mut images, &mut materials);
    let mut mesh_cache = BoxMeshCache::default();

    // Camera uses Bevy default FOV; positioned at plot 18 south side looking north (-Z).
    let mut cam_transform = Transform::default();
    walker.sync_camera_transform(&mut cam_transform);
    let initial_sky = day_night.state.sample();
    commands.spawn((
        Camera3d::default(),
        cam_transform,
        build_distance_fog(fog_state.config, initial_sky.sky_rgb),
        ShadowFilteringMethod::Gaussian,
        MainCamera,
    ));

    #[cfg(target_arch = "wasm32")]
    let cascade_config = CascadeShadowConfigBuilder {
        num_cascades: 1,
        maximum_distance: 200.0,
        ..default()
    }
    .build();
    #[cfg(not(target_arch = "wasm32"))]
    let cascade_config = CascadeShadowConfigBuilder {
        first_cascade_far_bound: 20.0,
        maximum_distance: 200.0,
        ..default()
    }
    .build();

    // Directional sun/moon light updated at 1s shadow steps during DayNightState playback.
    commands.spawn((
        DirectionalLight {
            illuminance: 10_200.0,
            shadow_maps_enabled: shadow_state.enabled,
            shadow_depth_bias: 0.03,
            shadow_normal_bias: 1.8,
            ..default()
        },
        cascade_config,
        Transform::from_xyz(100.0, 160.0, 100.0).looking_at(Vec3::ZERO, Vec3::Y),
        PrimaryCelestialLight,
    ));

    // Minecraft-inspired square sun & moon billboards anchored around the camera.
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(42.0, 42.0, 2.0))),
        MeshMaterial3d(palette.sun.clone()),
        Transform::default(),
        Visibility::Visible,
        NotShadowCaster,
        SunDisc,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(34.0, 34.0, 2.0))),
        MeshMaterial3d(palette.moon.clone()),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        MoonDisc,
    ));

    // Bounded pool of unshadowed PointLights attached to nearby luminous blocks at night.
    for slot in 0..NIGHT_GLOW_LIGHT_COUNT {
        commands.spawn((
            PointLight {
                color: Color::srgb(0.76, 0.96, 0.92),
                intensity: 0.0,
                range: 20.0,
                radius: 0.4,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
            NightGlowLight { slot },
        ));
    }

    spawn_plot_guides(&mut commands, &mut meshes, &palette);

    let highlight_entity = commands
        .spawn((
            Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
            MeshMaterial3d(palette.highlight.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
            PlacementHighlight,
        ))
        .id();

    let (world, initial_diff) = WorldState::new_with_initial_terrain();
    let mut render_state = WorldRenderState {
        world,
        entities: HashMap::new(),
        has_online_snapshot: false,
    };
    apply_world_diff(
        &mut commands,
        &mut render_state.entities,
        &initial_diff,
        &mut mesh_cache,
        &mut meshes,
        &palette,
    );

    #[cfg(not(target_arch = "wasm32"))]
    {
        commands.spawn((
            Text::new(format!(
                "mc-remote-bevy-app | Connecting... | ws: {}",
                config.base_ws_url
            )),
            TextFont {
                font_size: bevy::text::FontSize::Px(14.0),
                ..default()
            },
            TextColor(Color::WHITE),
            BackgroundColor(Color::srgba(0.05, 0.08, 0.12, 0.72)),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                left: Val::Px(10.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                ..default()
            },
            StatusHudText,
        ));
    }
    let _ = &config;

    commands.insert_resource(HighlightState {
        enabled: true,
        remaining_secs: 0.0,
        entity: highlight_entity,
    });
    commands.insert_resource(palette);
    commands.insert_resource(mesh_cache);
    commands.insert_resource(render_state);
    commands.init_resource::<ChatState>();
    commands.init_resource::<HudCache>();
}

#[allow(clippy::too_many_arguments)]
pub fn sync_world_system(
    mut commands: Commands,
    time: Res<Time>,
    config: Res<AppConfig>,
    keys: Res<ButtonInput<KeyCode>>,
    mut transport: NonSendMut<SyncTransport>,
    mut render_state: ResMut<WorldRenderState>,
    mut chat_state: ResMut<ChatState>,
    mut day_night: ResMut<DayNightState>,
    mut shadow_state: ResMut<ShadowState>,
    mut fog_state: ResMut<FogState>,
    mut walker: ResMut<PlayerWalker>,
    mut highlight: ResMut<HighlightState>,
    mut highlight_query: Query<(&mut Transform, &mut Visibility), With<PlacementHighlight>>,
    mut mesh_cache: ResMut<BoxMeshCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    palette: Res<BlockPalette>,
) {
    let mut pending_chunk_flush = false;
    for ev in transport.poll_events(time.elapsed_secs_f64()) {
        match ev {
            TransportEvent::Opened => {
                info!("Connected to /ws/sync: {}", config.base_ws_url);
                walker.pose_sync.on_connected();
                chat_state.has_logged_disconnect = false;
            }
            TransportEvent::Closed(reason) => {
                warn!("/ws/sync disconnected: {reason}");
                if !chat_state.has_logged_disconnect {
                    chat_state.has_logged_disconnect = true;
                    chat_state.push_entry(ChatEntry::SyncConnectFailed {
                        url: config.base_ws_url.clone(),
                        reason: reason.trim().to_owned(),
                    });
                }
            }
            TransportEvent::Message(raw) => match parse_server_message(&raw) {
                Ok(ServerMessage::Snapshot(snapshot)) => {
                    render_state.has_online_snapshot = true;
                    pending_chunk_flush = false;
                    let region_count = snapshot.regions.len();
                    let diff = render_state.world.apply_snapshot(&snapshot);
                    apply_world_diff(
                        &mut commands,
                        &mut render_state.entities,
                        &diff,
                        &mut mesh_cache,
                        &mut meshes,
                        &palette,
                    );
                    chat_state.push_entry(ChatEntry::WorldResynced { region_count });
                }
                Ok(ServerMessage::BlockDelta(delta)) => {
                    render_state.world.apply_block_delta_deferred(&delta);
                    pending_chunk_flush = true;
                    if highlight.enabled && delta.block.block_id != "minecraft:air" {
                        let (min, max) = normalize_bounds(
                            Int3::from_array(delta.bounds.min),
                            Int3::from_array(delta.bounds.max),
                        );
                        let (center, size) = box_center_and_size(min, max);
                        if let Ok((mut tf, mut vis)) = highlight_query.get_mut(highlight.entity) {
                            tf.translation = Vec3::new(center.x, center.y, center.z);
                            tf.scale = Vec3::new(size.x + 0.06, size.y + 0.06, size.z + 0.06);
                            *vis = Visibility::Visible;
                            highlight.remaining_secs = HIGHLIGHT_DURATION_SECS;
                        }
                    }
                }
                Ok(ServerMessage::Chat(chat)) => {
                    let tag = if chat.stream_id.is_empty() {
                        "chat".to_owned()
                    } else {
                        chat.stream_id
                    };
                    chat_state.push_entry(ChatEntry::Chat {
                        tag,
                        message: chat.message,
                    });
                }
                Ok(ServerMessage::StreamUpdated(updated)) => {
                    let prev_origin = render_state.world.active_stream.as_ref().map(|s| s.origin);
                    let prev_stream = render_state
                        .world
                        .active_stream
                        .as_ref()
                        .map(|s| s.stream_id.clone());
                    let next_origin = updated.active_stream.as_ref().map(|s| s.origin);
                    let next_stream = updated.active_stream.as_ref().map(|s| s.stream_id.clone());
                    render_state
                        .world
                        .apply_stream_updated(updated.active_stream);
                    if let Some(origin) = next_origin
                        && (prev_origin != Some(origin) || prev_stream != next_stream)
                    {
                        chat_state.push_entry(ChatEntry::OriginSynced {
                            x: origin[0],
                            y: origin[1],
                            z: origin[2],
                        });
                    }
                }
                Ok(ServerMessage::PairResult(res)) => {
                    if res.approved {
                        render_state
                            .world
                            .apply_stream_updated(res.active_stream.clone());
                        chat_state.push_entry(ChatEntry::PairApproved {
                            pair_code: res.pair_code,
                        });
                    } else {
                        chat_state.push_entry(ChatEntry::PairFailed {
                            reason: res.reason,
                            remaining_attempts: res.remaining_attempts,
                        });
                    }
                }
                Ok(ServerMessage::PlayerPose(pose)) => {
                    walker.pose_sync.on_remote_pose(pose.pose_seq);
                    walker.state.apply_remote_pose(
                        pose.has_pos,
                        pose.pos,
                        pose.has_rotation,
                        pose.yaw,
                        pose.pitch,
                    );
                }
                Ok(ServerMessage::Unknown(_)) => {}
                Err(err) => {
                    warn!("Ignoring malformed /ws/sync JSON: {err}");
                }
            },
        }
    }

    if pending_chunk_flush {
        let diff = render_state.world.flush_dirty_chunks();
        apply_world_diff(
            &mut commands,
            &mut render_state.entities,
            &diff,
            &mut mesh_cache,
            &mut meshes,
            &palette,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    if !walker.is_typing_chat {
        if keys.just_pressed(KeyCode::KeyH) {
            toggle_highlight(&mut highlight, &mut highlight_query);
        }
        if keys.just_pressed(KeyCode::KeyG) {
            shadow_state.enabled = !shadow_state.enabled;
            if shadow_state.enabled {
                day_night.force_shadow_sync = true;
            }
        }
        if keys.just_pressed(KeyCode::KeyF) {
            fog_state.config.toggle_enabled();
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = &keys;

    let native_submits = std::mem::take(&mut chat_state.pending_native_submits);
    for msg in native_submits {
        submit_chat_or_pair(&msg, &config, &mut transport, &mut chat_state);
    }

    for action in drain_hud_actions() {
        match action {
            HudAction::ToggleTargetMode => {
                walker.hud_target_mode = !walker.hud_target_mode;
            }
            HudAction::ToggleSpeed => {
                walker.state.is_fast_speed = !walker.state.is_fast_speed;
            }
            HudAction::ToggleHighlight => {
                toggle_highlight(&mut highlight, &mut highlight_query);
            }
            HudAction::ToggleFlight => {
                walker.state.is_flying = !walker.state.is_flying;
                walker.state.vertical_speed = 0.0;
            }
            HudAction::ToggleTimeRunning => {
                day_night.state.toggle_running();
                day_night.force_shadow_sync = true;
            }
            HudAction::SetTimeTick { tick } => {
                day_night.state.set_tick(tick);
                day_night.force_shadow_sync = true;
            }
            HudAction::ToggleShadows => {
                shadow_state.enabled = !shadow_state.enabled;
                if shadow_state.enabled {
                    day_night.force_shadow_sync = true;
                }
            }
            HudAction::ToggleFog => {
                fog_state.config.toggle_enabled();
            }
            HudAction::SetFogRange { start, end } => {
                fog_state.config.set_range(start, end);
            }
            HudAction::ResetFog => {
                fog_state.config.reset_defaults();
            }
            HudAction::WarpPlot { index } => {
                walker.state.warp_to_plot(index);
            }
            HudAction::WarpLastBlock => {
                if let Some(cell) = render_state.world.last_placed_cell {
                    walker.state.warp_near_cell(cell);
                } else {
                    walker
                        .state
                        .warp_to_plot(sync_core::coords::DEFAULT_INTRO_PLOT_INDEX);
                }
            }
            HudAction::ResetPose => {
                walker.state.reset_pose();
            }
            HudAction::Resync => {
                if let Ok(json) = serde_json::to_string(&ClientMessage::Resync {
                    viewer_id: &config.viewer_id,
                }) {
                    let _ = transport.send_text(&json);
                }
            }
            HudAction::SubmitChat { message } => {
                submit_chat_or_pair(&message, &config, &mut transport, &mut chat_state);
            }
        }
    }
}

fn submit_chat_or_pair(
    raw: &str,
    config: &AppConfig,
    transport: &mut SyncTransport,
    chat_state: &mut ChatState,
) {
    let Some(text) = sanitize_chat_message(raw) else {
        return;
    };
    if transport.status() == TransportStatus::Online {
        if let Ok(json) = serde_json::to_string(&ClientMessage::Chat {
            viewer_id: &config.viewer_id,
            message: &text,
        }) {
            let _ = transport.send_text(&json);
        }
    } else {
        chat_state.push_entry(ChatEntry::LocalChat {
            message: text.clone(),
        });
        if text.to_ascii_lowercase().starts_with("/mcremote pair") {
            chat_state.push_entry(ChatEntry::PairRequiresOnline);
        }
    }
}

pub fn sync_player_pose_system(
    time: Res<Time>,
    config: Res<AppConfig>,
    mut transport: NonSendMut<SyncTransport>,
    mut walker: ResMut<PlayerWalker>,
) {
    if transport.status() != TransportStatus::Online {
        return;
    }
    let now = time.elapsed_secs_f64();
    let feet = walker.state.feet;
    let yaw = walker.state.mc_yaw;
    let pitch = walker.state.mc_pitch;

    if !walker.pose_sync.should_send(feet, yaw, pitch, now) {
        return;
    }

    let msg = ClientMessage::PlayerPose {
        viewer_id: &config.viewer_id,
        pose_seq: walker.pose_sync.last_acked_pose_seq,
        pos: [f64::from(feet.x), f64::from(feet.y), f64::from(feet.z)],
        yaw: f64::from(yaw),
        pitch: f64::from(pitch),
    };
    if let Ok(json) = serde_json::to_string(&msg)
        && transport.send_text(&json)
    {
        walker.pose_sync.mark_sent(feet, yaw, pitch, now);
    }
}

fn toggle_highlight(
    highlight: &mut HighlightState,
    highlight_query: &mut Query<(&mut Transform, &mut Visibility), With<PlacementHighlight>>,
) {
    highlight.enabled = !highlight.enabled;
    if !highlight.enabled {
        highlight.remaining_secs = 0.0;
        if let Ok((_tf, mut vis)) = highlight_query.get_mut(highlight.entity) {
            *vis = Visibility::Hidden;
        }
    }
}

pub fn update_highlight_system(
    time: Res<Time>,
    mut highlight: ResMut<HighlightState>,
    mut highlight_query: Query<&mut Visibility, With<PlacementHighlight>>,
) {
    if highlight.remaining_secs <= 0.0 {
        return;
    }
    highlight.remaining_secs -= time.delta_secs();
    if highlight.remaining_secs <= 0.0 {
        highlight.remaining_secs = 0.0;
        if let Ok(mut vis) = highlight_query.get_mut(highlight.entity) {
            *vis = Visibility::Hidden;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_sky_and_glow_system(
    time: Res<Time>,
    render_state: Res<WorldRenderState>,
    walker: Res<PlayerWalker>,
    palette: Res<BlockPalette>,
    shadow_state: Res<ShadowState>,
    fog_state: Res<FogState>,
    mut day_night: ResMut<DayNightState>,
    mut clear_color: ResMut<ClearColor>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut camera_fog_query: Query<&mut DistanceFog, With<MainCamera>>,
    mut dir_light_query: Query<
        (&mut DirectionalLight, &mut Transform),
        With<PrimaryCelestialLight>,
    >,
    mut sun_query: Query<
        (&mut Transform, &mut Visibility),
        (
            With<SunDisc>,
            Without<PrimaryCelestialLight>,
            Without<MoonDisc>,
            Without<NightGlowLight>,
        ),
    >,
    mut moon_query: Query<
        (&mut Transform, &mut Visibility),
        (
            With<MoonDisc>,
            Without<PrimaryCelestialLight>,
            Without<SunDisc>,
            Without<NightGlowLight>,
        ),
    >,
    mut glow_lights: Query<
        (&NightGlowLight, &mut PointLight, &mut Transform),
        (
            Without<PrimaryCelestialLight>,
            Without<SunDisc>,
            Without<MoonDisc>,
        ),
    >,
) {
    day_night.state.step(time.delta_secs());
    let sample = day_night.state.sample();

    clear_color.0 = Color::srgb(sample.sky_rgb[0], sample.sky_rgb[1], sample.sky_rgb[2]);
    if let Ok(mut camera_fog) = camera_fog_query.single_mut() {
        *camera_fog = build_distance_fog(fog_state.config, sample.sky_rgb);
    }
    ambient.color = Color::srgb(
        sample.ambient_rgb[0],
        sample.ambient_rgb[1],
        sample.ambient_rgb[2],
    );
    ambient.brightness = sample.ambient_brightness;

    let elev_rad = sync_core::sky::CULMINATION_ALTITUDE_DEG.to_radians();
    // Orbital plane normal avoids azimuthal shadow-map texel rotation near solar noon.
    let orbit_pole_up = Vec3::new(0.0, elev_rad.cos(), -elev_rad.sin());

    let shadow_tick = sync_core::sky::quantize_shadow_tick(
        day_night.state.tick,
        day_night.state.is_running && !day_night.force_shadow_sync,
    );
    let update_shadow_dir =
        day_night.force_shadow_sync || (shadow_tick - day_night.last_shadow_tick).abs() >= 0.5;

    if let Ok((mut light, mut tf)) = dir_light_query.single_mut() {
        if light.shadow_maps_enabled != shadow_state.enabled {
            light.shadow_maps_enabled = shadow_state.enabled;
        }
        light.illuminance = sample.light_illuminance;
        light.color = Color::srgb(
            sample.light_rgb[0],
            sample.light_rgb[1],
            sample.light_rgb[2],
        );
        if update_shadow_dir {
            let shadow_sample = sync_core::sky::sample_sky(shadow_tick);
            let light_dir = Vec3::new(
                shadow_sample.light_dir.x,
                shadow_sample.light_dir.y,
                shadow_sample.light_dir.z,
            );
            *tf = Transform::from_translation(light_dir * 200.0)
                .looking_at(Vec3::ZERO, orbit_pole_up);
            day_night.last_shadow_tick = shadow_tick;
            day_night.force_shadow_sync = false;
        }
    }

    let eye = walker.state.eye_position();
    let eye_vec = Vec3::new(eye.x, eye.y, eye.z);
    let sun_dir = Vec3::new(sample.sun_dir.x, sample.sun_dir.y, sample.sun_dir.z);
    let moon_dir = Vec3::new(sample.moon_dir.x, sample.moon_dir.y, sample.moon_dir.z);

    if let Ok((mut tf, mut vis)) = sun_query.single_mut() {
        if sun_dir.y > -0.18 {
            *vis = Visibility::Visible;
            let pos = eye_vec + sun_dir * CELESTIAL_SKY_DISTANCE;
            *tf = Transform::from_translation(pos).looking_at(eye_vec, orbit_pole_up);
        } else {
            *vis = Visibility::Hidden;
        }
    }

    if let Ok((mut tf, mut vis)) = moon_query.single_mut() {
        if moon_dir.y > -0.18 {
            *vis = Visibility::Visible;
            let pos = eye_vec + moon_dir * CELESTIAL_SKY_DISTANCE;
            *tf = Transform::from_translation(pos).looking_at(eye_vec, orbit_pole_up);
        } else {
            *vis = Visibility::Hidden;
        }
    }

    if (day_night.last_applied_night - sample.night_factor).abs() > 0.01 {
        day_night.last_applied_night = sample.night_factor;
        palette.update_night_glow(&mut materials, sample.night_factor, sample.emissive_boost);
    }

    let anchors = if sample.night_factor > 0.05 {
        render_state.world.nearby_luminous_points(
            eye,
            NIGHT_GLOW_LIGHT_RADIUS,
            NIGHT_GLOW_LIGHT_COUNT,
        )
    } else {
        Vec::new()
    };
    let glow_intensity = 34_000.0 * sample.night_factor;

    for (glow, mut light, mut tf) in &mut glow_lights {
        if let Some(pos) = anchors.get(glow.slot) {
            light.intensity = glow_intensity;
            tf.translation = Vec3::new(pos.x, pos.y, pos.z);
        } else {
            light.intensity = 0.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_hud_system(
    config: Res<AppConfig>,
    transport: NonSend<SyncTransport>,
    render_state: Res<WorldRenderState>,
    chat_state: Res<ChatState>,
    day_night: Res<DayNightState>,
    shadow_state: Res<ShadowState>,
    fog_state: Res<FogState>,
    walker: Res<PlayerWalker>,
    highlight: Res<HighlightState>,
    mut hud_cache: ResMut<HudCache>,
    #[cfg(not(target_arch = "wasm32"))] mut hud_query: Query<&mut Text, With<StatusHudText>>,
) {
    let origin = render_state
        .world
        .active_stream
        .as_ref()
        .map(|s| Int3::from_array(s.origin))
        .unwrap_or(DEFAULT_DISPLAY_ORIGIN);
    let stream_id = render_state
        .world
        .active_stream
        .as_ref()
        .map(|s| s.stream_id.clone())
        .unwrap_or_default();
    let rel_available = !render_state.has_online_snapshot || !stream_id.is_empty();

    let abs_cell = if walker.hud_target_mode {
        walker.target_hit.map(|h| h.cell)
    } else {
        Some(floor_cell(walker.state.feet))
    };

    let abs_text = match abs_cell {
        Some(c) => format!("{} {} {}", c.x, c.y, c.z),
        None => "[-]".to_owned(),
    };
    let rel_text = if !rel_available {
        "[ - - - ]".to_owned()
    } else {
        match abs_cell {
            Some(c) => {
                let r = relative_cell(c, origin);
                format!("{} {} {}", r.x, r.y, r.z)
            }
            None => "[-]".to_owned(),
        }
    };

    let azimuth_deg = compass_azimuth_deg(walker.state.mc_yaw);
    let dir_idx = compass_dir_index(azimuth_deg);
    let status = transport.status();

    let raw_tick = day_night.state.tick_u32();
    let day_tick = if day_night.state.is_running {
        (raw_tick / 20) * 20
    } else {
        raw_tick
    };

    let vm = HudViewModel {
        app_version: crate::config::APP_VERSION,
        target_mode: walker.hud_target_mode,
        abs_text,
        rel_text,
        dir_index: dir_idx,
        azimuth_deg,
        status_key: status.key(),
        connected: status == TransportStatus::Online,
        stream_id,
        world_epoch: render_state.world.world_epoch,
        seq: render_state.world.seq,
        blocks_count: render_state.world.modified_block_count,
        is_flying: walker.state.is_flying,
        is_fast_speed: walker.state.is_fast_speed,
        highlight_enabled: highlight.enabled,
        pointer_locked: walker.pointer_locked,
        has_last_placed_cell: render_state.world.last_placed_cell.is_some(),
        day_tick,
        day_running: day_night.state.is_running,
        shadows_enabled: shadow_state.enabled,
        fog_enabled: fog_state.config.enabled,
        fog_start: fog_state.config.start_u32(),
        fog_end: fog_state.config.end_u32(),
        chat_entries: chat_state.entries.iter().cloned().collect(),
    };

    #[cfg(not(target_arch = "wasm32"))]
    let native_changed = hud_cache.last_native_typing != walker.is_typing_chat
        || hud_cache.last_native_input != walker.native_chat_input;
    #[cfg(target_arch = "wasm32")]
    let native_changed = false;

    if hud_cache.last.as_ref() == Some(&vm) && !native_changed {
        return;
    }

    push_hud_state(&vm);

    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Ok(mut text) = hud_query.single_mut() {
            text.0 = crate::hud_bridge::format_native_hud_text(
                &vm,
                &config.base_ws_url,
                walker.is_typing_chat,
                &walker.native_chat_input,
            );
        }
        hud_cache.last_native_typing = walker.is_typing_chat;
        hud_cache.last_native_input = walker.native_chat_input.clone();
    }
    let _ = &config;

    hud_cache.last = Some(vm);
}

pub fn update_perf_system(
    time: Res<Time<Real>>,
    render_state: Res<WorldRenderState>,
    mut tracker: ResMut<PerfTracker>,
) {
    tracker.elapsed_secs += time.delta_secs();
    tracker.frames = tracker.frames.saturating_add(1);
    if tracker.elapsed_secs < 0.5 {
        return;
    }

    let elapsed = tracker.elapsed_secs.max(1e-4);
    let frames = tracker.frames.max(1) as f32;
    tracker.fps = frames / elapsed;
    tracker.frame_ms = (elapsed * 1000.0) / frames;
    tracker.elapsed_secs = 0.0;
    tracker.frames = 0;

    push_perf_stats(&PerfViewModel {
        fps: tracker.fps,
        frame_ms: tracker.frame_ms,
        box_entities: render_state.entities.len(),
        blocks_count: render_state.world.modified_block_count,
    });
}

fn apply_world_diff(
    commands: &mut Commands,
    entities: &mut HashMap<BoxId, Entity>,
    diff: &WorldDiff,
    mesh_cache: &mut BoxMeshCache,
    meshes: &mut Assets<Mesh>,
    palette: &BlockPalette,
) {
    for removed_id in &diff.removed {
        if let Some(entity) = entities.remove(removed_id) {
            commands.entity(entity).despawn();
        }
    }

    for entry in &diff.added {
        let entity = spawn_world_box(commands, entry, mesh_cache, meshes, palette);
        entities.insert(entry.id, entity);
    }
}

fn spawn_world_box(
    commands: &mut Commands,
    entry: &WorldBox,
    mesh_cache: &mut BoxMeshCache,
    meshes: &mut Assets<Mesh>,
    palette: &BlockPalette,
) -> Entity {
    let (center, size) = box_center_and_size(entry.min, entry.max);
    let size_vec = Vec3::new(size.x, size.y, size.z);
    let mesh = mesh_cache.get_or_insert(meshes, size_vec);
    let material = palette.material_for(&entry.block);

    let mut entity_commands = commands.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_xyz(center.x, center.y, center.z),
    ));

    if entry.block.kind == BlockKind::Grass {
        let top_mesh = mesh_cache.get_or_insert_grass_top(meshes, size_vec, entry.is_terrain);
        let top_mat = if entry.block.snowy {
            palette.snowy_grass_top.clone()
        } else {
            palette.grass_top.clone()
        };
        let top_offset_y = size.y * 0.5;
        entity_commands.with_children(|parent| {
            parent.spawn((
                Mesh3d(top_mesh),
                MeshMaterial3d(top_mat),
                Transform::from_xyz(0.0, top_offset_y, 0.0),
                NotShadowCaster,
            ));
        });
    }

    entity_commands.id()
}

fn spawn_plot_guides(commands: &mut Commands, meshes: &mut Assets<Mesh>, palette: &BlockPalette) {
    let pos_x_mesh = meshes.add(build_repeated_cuboid_mesh(Vec3::new(48.5, 0.02, 0.12)));
    let neg_x_mesh = meshes.add(build_repeated_cuboid_mesh(Vec3::new(48.5, 0.02, 0.12)));
    let pos_z_mesh = meshes.add(build_repeated_cuboid_mesh(Vec3::new(0.12, 0.02, 48.5)));
    let neg_z_mesh = meshes.add(build_repeated_cuboid_mesh(Vec3::new(0.12, 0.02, 48.5)));
    let pos_y_mesh = meshes.add(build_repeated_cuboid_mesh(Vec3::new(0.12, 32.975, 0.12)));

    for plot_index in 0..PLOT_COUNT {
        let Some(origin) = plot_origin(plot_index) else {
            continue;
        };
        let ox = origin.x as f32 + 0.5;
        let oy = 63.025_f32;
        let oz = origin.z as f32 + 0.5;

        // +X solid
        commands.spawn((
            Mesh3d(pos_x_mesh.clone()),
            MeshMaterial3d(palette.guide_solid.clone()),
            Transform::from_xyz(ox + 24.25, oy, oz),
            NotShadowCaster,
        ));
        // -X dotted
        commands.spawn((
            Mesh3d(neg_x_mesh.clone()),
            MeshMaterial3d(palette.guide_dotted.clone()),
            Transform::from_xyz(ox - 24.25, oy, oz),
            NotShadowCaster,
        ));
        // +Z solid
        commands.spawn((
            Mesh3d(pos_z_mesh.clone()),
            MeshMaterial3d(palette.guide_solid.clone()),
            Transform::from_xyz(ox, oy, oz + 24.25),
            NotShadowCaster,
        ));
        // -Z dotted
        commands.spawn((
            Mesh3d(neg_z_mesh.clone()),
            MeshMaterial3d(palette.guide_dotted.clone()),
            Transform::from_xyz(ox, oy, oz - 24.25),
            NotShadowCaster,
        ));
        // +Y dotted
        commands.spawn((
            Mesh3d(pos_y_mesh.clone()),
            MeshMaterial3d(palette.guide_dotted.clone()),
            Transform::from_xyz(ox, oy + 32.975 * 0.5, oz),
            NotShadowCaster,
        ));
    }
}
