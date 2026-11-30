//! `/ws/sync` URL resolution and `viewerId` helpers.

pub const DEFAULT_NATIVE_WS_URL: &str = "ws://127.0.0.1:5080/ws/sync";
pub const WEB_VIEWER_ID_STORAGE_KEY: &str = "mc_remote_bevy_viewer_id_v1";
pub const NATIVE_WS_ENV_VAR: &str = "MC_REMOTE_APP_WS_URL";
pub const APP_CONFIG_DIR_NAME: &str = "mc-remote-bevy-app";

/// Resolves the WebSocket URL for Web builds: `?ws=` query wins, then `runtime_default`,
/// otherwise `<ws|wss>://<host>/ws/sync`.
pub fn resolve_web_base_ws_url_with_default(
    page_protocol: &str,
    page_host: &str,
    page_search: &str,
    runtime_default: Option<&str>,
) -> String {
    if let Some(ws_override) = extract_query_param(page_search, "ws") {
        let trimmed = ws_override.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    if let Some(default_ws) = runtime_default {
        let trimmed = default_ws.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }

    let scheme = if page_protocol.eq_ignore_ascii_case("https:") {
        "wss"
    } else {
        "ws"
    };
    if page_host.is_empty() {
        DEFAULT_NATIVE_WS_URL.to_owned()
    } else {
        format!("{scheme}://{page_host}/ws/sync")
    }
}

/// Resolves the WebSocket URL for Web builds without an external runtime default.
pub fn resolve_web_base_ws_url(page_protocol: &str, page_host: &str, page_search: &str) -> String {
    resolve_web_base_ws_url_with_default(page_protocol, page_host, page_search, None)
}

/// Resolves the WebSocket URL for native runs: CLI argument wins, then `MC_REMOTE_APP_WS_URL`, then default.
pub fn resolve_native_base_ws_url(cli_arg: Option<&str>, env_val: Option<&str>) -> String {
    for candidate in [cli_arg, env_val].into_iter().flatten() {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    DEFAULT_NATIVE_WS_URL.to_owned()
}

/// Appends `viewerId=<id>` to a `/ws/sync` URL.
pub fn append_viewer_id_query(base_url: &str, viewer_id: &str) -> String {
    let sep = if base_url.contains('?') { '&' } else { '?' };
    format!("{base_url}{sep}viewerId={viewer_id}")
}

/// Formats 16 random bytes as `v_` + 32 lowercase hex digits.
pub fn format_viewer_id(bytes: [u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(34);
    out.push_str("v_");
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Returns `true` if `viewer_id` is long enough and contains no whitespace or URL separators.
pub fn is_valid_viewer_id(viewer_id: &str) -> bool {
    viewer_id.len() >= 16
        && viewer_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn extract_query_param(search: &str, key: &str) -> Option<String> {
    let query = search.strip_prefix('?').unwrap_or(search);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_web_ws_url_with_query_override_and_default() {
        assert_eq!(
            resolve_web_base_ws_url(
                "http:",
                "127.0.0.1:8081",
                "?ws=ws%3A%2F%2F127.0.0.1%3A5080%2Fws%2Fsync"
            ),
            "ws://127.0.0.1:5080/ws/sync"
        );
        assert_eq!(
            resolve_web_base_ws_url("http:", "127.0.0.1:5080", ""),
            "ws://127.0.0.1:5080/ws/sync"
        );
        assert_eq!(
            resolve_web_base_ws_url("https:", "app.example.com", "?lang=ja"),
            "wss://app.example.com/ws/sync"
        );
    }

    #[test]
    fn resolves_web_ws_url_with_runtime_default_precedence() {
        assert_eq!(
            resolve_web_base_ws_url_with_default("https:", "bevy-app.mc-remote.com", "", None),
            "wss://bevy-app.mc-remote.com/ws/sync"
        );
        assert_eq!(
            resolve_web_base_ws_url_with_default(
                "https:",
                "bevy-app.mc-remote.com",
                "",
                Some("wss://dotnet-sb.mc-remote.com/ws/sync"),
            ),
            "wss://dotnet-sb.mc-remote.com/ws/sync"
        );
        assert_eq!(
            resolve_web_base_ws_url_with_default(
                "https:",
                "bevy-app.mc-remote.com",
                "?ws=wss%3A%2F%2Foverride.example%2Fws%2Fsync",
                Some("wss://dotnet-sb.mc-remote.com/ws/sync"),
            ),
            "wss://override.example/ws/sync"
        );
        assert_eq!(
            resolve_web_base_ws_url_with_default(
                "https:",
                "bevy-app.mc-remote.com",
                "",
                Some("   "),
            ),
            "wss://bevy-app.mc-remote.com/ws/sync"
        );
    }

    #[test]
    fn resolves_native_ws_url_precedence() {
        assert_eq!(
            resolve_native_base_ws_url(Some("ws://localhost:9000/ws/sync"), Some("ws://env:5080")),
            "ws://localhost:9000/ws/sync"
        );
        assert_eq!(
            resolve_native_base_ws_url(None, Some("ws://127.0.0.1:5081/ws/sync")),
            "ws://127.0.0.1:5081/ws/sync"
        );
        assert_eq!(
            resolve_native_base_ws_url(None, Some("   ")),
            DEFAULT_NATIVE_WS_URL
        );
    }

    #[test]
    fn formats_and_validates_viewer_id() {
        let id = format_viewer_id([
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60,
            0x70, 0x80,
        ]);
        assert_eq!(id, "v_0123456789abcdef1020304050607080");
        assert!(is_valid_viewer_id(&id));
        assert!(!is_valid_viewer_id("short"));
        assert_eq!(
            append_viewer_id_query("ws://127.0.0.1:5080/ws/sync?foo=1", &id),
            format!("ws://127.0.0.1:5080/ws/sync?foo=1&viewerId={id}")
        );
    }
}
