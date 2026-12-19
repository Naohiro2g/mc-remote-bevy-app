# Minecraft Remote Bevy Web App

🌐 **Language:** [日本語](../README.md) | English

> [!NOTE]
> The canonical design documentation and root `README.md` of this repository are maintained in Japanese as the Single Source of Truth (SSOT) — see [README.md](../README.md). Multi-language participation in Issues and Pull Requests is warmly welcome. See [LANGUAGE_POLICY.md](https://github.com/Naohiro2g/mc-remote-knowledge/blob/main/LANGUAGE_POLICY.md) for the full language policy.

`mc-remote-bevy-app` is a Bevy (WebGL2) App (Participant App) for Minecraft Remote (`mc-remote`) that connects to the `.NET Sandbox` Server over `/ws/sync`.

## Quick Local Run (3 Steps)

1. **Start the server**

   ```bash
   docker run --rm -p 5080:8080 -p 25585:25585 \
     ghcr.io/naohiro2g/mc-remote-unity-sandbox:candidate-6ce475e
   ```

2. **Build and serve the Bevy Web App**

   ```bash
   ./scripts/build-web.sh --profile wasm-release
   python3 -m http.server 8081 --directory web
   ```

3. **Open in your browser**

   ```text
   http://127.0.0.1:8081/?ws=ws%3A%2F%2F127.0.0.1%3A5080%2Fws%2Fsync
   ```

For prerequisite tools, launching the Native development window, controls, 13-locale Web UI switching (`?lang=`), `?perf=1` metrics, and `app-config.json`, see [docs/local-dev_ja.md](../docs/local-dev_ja.md) (in Japanese).
