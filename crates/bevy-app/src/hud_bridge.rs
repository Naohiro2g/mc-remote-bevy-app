//! HUD ViewModel, Web DOM bridge (`__mcRemoteHudUpdate` / `__mcRemoteDrainActions`), and Native ASCII formatter.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HudAction {
    ToggleTargetMode,
    ToggleSpeed,
    ToggleHighlight,
    ToggleFlight,
    ToggleTimeRunning,
    SetTimeTick { tick: f32 },
    ToggleShadows,
    ToggleFog,
    SetFogRange { start: f32, end: f32 },
    ResetFog,
    WarpPlot { index: usize },
    WarpLastBlock,
    ResetPose,
    Resync,
    SubmitChat { message: String },
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualInputFrame {
    #[serde(default)]
    pub forward: f32,
    #[serde(default)]
    pub right: f32,
    #[serde(default)]
    pub jump_held: bool,
    #[serde(default)]
    pub jump_just_pressed: bool,
    #[serde(default)]
    pub descend_held: bool,
    #[serde(default)]
    pub descend_just_pressed: bool,
    #[serde(default)]
    pub look_dx: f32,
    #[serde(default)]
    pub look_dy: f32,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatEntry {
    Welcome,
    SyncConnectFailed {
        url: String,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    WorldResynced {
        region_count: usize,
    },
    Chat {
        tag: String,
        message: String,
    },
    OriginSynced {
        x: i32,
        y: i32,
        z: i32,
    },
    #[serde(rename_all = "camelCase")]
    PairApproved {
        pair_code: String,
    },
    #[serde(rename_all = "camelCase")]
    PairFailed {
        reason: String,
        remaining_attempts: i32,
    },
    LocalChat {
        message: String,
    },
    PairRequiresOnline,
}

#[cfg(not(target_arch = "wasm32"))]
impl ChatEntry {
    pub fn format_native_ascii(&self) -> String {
        match self {
            Self::Welcome => format!(
                "Welcome! Bevy App (.NET Sandbox viewer) (v{})",
                crate::config::APP_VERSION
            ),
            Self::SyncConnectFailed { url, reason } => {
                if reason.is_empty() {
                    format!("[Sync] Connection failed ({url})")
                } else {
                    format!("[Sync] Connection failed ({url}): {reason}")
                }
            }
            Self::WorldResynced { region_count } => {
                format!("[Sync] World resynced ({region_count} regions)")
            }
            Self::Chat { tag, message } => format!("[{tag}] {message}"),
            Self::OriginSynced { x, y, z } => {
                format!("[Pairing] Origin synced to ({x}, {y}, {z})")
            }
            Self::PairApproved { pair_code } => format!("[Pairing] Approved ({pair_code})"),
            Self::PairFailed {
                reason,
                remaining_attempts,
            } => {
                let detail = if reason.is_empty() {
                    "rejected"
                } else {
                    reason.as_str()
                };
                if *remaining_attempts > 0 {
                    format!("[Pairing] Failed: {detail} ({remaining_attempts} attempts left)")
                } else {
                    format!("[Pairing] Failed: {detail}")
                }
            }
            Self::LocalChat { message } => format!("[Local] {message}"),
            Self::PairRequiresOnline => {
                "[Pairing] Connect to sync server to approve /mcremote pair".to_owned()
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HudViewModel {
    pub app_version: &'static str,
    pub target_mode: bool,
    pub abs_text: String,
    pub rel_text: String,
    pub dir_index: usize,
    pub azimuth_deg: f32,
    pub status_key: &'static str,
    pub connected: bool,
    pub stream_id: String,
    pub world_epoch: i64,
    pub seq: i64,
    pub blocks_count: u64,
    pub is_flying: bool,
    pub is_fast_speed: bool,
    pub highlight_enabled: bool,
    pub pointer_locked: bool,
    pub has_last_placed_cell: bool,
    pub day_tick: u32,
    pub day_running: bool,
    pub shadows_enabled: bool,
    pub fog_enabled: bool,
    pub fog_start: u32,
    pub fog_end: u32,
    pub chat_entries: Vec<ChatEntry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerfViewModel {
    pub fps: f32,
    pub frame_ms: f32,
    pub box_entities: usize,
    pub blocks_count: u64,
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use wasm_bindgen::{JsCast, JsValue};

    use super::{HudAction, HudViewModel, PerfViewModel, VirtualInputFrame};

    pub fn push_hud_state(vm: &HudViewModel) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(func_val) = js_sys::Reflect::get(&window, &JsValue::from_str("__mcRemoteHudUpdate"))
        else {
            return;
        };
        let Some(func) = func_val.dyn_ref::<js_sys::Function>() else {
            return;
        };
        if let Ok(json) = serde_json::to_string(vm) {
            let _ = func.call1(&window, &JsValue::from_str(&json));
        }
    }

    pub fn push_perf_stats(perf: &PerfViewModel) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(func_val) =
            js_sys::Reflect::get(&window, &JsValue::from_str("__mcRemotePerfUpdate"))
        else {
            return;
        };
        let Some(func) = func_val.dyn_ref::<js_sys::Function>() else {
            return;
        };
        if let Ok(json) = serde_json::to_string(perf) {
            let _ = func.call1(&window, &JsValue::from_str(&json));
        }
    }

    pub fn drain_hud_actions() -> Vec<HudAction> {
        let Some(window) = web_sys::window() else {
            return Vec::new();
        };
        let Ok(func_val) =
            js_sys::Reflect::get(&window, &JsValue::from_str("__mcRemoteDrainActions"))
        else {
            return Vec::new();
        };
        let Some(func) = func_val.dyn_ref::<js_sys::Function>() else {
            return Vec::new();
        };
        let Ok(ret) = func.call0(&window) else {
            return Vec::new();
        };
        let Some(json) = ret.as_string() else {
            return Vec::new();
        };
        serde_json::from_str(&json).unwrap_or_default()
    }

    pub fn consume_virtual_input() -> VirtualInputFrame {
        let Some(window) = web_sys::window() else {
            return VirtualInputFrame::default();
        };
        let Ok(func_val) =
            js_sys::Reflect::get(&window, &JsValue::from_str("__mcRemoteConsumeVirtualInput"))
        else {
            return VirtualInputFrame::default();
        };
        let Some(func) = func_val.dyn_ref::<js_sys::Function>() else {
            return VirtualInputFrame::default();
        };
        let Ok(ret) = func.call0(&window) else {
            return VirtualInputFrame::default();
        };
        let Some(json) = ret.as_string() else {
            return VirtualInputFrame::default();
        };
        serde_json::from_str(&json).unwrap_or_default()
    }

    pub fn is_web_pointer_locked() -> bool {
        web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.pointer_lock_element().is_some())
    }

    pub fn is_web_chat_focused() -> bool {
        web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.active_element())
            .is_some_and(|el| el.id() == "chat-input")
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{HudAction, HudViewModel, PerfViewModel, VirtualInputFrame};

    pub fn push_hud_state(_vm: &HudViewModel) {}

    pub fn push_perf_stats(_perf: &PerfViewModel) {}

    pub fn drain_hud_actions() -> Vec<HudAction> {
        Vec::new()
    }

    pub fn consume_virtual_input() -> VirtualInputFrame {
        VirtualInputFrame::default()
    }

    pub fn is_web_pointer_locked() -> bool {
        false
    }

    pub fn is_web_chat_focused() -> bool {
        false
    }

    pub fn format_native_hud_text(
        vm: &HudViewModel,
        ws_url: &str,
        is_typing_chat: bool,
        native_chat_input: &str,
    ) -> String {
        let mode_label = if vm.target_mode { "Target +" } else { "Legs L" };
        let flight = if vm.is_flying { "Fly" } else { "Walk" };
        let speed = if vm.is_fast_speed { "x2" } else { "x1" };
        let lock = if vm.pointer_locked {
            "Look:Locked(Esc)"
        } else {
            "Look:Click"
        };
        let hl = if vm.highlight_enabled { "ON" } else { "OFF" };
        let shd = if vm.shadows_enabled { "ON" } else { "OFF" };
        let fog_label = if vm.fog_enabled {
            format!("{}-{}m", vm.fog_start, vm.fog_end)
        } else {
            "OFF".to_owned()
        };
        let (hh, mm) = sync_core::sky::tick_to_clock_hm(vm.day_tick as f32);
        let time_mode = if vm.day_running { "Run" } else { "Pause" };
        let stream = if vm.stream_id.is_empty() {
            "-"
        } else {
            &vm.stream_id
        };
        let recent_start = vm.chat_entries.len().saturating_sub(6);
        let recent_chat = vm.chat_entries[recent_start..]
            .iter()
            .map(super::ChatEntry::format_native_ascii)
            .collect::<Vec<_>>()
            .join("\n");
        let dir_label = sync_core::coords::compass_label_en(vm.dir_index);
        let status_label = match vm.status_key {
            "connecting" => crate::transport::TransportStatus::Connecting.label_en(),
            "online" => crate::transport::TransportStatus::Online.label_en(),
            _ => crate::transport::TransportStatus::OfflineReconnecting.label_en(),
        };
        let chat_prompt = if is_typing_chat {
            format!("\nChat> {native_chat_input}_  (Enter:Send  Esc:Cancel)")
        } else {
            String::new()
        };
        format!(
            "{mode_label} {} / {} / #{}# ({:.0}deg) | {flight} {speed} | Time:{hh:02}:{mm:02}({} {time_mode}) | {lock}\n{} | v{} | stream:{stream} | epoch:{} seq:{} blocks:{} | HL:{hl} | Shd:{shd} | Fog:{fog_label} | ws:{ws_url}\nKeys: WASD/Arrows Move | Space/x2 Fly | Shift Descend/x2 Land | Qx2 Target | R Reset | T or / Chat | 0-8 Plot | L Last | V Speed | H Highlight | G Shadows | F Fog | P/[/] Time\n--- Chat ---\n{recent_chat}{chat_prompt}",
            vm.abs_text,
            vm.rel_text,
            dir_label,
            vm.azimuth_deg,
            vm.day_tick,
            status_label,
            vm.app_version,
            vm.world_epoch,
            vm.seq,
            vm.blocks_count,
        )
    }
}

pub use imp::{
    consume_virtual_input, drain_hud_actions, is_web_chat_focused, is_web_pointer_locked,
    push_hud_state, push_perf_stats,
};

#[cfg(not(target_arch = "wasm32"))]
pub use imp::format_native_hud_text;
