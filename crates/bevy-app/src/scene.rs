//! Scene setup (camera, sun, 9 plot guides, initial terrain) and `/ws/sync` render synchronization.

use std::collections::HashMap;

use bevy::prelude::*;
use sync_core::coords::{
    DEFAULT_SPAWN_FEET, DEFAULT_SPAWN_PITCH_DEG, DEFAULT_SPAWN_YAW_DEG, EYE_HEIGHT, PLOT_COUNT,
    box_center_and_size, mc_yaw_pitch_to_bevy_yxz, plot_origin,
};
use sync_core::protocol::{ServerMessage, parse_server_message};
use sync_core::world::{BlockKind, BoxId, WorldBox, WorldDiff, WorldState};

use crate::config::AppConfig;
use crate::mesh::{BoxMeshCache, build_repeated_cuboid_mesh};
use crate::palette::BlockPalette;
use crate::transport::{SyncTransport, TransportEvent};

#[derive(Resource)]
pub struct WorldRenderState {
    pub world: WorldState,
    pub entities: HashMap<BoxId, Entity>,
}

#[derive(Component)]
pub struct StatusHudText;

pub fn setup_scene(
    mut commands: Commands,
    config: Res<AppConfig>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let palette = BlockPalette::build(&mut images, &mut materials);
    let mut mesh_cache = BoxMeshCache::default();

    // Camera at plot 8 south side looking north (-Z) in right-handed Y-up coordinates.
    let (bevy_yaw, bevy_pitch) =
        mc_yaw_pitch_to_bevy_yxz(DEFAULT_SPAWN_YAW_DEG, DEFAULT_SPAWN_PITCH_DEG);
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(
            DEFAULT_SPAWN_FEET.x,
            DEFAULT_SPAWN_FEET.y + EYE_HEIGHT,
            DEFAULT_SPAWN_FEET.z,
        )
        .with_rotation(Quat::from_euler(EulerRot::YXZ, bevy_yaw, bevy_pitch, 0.0)),
    ));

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

    let (world, initial_diff) = WorldState::new_with_initial_terrain();
    let mut render_state = WorldRenderState {
        world,
        entities: HashMap::new(),
    };
    apply_world_diff(
        &mut commands,
        &mut render_state.entities,
        &initial_diff,
        &mut mesh_cache,
        &mut meshes,
        &palette,
    );

    // Minimal ASCII HUD for Slice 0-1 verification (Japanese font comes in Slice 3).
    let hud_text = format_hud_text(
        "Connecting...",
        &config.base_ws_url,
        render_state.world.world_epoch,
        render_state.world.seq,
        render_state.world.modified_block_count,
    );
    commands.spawn((
        Text::new(hud_text),
        TextFont {
            font_size: bevy::text::FontSize::Px(16.0),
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

    commands.insert_resource(palette);
    commands.insert_resource(mesh_cache);
    commands.insert_resource(render_state);
}

#[allow(clippy::too_many_arguments)]
pub fn sync_world_system(
    mut commands: Commands,
    time: Res<Time>,
    config: Res<AppConfig>,
    mut transport: NonSendMut<SyncTransport>,
    mut render_state: ResMut<WorldRenderState>,
    mut mesh_cache: ResMut<BoxMeshCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    palette: Res<BlockPalette>,
    mut hud_query: Query<&mut Text, With<StatusHudText>>,
) {
    let events = transport.poll_events(time.elapsed_secs_f64());
    let mut world_changed = !events.is_empty();

    for ev in events {
        match ev {
            TransportEvent::Opened => {
                info!("Connected to /ws/sync: {}", config.base_ws_url);
            }
            TransportEvent::Closed(reason) => {
                warn!("/ws/sync disconnected: {reason}");
            }
            TransportEvent::Message(raw) => match parse_server_message(&raw) {
                Ok(ServerMessage::Snapshot(snapshot)) => {
                    let diff = render_state.world.apply_snapshot(&snapshot);
                    apply_world_diff(
                        &mut commands,
                        &mut render_state.entities,
                        &diff,
                        &mut mesh_cache,
                        &mut meshes,
                        &palette,
                    );
                    world_changed = true;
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
                    world_changed = true;
                }
                Ok(
                    ServerMessage::Chat(_)
                    | ServerMessage::StreamUpdated(_)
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

    if world_changed && let Ok(mut text) = hud_query.single_mut() {
        text.0 = format_hud_text(
            transport.status().label(),
            &config.base_ws_url,
            render_state.world.world_epoch,
            render_state.world.seq,
            render_state.world.modified_block_count,
        );
    }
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

fn format_hud_text(
    status: &str,
    ws_url: &str,
    world_epoch: i64,
    seq: i64,
    modified_blocks: u64,
) -> String {
    format!(
        "mc-remote-bevy-app | {status} | ws: {ws_url}\nepoch: {world_epoch}  seq: {seq}  blocks: {modified_blocks}"
    )
}
