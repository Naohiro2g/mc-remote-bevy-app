# ローカル開発・比較手順（Slice 0〜5）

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

### 操作方法（Slice 2〜5）

- **視線**: 3D 画面クリックで Pointer Lock 開始、`Esc` で解除
- **移動**: `W` / `A` / `S` / `D` または矢印キー、`Space` でジャンプ、`R` で初期位置へ戻る
- **飛行**: `Space×2` で飛行開始（`Space` 上昇、`Shift` 下降）、`Shift×2` で歩行へ戻る
- **チャット / ペアリング**: `T` / `/` / `Enter`（または Web の `入力補助` ボタン）でチャット欄へ移動、日本語 IME 確定後に `Enter` で送信、`Esc` で 3D 画面へ戻る（`/mcremote pair NNN-NNN` で Scratch / Python クライアントを承認可能）
- **`playerPose` 同期**: 歩行・視線変更は最大 20 Hz で `.NET箱庭` サーバーへ通知され、`player.getPos` / `getPose` / `getDirection` に反映されます。クライアントからの `setPos` / `setPose` / `setDirection` は即座に Bevy 側へ反映され、`poseSeq` により巻き戻りを防ぎます
- **座標 HUD 切替**: `Q×2` で `脚 L` と `照準 +`（16m 以内ブロックのセル＋ダーク枠線）を切替
- **Web HUD ボタン**: 速度切替（×1 / ×2）、`タッチ:ON/OFF`（モバイル準拠の仮想 D-pad・ジャンプ/飛行/下降・ドラッグ視点回転、タッチ端末では既定 ON）、`影:ON/OFF`（低スペック端末向けに太陽/月のシャドウマップ生成を切替、`?shadows=0|1` で初期値指定・`localStorage` に保存）、個人版の昼夜時刻スライダー（`0〜23999` tick、既定で 20 ticks/秒進行・一時停止/再開・`朝`/`昼`/`夕`/`夜`プリセット、太陽/月と夜間の `sea_lantern` 発光）、距離フォグ（`フォグ:ON/OFF`・開始/終了スライダー既定 `160–300m`、`?fog=off` または `?fog=start,end` で初期値指定）、`再同期`、`全画面`、`初期位置`、区画 `0〜24`（5×5）ワープ、`直前のブロックへ`、`発光:ON/OFF`、操作ガイド折りたたみ、`たたむ/ひらく`
- **Native 開発窓ショートカット**: 数字 `0〜8`（区画ワープ）、`L`（直前のブロックへ）、`V`（速度切替）、`H`（配置ハイライト切替）、`G`（影 ON/OFF 切替、`--shadows 0|1` 対応）、`F`（距離フォグ ON/OFF 切替、`--fog` 対応）、`P`（昼夜進行の一時停止/再開）、`[` / `]`（時刻 `-1000` / `+1000` tick）、`T` / `/`（ASCII チャット・ペアリング入力）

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

### 接続先の既定値（`app-config.json`）、性能計測（`?perf=1`）、Web UI 多言語切替（`?lang=`）

- **接続先の優先順位**: `?ws=` クエリパラメータ > `./app-config.json` の `defaultWsUrl` > 開いたページの `<ws|wss>://<host>/ws/sync`
  - 配信環境に合わせて `web/app-config.json`（例: `{ "defaultWsUrl": "wss://unity-app.mc-remote.com/ws/sync" }`）を配置すると、`?ws=` 無しの URL でも別ホストの `/ws/sync` を既定接続先として利用できます（任意。404 の場合は従来通り同ホスト `/ws/sync` を使用）。
- **性能計測表示**: URL に `?perf=1` を付けると右上に `FPS / frame ms / box entities / blocks / load time` バッジが表示され、ブラウザの DevTools コンソールから `window.__mcRemotePerf` でも直近のロード時間・フレーム計測値を参照できます。
- **Web UI 多言語切替（13言語）**: 右上 HUD の `🌐 Language` ドロップダウン（`web/i18n/` 配下の `ja`, `ja-Hira`, `en`, `it`, `es`, `fr`, `de`, `nl`, `sv`, `pt-BR`, `hi`, `zh-TW`, `zh-CN`）からリロード無しで即時切替できます。
  - **決定の優先順位**: `?lang=` クエリパラメータ（例: `?lang=hi`） > `mc_remote_lang` Cookie > `localStorage`（`mc_remote_lang` / `mc_remote_bevy_lang_v1`） > ブラウザ言語設定（`navigator.languages` / `navigator.language`） > 既定値（`en`）。言語切替 UI を操作したときのみ `mc_remote_lang` Cookie（`*.mc-remote.com` では `Domain=.mc-remote.com; Path=/; Max-Age=31536000; SameSite=Lax; Secure`、LAN／ローカルでは `Domain` なし）と `localStorage` へ保存されます。
  - 翻訳キーの整合性は `python3 scripts/check-i18n.py` で検証でき、公開アーカイブ（`bevy-app-web.zip`）には `i18n/*.json` が同梱されます（Native 開発窓は従来通り ASCII 英語表示です）。

## 4. `Unity Webアプリ` と意図的に分けた箇所と理由（Slice 0〜2, 5）

1. **座標系の符号反転を行わない（`crates/sync-core/src/coords.rs`）**:
   - Unity は左手系 Y-up のため `DemoCoordinates` で Z 軸を反転しているが、Bevy は Minecraft と同じ右手系 Y-up（`+X` 東・`+Y` 上・`-Z` 北）のため、座標を符号反転なしでそのまま使用する。
2. **起動時の箱メッシュ・テクスチャ生成方式（`crates/bevy-app/src/mesh.rs` / `palette.rs`）**:
   - `Unity Webアプリ` は実行時に `PrimitiveType.Cube` の複製メッシュへ UV を書き換えているが、Bevy 版では整数サイズ `(sx, sy, sz)` をキーにカスタム UV メッシュを `BoxMeshCache` で共有し、自作プロシージャル画像（OFL/MIT 潔白、Mojang 素材不使用）の `Repeat` サンプラーで 1 ブロック単位の縁取りを再現する。
3. **非同期ランタイムの非導入（`crates/bevy-app/src/transport.rs`）**:
   - Native では `tokio` を使わず専用 `std::thread` + `tungstenite` + `mpsc`、Web では `web_sys::WebSocket` のみを薄い共通インターフェース裏に閉じ込めることで、Wasm 依存の衝突とバイナリ肥大化を抑えている。
4. **Web HUD に薄い HTML/DOM オーバーレイを採用（`web/index.html` / `crates/bevy-app/src/hud_bridge.rs`）**:
   - 日本語フォント（Noto Sans CJK JP）を Wasm 側へ同梱する前の Slice 5 先行実装段階でもブラウザ標準フォントでくっきり日本語表示・700px 狭幅レスポンシブ配置を実現でき、後の Slice 3 の IME 対応 `<input>` とも統一できるため、Web HUD は DOM 層へ分離した（Native 開発窓は ASCII の Bevy UI を使用）。
5. **FOV と軸ガイドの維持（`crates/bevy-app/src/scene.rs`）**:
   - カメラ画角は Bevy のデフォルト `PerspectiveProjection`（縦 45°）をそのまま使用し、軸ガイドも Slice 1 の構成を維持している。
