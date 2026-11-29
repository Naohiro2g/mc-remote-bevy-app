//! Bevy Web App (`mc-remote-bevy-app`) entry point for WebGL2 and local Native development.

mod config;
mod mesh;
mod palette;
mod scene;
mod transport;

use bevy::prelude::*;
use config::AppConfig;
use scene::{setup_scene, sync_world_system};
use transport::SyncTransport;

fn main() {
    let app_config = AppConfig::load();
    let transport = SyncTransport::new(app_config.full_ws_url.clone());

    #[cfg(target_arch = "wasm32")]
    let primary_window = Some(Window {
        title: "mc-remote-bevy-app".into(),
        canvas: Some("#bevy-canvas".into()),
        fit_canvas_to_parent: true,
        prevent_default_event_handling: false,
        ..default()
    });

    #[cfg(not(target_arch = "wasm32"))]
    let primary_window = Some(Window {
        title: "mc-remote-bevy-app".into(),
        resolution: (1280, 720).into(),
        ..default()
    });

    App::new()
        .insert_resource(ClearColor(Color::srgb(0.56, 0.76, 0.96)))
        .insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 450.0,
            ..default()
        })
        .insert_resource(app_config)
        .insert_non_send(transport)
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window,
            ..default()
        }))
        .add_systems(Startup, setup_scene)
        .add_systems(Update, sync_world_system)
        .run();
}
