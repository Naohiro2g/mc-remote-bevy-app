//! Runtime configuration (`viewerId` persistence, `/ws/sync` URL, `?fog=`, and `?shadows=` resolution).

use bevy::prelude::Resource;
use sync_core::sky::FogConfig;
use sync_core::url::{
    append_viewer_id_query, format_viewer_id, is_valid_viewer_id, resolve_fog_query,
};

#[cfg(not(target_arch = "wasm32"))]
use sync_core::url::{
    APP_CONFIG_DIR_NAME, NATIVE_WS_ENV_VAR, parse_bool_flag, resolve_native_base_ws_url,
};
#[cfg(target_arch = "wasm32")]
use sync_core::url::{
    WEB_SHADOWS_STORAGE_KEY, WEB_VIEWER_ID_STORAGE_KEY, parse_bool_flag, resolve_shadows_query,
    resolve_web_base_ws_url_with_default,
};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Resource, Clone, Debug)]
pub struct AppConfig {
    pub base_ws_url: String,
    pub full_ws_url: String,
    pub viewer_id: String,
    pub initial_fog: FogConfig,
    pub initial_shadows: bool,
}

impl AppConfig {
    pub fn load() -> Self {
        let base_ws_url = load_base_ws_url();
        let viewer_id = load_or_create_viewer_id();
        let full_ws_url = append_viewer_id_query(&base_ws_url, &viewer_id);
        let initial_fog = load_initial_fog();
        let initial_shadows = load_initial_shadows();
        Self {
            base_ws_url,
            full_ws_url,
            viewer_id,
            initial_fog,
            initial_shadows,
        }
    }
}

fn generate_viewer_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Fallback entropy only if platform RNG is unavailable.
        let seed = 0x5f37_59df_u128;
        bytes = seed.to_le_bytes();
    }
    format_viewer_id(bytes)
}

#[cfg(target_arch = "wasm32")]
fn load_base_ws_url() -> String {
    let Some(window) = web_sys::window() else {
        return resolve_web_base_ws_url_with_default("http:", "", "", None);
    };
    let runtime_default = js_sys::Reflect::get(
        &window,
        &wasm_bindgen::JsValue::from_str("__mcRemoteDefaultWsUrl"),
    )
    .ok()
    .and_then(|val| val.as_string());
    let location = window.location();
    let protocol = location.protocol().unwrap_or_default();
    let host = location.host().unwrap_or_default();
    let search = location.search().unwrap_or_default();
    resolve_web_base_ws_url_with_default(&protocol, &host, &search, runtime_default.as_deref())
}

#[cfg(target_arch = "wasm32")]
fn load_initial_fog() -> FogConfig {
    let Some(window) = web_sys::window() else {
        return FogConfig::default();
    };
    let search = window.location().search().unwrap_or_default();
    resolve_fog_query(&search).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn load_initial_shadows() -> bool {
    let Some(window) = web_sys::window() else {
        return true;
    };
    let search = window.location().search().unwrap_or_default();
    if let Some(enabled) = resolve_shadows_query(&search) {
        return enabled;
    }
    if let Ok(Some(storage)) = window.local_storage()
        && let Ok(Some(saved)) = storage.get_item(WEB_SHADOWS_STORAGE_KEY)
        && let Some(enabled) = parse_bool_flag(&saved)
    {
        return enabled;
    }
    true
}

#[cfg(target_arch = "wasm32")]
fn load_or_create_viewer_id() -> String {
    if let Some(window) = web_sys::window()
        && let Ok(Some(storage)) = window.local_storage()
    {
        if let Ok(Some(existing)) = storage.get_item(WEB_VIEWER_ID_STORAGE_KEY)
            && is_valid_viewer_id(&existing)
        {
            return existing;
        }
        let created = generate_viewer_id();
        let _ = storage.set_item(WEB_VIEWER_ID_STORAGE_KEY, &created);
        return created;
    }
    generate_viewer_id()
}

#[cfg(not(target_arch = "wasm32"))]
fn find_cli_arg(flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(val) = arg.strip_prefix(&prefix) {
            return Some(val.to_owned());
        }
        if arg == flag {
            return args.next();
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn load_base_ws_url() -> String {
    let cli_ws = find_cli_arg("--ws");
    let env_ws = std::env::var(NATIVE_WS_ENV_VAR).ok();
    resolve_native_base_ws_url(cli_ws.as_deref(), env_ws.as_deref())
}

#[cfg(not(target_arch = "wasm32"))]
fn load_initial_fog() -> FogConfig {
    if let Some(raw) = find_cli_arg("--fog") {
        let query = format!("?fog={raw}");
        if let Some(cfg) = resolve_fog_query(&query) {
            return cfg;
        }
    }
    FogConfig::default()
}

#[cfg(not(target_arch = "wasm32"))]
fn load_initial_shadows() -> bool {
    if let Some(raw) = find_cli_arg("--shadows")
        && let Some(enabled) = parse_bool_flag(&raw)
    {
        return enabled;
    }
    true
}

#[cfg(not(target_arch = "wasm32"))]
fn load_or_create_viewer_id() -> String {
    let Some(path) = native_viewer_id_path() else {
        return generate_viewer_id();
    };
    if let Ok(raw) = std::fs::read_to_string(&path) {
        let trimmed = raw.trim();
        if is_valid_viewer_id(trimmed) {
            return trimmed.to_owned();
        }
    }
    let created = generate_viewer_id();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, format!("{created}\n"));
    created
}

#[cfg(not(target_arch = "wasm32"))]
fn native_viewer_id_path() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    #[cfg(not(target_os = "windows"))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));

    base.map(|dir| dir.join(APP_CONFIG_DIR_NAME).join("viewer_id"))
}
