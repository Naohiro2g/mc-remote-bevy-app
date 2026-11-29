//! Scene setup, `/ws/sync` world updates, placement highlight, and HUD synchronization.

use std::collections::HashMap;

use bevy::prelude::*;
use sync_core::coords::{
    Int3, PLOT_COUNT, box_center_and_size, compass_azimuth_deg, compass_dir_index,
    compass_label_en, compass_label_ja, floor_cell, normalize_bounds, plot_origin, relative_cell,
};
use sync_core::protocol::{ClientMessage, ServerMessage, parse_server_message};
use sync_core::world::{BlockKind, BoxId, WorldBox, WorldDiff, WorldState};

use crate::config::AppConfig;
use crate::hud_bridge::{HudAction, HudViewModel, drain_hud_actions, push_hud_state};
use crate::mesh::{BoxMeshCache, build_repeated_cuboid_mesh};
use crate::palette::BlockPalette;
use crate::transport::{SyncTransport, TransportEvent, TransportStatus};
use crate::walker::{MainCamera, PlayerWalker};

const HIGHLIGHT_DURATION_SECS: f32 = 0.5;
const DEFAULT_DISPLAY_ORIGIN: Int3 = Int3::new(100, 0, 100);

#[derive(Resource)]
pub struct WorldRenderState {
    pub world: WorldState,
    pub entities: HashMap<BoxId, Entity>,
    pub has_online_snapshot: bool,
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
}

pub fn setup_scene(
    mut commands: Commands,
    config: Res<AppConfig>,
    walker: Res<PlayerWalker>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let palette = BlockPalette::build(&mut images, &mut materials);
    let mut mesh_cache = BoxMeshCache::default();

    // Camera uses Bevy default FOV; positioned at plot 8 south side looking north (-Z).
    let mut cam_transform = Transform::default();
    walker.sync_camera_transform(&mut cam_transform);
    commands.spawn((Camera3d::default(), cam_transform, MainCamera));

    // Directional sunlight matching Demo sun angle.
    commands.spawn((
        DirectionalLight {
            illuminance: 12_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(100.0, 160.0, 100.0).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            -0.52,
            -0.84,
            0.0,
        )),
    ));

    spawn_plot_guides(&mut commands, &mut meshes, &palette);

    let highlight_entity = commands
        .spawn((
            Mesh3d(meshes.add(Cuboid::new(1.0, 1.0, 1.0))),
            MeshMaterial3d(palette.highlight.clone()),
            Transform::default(),
            Visibility::Hidden,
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
    mut walker: ResMut<PlayerWalker>,
    mut highlight: ResMut<HighlightState>,
    mut highlight_query: Query<(&mut Transform, &mut Visibility), With<PlacementHighlight>>,
    mut mesh_cache: ResMut<BoxMeshCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    palette: Res<BlockPalette>,
) {
    for ev in transport.poll_events(time.elapsed_secs_f64()) {
        match ev {
            TransportEvent::Opened => {
                info!("Connected to /ws/sync: {}", config.base_ws_url);
            }
            TransportEvent::Closed(reason) => {
                warn!("/ws/sync disconnected: {reason}");
            }
            TransportEvent::Message(raw) => match parse_server_message(&raw) {
                Ok(ServerMessage::Snapshot(snapshot)) => {
                    render_state.has_online_snapshot = true;
                    let diff = render_state.world.apply_snapshot(&snapshot);
                    apply_world_diff(
                        &mut commands,
                        &mut render_state.entities,
                        &diff,
                        &mut mesh_cache,
                        &mut meshes,
                        &palette,
                    );
                }
                Ok(ServerMessage::BlockDelta(delta)) => {
                    let diff = render_state.world.apply_block_delta(&delta);
                    apply_world_diff(
                        &mut commands,
                        &mut render_state.entities,
                        &diff,
                        &mut mesh_cache,
                        &mut meshes,
                        &palette,
                    );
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
                Ok(ServerMessage::StreamUpdated(updated)) => {
                    render_state
                        .world
                        .apply_stream_updated(updated.active_stream);
                }
                Ok(
                    ServerMessage::Chat(_)
                    | ServerMessage::PairResult(_)
                    | ServerMessage::PlayerPose(_)
                    | ServerMessage::Unknown(_),
                ) => {}
                Err(err) => {
                    warn!("Ignoring malformed /ws/sync JSON: {err}");
                }
            },
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    if keys.just_pressed(KeyCode::KeyH) {
        toggle_highlight(&mut highlight, &mut highlight_query);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = &keys;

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
            HudAction::WarpPlot { index } => {
                walker.state.warp_to_plot(index);
            }
            HudAction::WarpLastBlock => {
                if let Some(cell) = render_state.world.last_placed_cell {
                    walker.state.warp_near_cell(cell);
                } else {
                    walker.state.warp_to_plot(8);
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
        }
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

#[allow(clippy::too_many_arguments)]
pub fn update_hud_system(
    config: Res<AppConfig>,
    transport: NonSend<SyncTransport>,
    render_state: Res<WorldRenderState>,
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

    let vm = HudViewModel {
        target_mode: walker.hud_target_mode,
        abs_text,
        rel_text,
        dir_label_ja: compass_label_ja(dir_idx),
        dir_label_en: compass_label_en(dir_idx),
        azimuth_deg,
        status_ja: status.label_ja(),
        status_en: status.label_en(),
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
    };

    if hud_cache.last.as_ref() == Some(&vm) {
        return;
    }

    push_hud_state(&vm);

    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(mut text) = hud_query.single_mut() {
        text.0 = crate::hud_bridge::format_native_hud_text(&vm, &config.base_ws_url);
    }
    let _ = &config;

    hud_cache.last = Some(vm);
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
        let top_w = if entry.is_terrain {
            size.x
        } else {
            (size.x - 0.02).max(0.98)
        };
        let top_d = if entry.is_terrain {
            size.z
        } else {
            (size.z - 0.02).max(0.98)
        };
        let top_mesh = meshes.add(Cuboid::new(top_w, 0.02, top_d));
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
        ));
        // -X dotted
        commands.spawn((
            Mesh3d(neg_x_mesh.clone()),
            MeshMaterial3d(palette.guide_dotted.clone()),
            Transform::from_xyz(ox - 24.25, oy, oz),
        ));
        // +Z solid
        commands.spawn((
            Mesh3d(pos_z_mesh.clone()),
            MeshMaterial3d(palette.guide_solid.clone()),
            Transform::from_xyz(ox, oy, oz + 24.25),
        ));
        // -Z dotted
        commands.spawn((
            Mesh3d(neg_z_mesh.clone()),
            MeshMaterial3d(palette.guide_dotted.clone()),
            Transform::from_xyz(ox, oy, oz - 24.25),
        ));
        // +Y dotted
        commands.spawn((
            Mesh3d(pos_y_mesh.clone()),
            MeshMaterial3d(palette.guide_dotted.clone()),
            Transform::from_xyz(ox, oy + 32.975 * 0.5, oz),
        ));
    }
}
