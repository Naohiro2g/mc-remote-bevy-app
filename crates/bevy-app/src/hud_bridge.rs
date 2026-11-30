//! HUD ViewModel, Web DOM bridge (`__mcRemoteHudUpdate` / `__mcRemoteDrainActions`), and Native ASCII formatter.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HudAction {
    ToggleTargetMode,
    ToggleSpeed,
    ToggleHighlight,
    WarpPlot { index: usize },
    WarpLastBlock,
    ResetPose,
    Resync,
    SubmitChat { message: String },
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HudViewModel {
    pub target_mode: bool,
    pub abs_text: String,
    pub rel_text: String,
    pub dir_label_ja: &'static str,
    pub dir_label_en: &'static str,
    pub azimuth_deg: f32,
    pub status_ja: &'static str,
    pub status_en: &'static str,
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
    pub chat_lines: Vec<String>,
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

    use super::{HudAction, HudViewModel, PerfViewModel};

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
    use super::{HudAction, HudViewModel, PerfViewModel};

    pub fn push_hud_state(_vm: &HudViewModel) {}

    pub fn push_perf_stats(_perf: &PerfViewModel) {}

    pub fn drain_hud_actions() -> Vec<HudAction> {
        Vec::new()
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
        let mode_label = if vm.target_mode { "Target" } else { "Feet" };
        let flight = if vm.is_flying { "Fly" } else { "Walk" };
        let speed = if vm.is_fast_speed { "x2" } else { "x1" };
        let lock = if vm.pointer_locked {
            "Look:Locked(Esc)"
        } else {
            "Look:Click"
        };
        let hl = if vm.highlight_enabled { "ON" } else { "OFF" };
        let stream = if vm.stream_id.is_empty() {
            "-"
        } else {
            &vm.stream_id
        };
        let recent_start = vm.chat_lines.len().saturating_sub(6);
        let recent_chat = vm.chat_lines[recent_start..].join("\n");
        let chat_prompt = if is_typing_chat {
            format!("\nChat> {native_chat_input}_  (Enter:Send  Esc:Cancel)")
        } else {
            String::new()
        };
        format!(
            "[{mode_label}] {} / {} / #{}# ({:.0}deg) | {flight} {speed} | {lock}\n{} | stream:{stream} | epoch:{} seq:{} blocks:{} | HL:{hl} | ws:{ws_url}\nKeys: WASD/Arrows Move | Space/x2 Fly | Shift Descend/x2 Land | Qx2 Target | R Reset | T or / Chat | 0-8 Plot | L Last | V Speed | H Highlight\n--- Chat ---\n{recent_chat}{chat_prompt}",
            vm.abs_text,
            vm.rel_text,
            vm.dir_label_en,
            vm.azimuth_deg,
            vm.status_en,
            vm.world_epoch,
            vm.seq,
            vm.blocks_count,
        )
    }
}

pub use imp::{
    drain_hud_actions, is_web_chat_focused, is_web_pointer_locked, push_hud_state, push_perf_stats,
};

#[cfg(not(target_arch = "wasm32"))]
pub use imp::format_native_hud_text;
