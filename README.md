# Ultron Desktop

A local-first desktop command deck: a Tauri 2 shell with a React 19 deck, a neural orb, native dialogs, and (Phase 2) a local assistant core that talks to Ollama or any OpenAI-compatible endpoint.

## Requirements

- Node.js 22.12+ and npm
- Rust 1.90+ with cargo
- Tauri 2 Linux prerequisites: GTK 3 dev, WebKitGTK 4.1 dev, librsvg2 dev, libayatana-appindicator3 dev, libxdo dev, libssl dev, pkg-config
- A model provider, optional: [Ollama](https://ollama.com) on `http://127.0.0.1:11434` or an OpenAI-compatible API

## Run and build

Ultron is a desktop application: the UI runs inside a native Tauri window, not a browser. `npm run dev` only serves the UI for browser preview; the commands below open the real desktop window and build installers.

```sh
npm install
npm run desktop:dev  # full desktop app with hot reload (needs the Tauri CLI)
npm run desktop:build   # native installer in src-tauri/target/release/bundle/
npm run check        # TypeScript type check
npm test             # Vitest unit tests
npm run build        # type check + production frontend bundle in dist/
```

The desktop scripts use the Rust Tauri CLI (`cargo tauri`). Install it once with:

```sh
cargo install tauri-cli --version "^2" --locked
```

`npm run tauri dev` / `npm run tauri build` work too when the npm `@tauri-apps/cli` binary runs on your machine. Bundles are platform-specific: Linux `.deb` (`src-tauri/tauri.conf.json`), Windows NSIS `.exe` and `.msi` (`src-tauri/tauri.windows.conf.json`), macOS `.app` and `.dmg` (`src-tauri/tauri.macos.conf.json`).

On Windows, install Visual Studio Build Tools 2022 with the "Desktop development with C++" workload, Rust via rustup, and WebView2 Runtime (included on Windows 11); the first `npm run desktop:dev` compiles the Rust shell for several minutes before the window opens. If `cargo` is not recognized, add `%USERPROFILE%\.cargo\bin` to your PATH and restart the terminal.

## Model providers

Open **Providers** from the top bar or type `/providers`. Add a provider, choose Ollama or OpenAI-compatible, set the base URL and model, optionally paste an API key, and make it active.

- Ollama defaults to `http://127.0.0.1:11434` and streams through `/api/chat`.
- OpenAI-compatible providers use `<baseUrl>/chat/completions` (for example `https://api.openai.com/v1` or a local vLLM/LM Studio endpoint).
- API keys go to the OS keychain (macOS Keychain, Windows Credential Manager, Linux Secret Service). They are never written to disk or returned to the UI.
- Provider settings and conversations are stored as JSON under the app data directory, so chats survive a restart.

If no provider is configured, plain text in the composer explains how to add one instead of making a network request.

## Voice and presence

- **Talk** in the composer (or Voice › Push to Talk, `Cmd/Ctrl+Shift+V`) records from the microphone until you stop or pause; **Wake word** keeps listening in short local chunks for "Ultron" / "Hey Ultron".
- Speech-to-text runs on this machine through whisper.cpp. Install `whisper-cli` (or `whisper`) on `PATH` and place a ggml model at `<app data>/whisper/ggml-base.en.bin`, or set `ULTRON_WHISPER_BIN` and `ULTRON_WHISPER_MODEL`. Without them the UI says transcription is unavailable instead of sending audio anywhere.
- Replies are read aloud with the system speech synthesiser; toggle **Speak replies**, **Mute** (`Cmd/Ctrl+Shift+U`), or stop playback with **Esc**, Voice › Stop Speaking (`Cmd/Ctrl+Shift+X`), or the tray.
- The compact always-on-top orb quick panel is toggled with `Cmd/Ctrl+Shift+Space`, Voice › Quick Panel, or the tray.

## Guarded actions

- Open **Guarded actions** from the top bar, the quick actions, Guard › Guarded Actions… (`Cmd/Ctrl+Shift+G`), or the shield icon. Build a multi-step action from the allowlisted tools, then **Preview steps**: read-only steps run directly, while local changes, clipboard writes, reminders, UI typing, send/post/buy and delete steps wait for **Approve & run**.
- File and search tools only touch folders on the allowlist (the workspace folder by default; add or remove folders on the Folders tab). Paths with `..` or outside allowed roots are refused. UI automation needs `xdotool` and clipboard access needs `wl-clipboard` or `xclip` on Linux; missing tools are reported instead of silently skipped.
- Watch each step run, **Cancel action** mid-run, or use **Emergency stop** (Esc twice, Guard › Emergency Stop, or the tray). The Activity tab records every run with file diffs, clipboard text, reminder details and UI actions.
- **Reminders** and **Routines** stay on this computer in the app data folder; running a routine uses the same preview and approval flow.

## Slash commands

`/status`, `/open`, `/save`, `/theme`, `/about`, `/help`, `/clear`, `/providers`

Plain text sends a chat message to the active provider. While a reply streams you can stop it; failed or stopped turns can be retried. `/save` exports the session transcript, including assistant replies.

## Updates and privacy

- **Check for updates**: Help › Check for Updates… runs a manual check (an automatic check also runs once at startup when the bridge is online). The update banner shows download progress, a restart button when the signed update is installed, and retry/dismiss on errors. Signed updates come from the release manifest configured at build time (`latest.json` on GitHub Releases); without a configured endpoint the app reports that updates are not configured.
- **Privacy**: open the Privacy dialog from the lock icon in the top bar or Help › Privacy…. Crash reports are **off by default**; when enabled, uncaught renderer errors and Rust panics are written only to `<app data>/crashes/` (newest 20 kept) and are never uploaded. Stored reports are listed in the dialog and can be cleared there. The full policy is in `docs/PRIVACY.md`.
- **Release automation**: `.github/workflows/release.yml` builds Linux `.deb`, Windows NSIS installers, and macOS `.app`/`.dmg` bundles on `v*` tags (or manual dispatch), signs them with repository secrets, and creates a draft GitHub Release with the updater manifest. `npm run version:bump -- 0.2.0` updates all five version fields, and `npm run release:manifest -- ...` writes `latest.json` from artifacts and `.sig` files. See `docs/RELEASE.md` for secrets, verification, rollback, and the per-release checklist.

## Privacy and safety

- Network calls only go to the provider you configure, and only from the Rust bridge.
- Microphone audio is transcribed locally and is never uploaded; voice preferences stay in localStorage.
- Tool calls go through `src-tauri/src/approval.rs`: unknown tools are denied by default, read-only allowlisted tools are auto-approved, and mutating or external actions require a one-time, call-bound, expiring approval ticket. Guarded runs, activity, reminders and routines are JSON files in the app data folder and never leave the machine.
- Crash reporting is opt-in, local-only, and off by default; see `docs/PRIVACY.md`.

## Project layout

- `src/` — React UI, command parsing, transcript export, provider/chat bridge (`src/lib/shell.ts`, `src/lib/chat.ts`), voice, guard, update prompt and privacy helpers
- `src-tauri/src/` — typed `shell` IPC command, providers/keychain, streaming chat, conversation store, menu/tray/deep-link, voice, approval model, guarded action runner, updater and crash modules (`update.rs`, `crash.rs`)
- `scripts/` — `bump-version.mjs` and `make-latest.mjs` release helpers
- `docs/` — privacy policy (`PRIVACY.md`) and release guide (`RELEASE.md`)
- `.github/workflows/` — CI and cross-platform release workflow (`release.yml`)
- `PLAN.md` — phased roadmap and acceptance criteria
