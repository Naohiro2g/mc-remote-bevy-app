//! `/ws/sync` JSON messages following `Naohiro2g/mc-remote-unity-sandbox` @ `6ce475e`.

use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBounds {
    pub min: [i32; 3],
    pub max: [i32; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBlockState {
    #[serde(default, deserialize_with = "deserialize_lenient_bool")]
    pub snowy: bool,
    #[serde(default, deserialize_with = "deserialize_lenient_bool")]
    pub unstable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncBlock {
    pub block_id: String,
    #[serde(default)]
    pub state: Option<SyncBlockState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRegion {
    pub bounds: SyncBounds,
    pub block: SyncBlock,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveStream {
    pub stream_id: String,
    pub dimension: String,
    pub origin: [i32; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldConstantsPayload {
    pub y_min: Option<i32>,
    pub y_max: Option<i32>,
    pub y_sea: Option<i32>,
    pub y_ground: Option<i32>,
    pub y_cloud: Option<i32>,
    pub y_steve_min: Option<i32>,
    pub y_steve_max: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotPayload {
    pub world_epoch: i64,
    pub seq: i64,
    #[serde(default)]
    pub world_constants: Option<WorldConstantsPayload>,
    #[serde(default)]
    pub regions: Vec<SyncRegion>,
    #[serde(default)]
    pub active_stream: Option<ActiveStream>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockDeltaPayload {
    pub world_epoch: i64,
    pub seq: i64,
    #[serde(default, deserialize_with = "deserialize_lenient_string")]
    pub stream_id: String,
    pub bounds: SyncBounds,
    pub block: SyncBlock,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPayload {
    pub world_epoch: i64,
    pub seq: i64,
    #[serde(default, deserialize_with = "deserialize_lenient_string")]
    pub stream_id: String,
    #[serde(default, deserialize_with = "deserialize_lenient_string")]
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamUpdatedPayload {
    #[serde(default)]
    pub active_stream: Option<ActiveStream>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResultPayload {
    pub approved: bool,
    #[serde(default, deserialize_with = "deserialize_lenient_string")]
    pub pair_code: String,
    #[serde(default, deserialize_with = "deserialize_lenient_string")]
    pub reason: String,
    #[serde(default)]
    pub remaining_attempts: i32,
    #[serde(default)]
    pub active_stream: Option<ActiveStream>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPosePayload {
    pub pose_seq: i64,
    #[serde(default)]
    pub has_pos: bool,
    #[serde(default)]
    pub pos: Option<[f64; 3]>,
    #[serde(default)]
    pub has_rotation: bool,
    #[serde(default)]
    pub yaw: Option<f64>,
    #[serde(default)]
    pub pitch: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerMessage {
    Snapshot(SnapshotPayload),
    BlockDelta(BlockDeltaPayload),
    Chat(ChatPayload),
    StreamUpdated(StreamUpdatedPayload),
    PairResult(PairResultPayload),
    PlayerPose(PlayerPosePayload),
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClientMessage<'a> {
    #[serde(rename_all = "camelCase")]
    Resync { viewer_id: &'a str },
    #[serde(rename_all = "camelCase")]
    ApprovePair {
        viewer_id: &'a str,
        pair_code: &'a str,
    },
    #[serde(rename_all = "camelCase")]
    Chat {
        viewer_id: &'a str,
        message: &'a str,
    },
    #[serde(rename_all = "camelCase")]
    PlayerPose {
        viewer_id: &'a str,
        pose_seq: i64,
        pos: [f64; 3],
        yaw: f64,
        pitch: f64,
    },
}

pub const MAX_CHAT_CHARS: usize = 160;

/// Strips line breaks, trims outer whitespace, and caps length at [`MAX_CHAT_CHARS`] Unicode scalars.
pub fn sanitize_chat_message(raw: &str) -> Option<String> {
    let cleaned: String = raw.chars().filter(|&c| c != '\r' && c != '\n').collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_CHAT_CHARS).collect())
}

/// Applies clipboard paste text onto an existing chat draft, completing `/mcremote pair ` when appropriate.
pub fn apply_paste_to_chat(current: &str, pasted: &str) -> Option<String> {
    let cleaned = sanitize_chat_message(pasted)?;
    let combined = if current.eq_ignore_ascii_case("/mcremote pair ") && !cleaned.starts_with('/') {
        format!("{current}{cleaned}")
    } else {
        cleaned
    };
    Some(combined.chars().take(MAX_CHAT_CHARS).collect())
}

pub fn format_pair_result_ja(res: &PairResultPayload) -> String {
    if res.approved {
        return format!("[ペアリング] 承認しました ({})", res.pair_code);
    }
    let detail = match res.reason.as_str() {
        "pair_expired" => "コードの有効期限が切れています",
        "rate_limited" => "試行回数の上限に達しました（しばらく待ってください）",
        "invalid_pair_code_format" => "コード形式が正しくありません (NNN-NNN)",
        "pair_not_found" => "一致するペアリングコードが見つかりません",
        other if !other.is_empty() => other,
        _ => "承認できませんでした",
    };
    if res.remaining_attempts > 0 {
        format!("[ペアリング] {detail} (残り{}回)", res.remaining_attempts)
    } else {
        format!("[ペアリング] {detail}")
    }
}

pub fn format_pair_result_en(res: &PairResultPayload) -> String {
    if res.approved {
        return format!("[Pairing] Approved ({})", res.pair_code);
    }
    let detail = if res.reason.is_empty() {
        "rejected"
    } else {
        res.reason.as_str()
    };
    if res.remaining_attempts > 0 {
        format!(
            "[Pairing] Failed: {detail} ({} attempts left)",
            res.remaining_attempts
        )
    } else {
        format!("[Pairing] Failed: {detail}")
    }
}

/// Parses a single `/ws/sync` server JSON text frame without failing on unknown message `type`s.
pub fn parse_server_message(raw: &str) -> Result<ServerMessage, serde_json::Error> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let msg_type = value
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();

    match msg_type.as_str() {
        "snapshot" => Ok(ServerMessage::Snapshot(serde_json::from_value(value)?)),
        "blockDelta" => Ok(ServerMessage::BlockDelta(serde_json::from_value(value)?)),
        "chat" => Ok(ServerMessage::Chat(serde_json::from_value(value)?)),
        "streamUpdated" => Ok(ServerMessage::StreamUpdated(serde_json::from_value(value)?)),
        "pairResult" => Ok(ServerMessage::PairResult(serde_json::from_value(value)?)),
        "playerPose" => Ok(ServerMessage::PlayerPose(serde_json::from_value(value)?)),
        _ => Ok(ServerMessage::Unknown(msg_type)),
    }
}

fn deserialize_lenient_bool<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum BoolOrStr {
        Bool(bool),
        Str(String),
        Null,
    }

    match BoolOrStr::deserialize(deserializer)? {
        BoolOrStr::Bool(b) => Ok(b),
        BoolOrStr::Str(s) => Ok(s.eq_ignore_ascii_case("true")),
        BoolOrStr::Null => Ok(false),
    }
}

fn deserialize_lenient_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_snapshot_from_display_sync_hub_format() {
        let json = r#"{
            "type": "snapshot",
            "worldEpoch": 2,
            "seq": 14,
            "worldConstants": {
                "yMin": -64, "yMax": 319, "ySea": 62, "yGround": 63,
                "yCloud": 192, "ySteveMin": -64, "ySteveMax": 320
            },
            "regions": [
                {
                    "bounds": { "min": [100, 63, 100], "max": [102, 65, 102] },
                    "block": { "block_id": "minecraft:gold_block", "state": {} }
                },
                {
                    "bounds": { "min": [100, 62, 100], "max": [100, 62, 100] },
                    "block": { "block_id": "minecraft:grass_block", "state": { "snowy": "true" } }
                }
            ],
            "activeStream": {
                "streamId": "stream_1",
                "dimension": "minecraft:overworld",
                "origin": [100, 0, 100]
            }
        }"#;

        let msg = parse_server_message(json).expect("snapshot should parse");
        match msg {
            ServerMessage::Snapshot(s) => {
                assert_eq!(s.world_epoch, 2);
                assert_eq!(s.seq, 14);
                assert_eq!(s.regions.len(), 2);
                assert_eq!(s.regions[0].block.block_id, "minecraft:gold_block");
                assert!(s.regions[1].block.state.as_ref().is_some_and(|st| st.snowy));
                assert_eq!(
                    s.active_stream.as_ref().map(|a| a.origin),
                    Some([100, 0, 100])
                );
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn parses_block_delta_top_level_bounds_and_block() {
        let json = r#"{
            "type": "blockDelta",
            "worldEpoch": 1,
            "seq": 7,
            "streamId": "s1",
            "bounds": { "min": [101, 63, 101], "max": [103, 66, 103] },
            "block": { "block_id": "minecraft:tnt", "state": { "unstable": true } }
        }"#;

        let msg = parse_server_message(json).expect("blockDelta should parse");
        match msg {
            ServerMessage::BlockDelta(d) => {
                assert_eq!(d.world_epoch, 1);
                assert_eq!(d.seq, 7);
                assert_eq!(d.bounds.min, [101, 63, 101]);
                assert_eq!(d.bounds.max, [103, 66, 103]);
                assert_eq!(d.block.block_id, "minecraft:tnt");
                assert!(d.block.state.as_ref().is_some_and(|st| st.unstable));
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn parses_pair_result_with_null_reason() {
        let json = r#"{
            "type": "pairResult",
            "approved": true,
            "pairCode": "123-456",
            "reason": null,
            "remainingAttempts": 5,
            "activeStream": {
                "streamId": "stream_1",
                "dimension": "minecraft:overworld",
                "origin": [0, 0, 0]
            }
        }"#;
        let msg = parse_server_message(json).expect("pairResult with null reason should parse");
        match msg {
            ServerMessage::PairResult(p) => {
                assert!(p.approved);
                assert_eq!(p.reason, "");
                assert_eq!(p.pair_code, "123-456");
            }
            other => panic!("unexpected variant: {other:?}"),
        }
    }

    #[test]
    fn ignores_unknown_message_types_safely() {
        let json = r#"{"type":"futureFeature","payload":123}"#;
        let msg = parse_server_message(json).expect("unknown type should not fail");
        assert_eq!(msg, ServerMessage::Unknown("futureFeature".into()));
    }

    #[test]
    fn serializes_client_resync_message() {
        let msg = ClientMessage::Resync {
            viewer_id: "v_0123456789abcdef0123456789abcdef",
        };
        let raw = serde_json::to_string(&msg).expect("serialize resync");
        assert_eq!(
            raw,
            r#"{"type":"resync","viewerId":"v_0123456789abcdef0123456789abcdef"}"#
        );
    }

    #[test]
    fn serializes_player_pose_and_sanitizes_chat_and_pair_messages() {
        let pose = ClientMessage::PlayerPose {
            viewer_id: "v_abc",
            pose_seq: 7,
            pos: [100.5, 63.0, 114.5],
            yaw: -180.0,
            pitch: 8.0,
        };
        let raw = serde_json::to_string(&pose).expect("serialize playerPose");
        assert_eq!(
            raw,
            r#"{"type":"playerPose","viewerId":"v_abc","poseSeq":7,"pos":[100.5,63.0,114.5],"yaw":-180.0,"pitch":8.0}"#
        );

        let long_ja = "あ".repeat(170);
        let sanitized = sanitize_chat_message(&format!("  {long_ja}\r\n")).unwrap();
        assert_eq!(sanitized.chars().count(), MAX_CHAT_CHARS);
        assert_eq!(sanitize_chat_message("  \r\n "), None);

        assert_eq!(
            apply_paste_to_chat("/mcremote pair ", "123-456\n"),
            Some("/mcremote pair 123-456".to_owned())
        );
        assert_eq!(
            apply_paste_to_chat("/mcremote pair ", "/mcremote pair 654-321"),
            Some("/mcremote pair 654-321".to_owned())
        );

        let ok_res = PairResultPayload {
            approved: true,
            pair_code: "123-456".into(),
            reason: String::new(),
            remaining_attempts: 5,
            active_stream: None,
        };
        assert_eq!(
            format_pair_result_ja(&ok_res),
            "[ペアリング] 承認しました (123-456)"
        );

        let fail_res = PairResultPayload {
            approved: false,
            pair_code: "000-000".into(),
            reason: "pair_expired".into(),
            remaining_attempts: 3,
            active_stream: None,
        };
        assert_eq!(
            format_pair_result_ja(&fail_res),
            "[ペアリング] コードの有効期限が切れています (残り3回)"
        );
    }

    #[test]
    fn parses_unknown_block_id_and_extra_state_fields_in_snapshot_and_delta() {
        let snap_raw = r#"{
            "type": "snapshot",
            "worldEpoch": 3,
            "seq": 10,
            "regions": [
                {
                    "bounds": { "min": [90, 63, 90], "max": [92, 64, 92] },
                    "block": {
                        "block_id": "minecraft:cherry_planks",
                        "state": { "facing": "north", "waterlogged": false, "lit": true }
                    }
                },
                {
                    "bounds": { "min": [93, 63, 93], "max": [93, 63, 93] },
                    "block": { "block_id": "minecraft:copper_bulb", "state": null }
                }
            ]
        }"#;
        let ServerMessage::Snapshot(snap) = parse_server_message(snap_raw).expect("parse snapshot")
        else {
            panic!("expected Snapshot");
        };
        assert_eq!(snap.regions.len(), 2);
        assert_eq!(snap.regions[0].block.block_id, "minecraft:cherry_planks");
        assert_eq!(snap.regions[1].block.block_id, "minecraft:copper_bulb");

        let delta_raw = r#"{
            "type": "blockDelta",
            "worldEpoch": 3,
            "seq": 11,
            "streamId": "stream-1",
            "bounds": { "min": [95, 65, 95], "max": [96, 65, 96] },
            "block": {
                "block_id": "minecraft:oak_stairs",
                "state": { "half": "top", "shape": "straight", "age": 2, "unstable": true }
            }
        }"#;
        let ServerMessage::BlockDelta(delta) =
            parse_server_message(delta_raw).expect("parse blockDelta")
        else {
            panic!("expected BlockDelta");
        };
        assert_eq!(delta.block.block_id, "minecraft:oak_stairs");
        assert!(delta.block.state.as_ref().is_some_and(|st| st.unstable));

        let delta_no_state_raw = r#"{
            "type": "blockDelta",
            "worldEpoch": 3,
            "seq": 12,
            "bounds": { "min": [97, 65, 97], "max": [97, 65, 97] },
            "block": { "block_id": "minecraft:amethyst_block" }
        }"#;
        let ServerMessage::BlockDelta(delta_no_state) =
            parse_server_message(delta_no_state_raw).expect("parse blockDelta without state")
        else {
            panic!("expected BlockDelta");
        };
        assert_eq!(delta_no_state.block.block_id, "minecraft:amethyst_block");
        assert!(delta_no_state.block.state.is_none());
    }
}
