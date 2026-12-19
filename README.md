# Minecraft Remote Bevy Webアプリ

🌐 **Language:** 日本語 | [English](README_L10N/README.en.md)

> [!NOTE]
> このリポジトリの設計文書と正本 `README.md` は日本語を一次情報（SSOT）としています。多言語版は [README_L10N/](README_L10N/README.en.md) に配置し、Issue / PR でのご自身の母国語での参加も歓迎しています。詳細は [LANGUAGE_POLICY.md](https://github.com/Naohiro2g/mc-remote-knowledge/blob/main/LANGUAGE_POLICY.md) を参照してください。

`mc-remote-bevy-app` は、マイクラリモコンの`.NET箱庭`サーバーへ `/ws/sync` で接続する Bevy（WebGL2）参加アプリです。

## 最短ローカル実行手順（3ステップ）

1. **サーバーを起動する**

   ```bash
   docker run --rm -p 5080:8080 -p 25585:25585 \
     ghcr.io/naohiro2g/mc-remote-unity-sandbox:candidate-6ce475e
   ```

2. **Bevy Webアプリをビルドして配信する**

   ```bash
   ./scripts/build-web.sh --profile wasm-release
   python3 -m http.server 8081 --directory web
   ```

3. **ブラウザで開く**

   ```text
   http://127.0.0.1:8081/?ws=ws%3A%2F%2F127.0.0.1%3A5080%2Fws%2Fsync
   ```

前提ツール、Native 開発ウィンドウの起動、操作方法、Web UI 多言語切替（`?lang=`）、性能確認用 `?perf=1`、`app-config.json` などの詳細は [docs/local-dev_ja.md](docs/local-dev_ja.md) を参照してください。
