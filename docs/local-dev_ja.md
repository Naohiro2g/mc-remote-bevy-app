# ローカル開発・比較手順（Slice 0〜1）

この文書は、`mc-remote-bevy-app` を手元でビルド・起動し、`.NET箱庭` のサーバーおよび `Unity Webアプリ` と横並びで確認するための手順です。

## 前提ツール

- Rust `1.100.0`（`rust-toolchain.toml` により自動選択、`wasm32-unknown-unknown` ターゲット含む）
- `wasm-bindgen-cli`（`Cargo.lock` 記載の `wasm-bindgen` と同一バージョン）
- 任意: `wasm-opt`（`binaryen`、`wasm-release` プロファイル時のサイズ最適化用）
- `.NET箱庭` サーバー起動用: Docker（公開 image `ghcr.io/naohiro2g/mc-remote-unity-sandbox:candidate-6ce475e`）

## 1. `.NET箱庭` サーバーをローカル起動する

公開 image を 1 コマンドで起動すると、`.NET箱庭` サーバー（TCP `25585`、`/ws/sync` on `5080`）と `Unity Webアプリ`（`http://127.0.0.1:5080/`）が立ち上がります。

```bash
docker run --rm -p 5080:8080 -p 25585:25585 \
  ghcr.io/naohiro2g/mc-remote-unity-sandbox:candidate-6ce475e
```

確認後、`http://127.0.0.1:5080/` をブラウザで開くと `Unity Webアプリ` が表示されます。

## 2. テストと Native 起動（開発用）

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p sync-core

# 既定の接続先は ws://127.0.0.1:5080/ws/sync
cargo run -p bevy-app
# 接続先を変える場合:
MC_REMOTE_APP_WS_URL=ws://127.0.0.1:5080/ws/sync cargo run -p bevy-app
# または引数で指定:
cargo run -p bevy-app -- --ws ws://127.0.0.1:5080/ws/sync
```

## 3. Bevy Webアプリ（WebGL2）をビルドして開く

```bash
./scripts/build-web.sh --profile wasm-release
python3 -m http.server 8081 --directory web
```

ブラウザで以下を開くと、`127.0.0.1:5080` の `.NET箱庭` サーバーへ `/ws/sync` 接続し、`Unity Webアプリ`（`http://127.0.0.1:5080/`）と横並びで同一世界を描画できます。

```text
http://127.0.0.1:8081/?ws=ws%3A%2F%2F127.0.0.1%3A5080%2Fws%2Fsync
```

※ `viewerId` は `localStorage` の `mc_remote_bevy_viewer_id_v1` に保存されるため、`Unity Webアプリ`（`mc_remote_unity_viewer_id_v1`）と同一ブラウザ上で競合しません。

## 4. `Unity Webアプリ` と意図的に分けた箇所と理由（Slice 0〜1）

1. **座標系の符号反転を行わない（`crates/sync-core/src/coords.rs`）**:
   - Unity は左手系 Y-up のため `DemoCoordinates` で Z 軸を反転しているが、Bevy は Minecraft と同じ右手系 Y-up（`+X` 東・`+Y` 上・`-Z` 北）のため、座標を符号反転なしでそのまま使用する。
2. **起動時の箱メッシュ・テクスチャ生成方式（`crates/bevy-app/src/mesh.rs` / `palette.rs`）**:
   - `Unity Webアプリ` は実行時に `PrimitiveType.Cube` の複製メッシュへ UV を書き換えているが、Bevy 版では整数サイズ `(sx, sy, sz)` をキーにカスタム UV メッシュを `BoxMeshCache` で共有し、自作プロシージャル画像（OFL/MIT 潔白、Mojang 素材不使用）の `Repeat` サンプラーで 1 ブロック単位の縁取りを再現する。
3. **非同期ランタイムの非導入（`crates/bevy-app/src/transport.rs`）**:
   - Native では `tokio` を使わず専用 `std::thread` + `tungstenite` + `mpsc`、Web では `web_sys::WebSocket` のみを薄い共通インターフェース裏に閉じ込めることで、Wasm 依存の衝突とバイナリ肥大化を抑えている。
