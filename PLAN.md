# Ultron Desktop — Build Plan

## Goal and users

Ultron Desktop is a local-first desktop command deck for people who want an AI assistant that can hear a request, answer, and act on their computer with consent. Phase 1 gives them a real desktop shell they can launch, navigate by keyboard, and use to inspect their runtime and move local notes. "Working" means the window runs in dev, packages as a Linux `.deb`, and its menu, shortcuts, tray, window-state, deep-link, and native file actions are wired through one typed IPC command.

## Scope

**In scope for Phase 1**

- Tauri 2 desktop shell with a React/TypeScript command deck and an animated neural orb.
- Native menus and shortcuts, tray with show/hide and quit, close-to-tray, single instance, window-state persistence, and `ultron://` deep links.
- One typed IPC command, `shell`, with three real operations: runtime status, open a local note through a native dialog, and save the transcript through a native dialog.
- Local composer commands (`/status`, `/open`, `/save`, `/theme`, `/about`, `/help`, `/clear`), command palette, light/dark themes, and a session stream.
- Unit tests on both sides, a packaged Linux build, and a real IPC round-trip test.

**Out of scope for now**

- Model calls, streaming AI replies, API-key storage, and conversation persistence (Phase 2).
- Microphone capture, wake word, speech synthesis, and a floating voice overlay (Phase 3).
- Pilot-style mouse/keyboard automation, reminders, and third-party app control (Phase 4).
- Mobile apps, cloud accounts/sync, and signed auto-updates (Phase 5). Windows and macOS installers are configured by the project but built on their own runners.

## Architecture

- **Shell:** Tauri 2 (Rust) for a small binary and OS-native menu/tray/dialog integration; no Electron.
- **Renderer:** React 19 + TypeScript + Vite, plain CSS with one token file. Fonts are bundled (`Space Grotesk` display, `Manrope` text).
- **IPC:** exactly one custom command, `shell(request)`, defined in `src-tauri/src/lib.rs` and mirrored in `src/lib/shell.ts`. Requests and responses are tagged JSON enums:
  - `{ kind: "status" }` → `{ kind: "status", status: ShellStatus }`
  - `{ kind: "openNote" }` → `{ kind: "noteOpened", note: OpenedNote }` or `{ kind: "cancelled" }`
  - `{ kind: "saveTranscript", contents, suggestedName }` → `{ kind: "transcriptSaved", path }` or `{ kind: "cancelled" }`
- **Privileged work:** all dialog and file I/O stays in Rust. Notes are limited to text extensions and 200 KiB; transcripts to 2 MiB. The frontend gets no filesystem, shell, or HTTP plugin permissions.
- **Security:** context isolation is always on (Tauri default), no remote content, capability scoped to window `main` with only event listening and deep-link reading, strict production CSP, no `withGlobalTauri`. Dialog plugin is callable only from Rust.
- **Shell behavior:** `tauri-plugin-window-state` restores size/position/maximized state; `tauri-plugin-single-instance` (with `deep-link` feature) focuses the existing window and delivers URLs; `tauri-plugin-deep-link` registers `ultron`; closing the window hides it to the tray, while tray/menu Quit sets a flag and exits cleanly.
- **Deep links:** `ultron://status`, `ultron://open`, `ultron://new`, and `ultron://help` map to the matching local command; anything else is reported without execution.
- **State:** theme and voice preferences live in localStorage; provider settings and conversations are JSON files in the app data directory, with API keys only in the OS keychain. Rust reads real runtime facts (`hostname`, OS, arch, logical CPUs, PID, app/Tauri version). No mock backend.
- **Voice:** microphone audio is captured in the renderer, encoded as 16 kHz mono WAV, and transcribed on device by a local `whisper-cli`/`whisper` binary (`ULTRON_WHISPER_BIN`, `ULTRON_WHISPER_MODEL`, or `<app data>/whisper/ggml-base.en.bin`). Spoken replies use the WebView speech synthesiser. Voice state events (`voice-state`) drive the orb in the main window and the always-on-top `orb` quick panel, which is toggled by `Cmd/Ctrl+Shift+Space` or the Voice menu/tray.
- **Phase 2 IPC:** the same `shell` command adds provider settings (`getProviderSettings`, `saveProvider`, `deleteProvider`, `setActiveProvider`), chat (`startChat`, `cancelChat`) with `chat-event` streaming events, and conversation storage (`saveConversation`, `loadConversation`, `listConversations`, `deleteConversation`). Only the Rust bridge opens network connections.
- **Guard:** `src-tauri/src/guard.rs` runs allowlisted tools (`file.search`, `file.read`, `file.write`, `clipboard.read`, `clipboard.write`, `reminder.add`, `ui.open`, `ui.type`, `ui.send`, `ui.post`, `ui.buy`, `ui.delete`). File paths are canonicalised inside user-approved folders (`guard.json`); reads run directly, while writes, clipboard changes, reminders, UI input, sends, purchases and deletes get one-time call-bound approval tickets from `approval.rs` after a preview. Runs execute sequentially with per-run cancellation and an emergency stop (`Esc` twice, Guard menu/tray), emit `guard-event` updates, and persist runs, activity (with file diffs and change records), reminders and routines as JSON in the app data directory. UI automation and clipboard use system tools (`xdotool` + `wl-clipboard`/`xclip` on Linux) and report unavailability when missing.
- **Release:** `.deb` target on Linux in Phase 1; signing and auto-update config belong in the repo but keys/certificates stay out of it. Update channel in Phase 5: signed Tauri updater manifest published with GitHub Releases.
- **Updates:** `src-tauri/src/update.rs` wraps `tauri-plugin-updater` behind the `shell` command (`checkUpdate`, `installUpdate`, `restartApp`) and emits `update-event` progress; `tauri.conf.json` pins the updater public key and requires signed updates, while `.github/workflows/release.yml` injects the release manifest endpoint per build and publishes the signed `latest.json`. The renderer shows an update prompt (`src/components/UpdatePrompt.tsx`, `src/lib/update.ts`) with progress, restart, and retry states.
- **Privacy and crash reports:** crash reports are off by default and stay on this machine (`src-tauri/src/crash.rs`, `<app data>/crashes/*.json`, capped at 20 entries; Rust panics are recorded only when enabled). `GetPrivacySettings`, `SetCrashReports`, `ReportCrash`, and `ClearCrashReports` expose them through the `shell` command; the renderer catches uncaught errors only while enabled (`src/lib/privacy.ts`) and the Privacy dialog lists stored reports with a link to `docs/PRIVACY.md`.
- **Release automation:** `.github/workflows/release.yml` builds Linux `.deb`, Windows NSIS, and macOS `.app`/`.dmg` on `v*` tags with platform signing secrets and a draft GitHub Release; `scripts/bump-version.mjs` keeps the five version fields in sync; `scripts/make-latest.mjs` writes the updater manifest from artifacts and `.sig` files; `docs/RELEASE.md` holds the release checklist and rollback steps.

## Design brief

- **Who:** knowledge workers and builders who want an assistant desk that feels like an instrument, not a chat website.
- **Job of the screen:** show that the local bridge is alive, capture the next command, and make runtime/files feel immediate.
- **Mood:** charged, precise, nocturnal.
- **Direction:** "Ember Instrument" — graphite surfaces, bone typography, one signal-vermilion accent, editorial scale, HUD micro-labels, and a living orb instead of generic cards.
- **Memorable moment:** the particle orb wakes from dormant amber to bright vermilion and spins up while the Rust bridge is working, then settles into a locked glow after success.

## Risks and assumptions

- **Assumed product name:** "Ultron", identifier `ai.ultron.desktop`, URL scheme `ultron`, because the reference product is OpenUltron. Change these in `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json` together.
- **Assumed platform:** Linux packaging is verified here (`.deb`); Windows/macOS bundles need native runners, and signing/notarisation need secrets that are not present.
- **No fake assistant:** free text in Phase 1 returns an explicit "model not connected yet" notice; no canned AI reply is generated.
- **Browser preview limitation:** the Vite preview has no Tauri bridge, so native actions report "desktop bridge unavailable" there. Real IPC is verified in the packaged/dev desktop app and with Tauri's mock IPC runtime.
- **Tray lifecycle:** close hides to tray; Quit from menu or tray exits. Users who expect close-to-quit can change this in `on_window_event`.
- **Deep-link registration:** the `.deb` desktop entry declares `x-scheme-handler/ultron`; cold-start handling is tested with a URL argument. A real desktop click-through is not testable headless.
- **Secrets:** Phase 2 stores provider keys in the OS keychain; none are needed in Phase 1.
- **No stock imagery:** the orb and all decorative graphics are code (Canvas/SVG), matching the product's instrument character.

## Phase 1: Desktop shell and Ember Instrument deck

Goal: a launchable, keyboard-complete Ultron desktop shell with real local capabilities and a packaged build.

- [x] Tauri 2 project, window, strict capability/CSP, icons, and single-instance tray lifecycle
- [x] Native menus with working shortcuts: New Session, Open Note, Save Transcript, Command Palette, Toggle Appearance, Focus Composer, About, fullscreen/zoom, Quit
- [x] One typed `shell` IPC command for runtime status, native open-note dialog, and native save-transcript dialog, with Rust validation and tests
- [x] Command deck UI with neural orb, composer, quick actions, stream cards, command palette, about dialog, responsive layout, light/dark themes, reduced-motion fallback
- [x] Window-state persistence, close-to-tray, tray actions, and `ultron://` deep-link handling
- [x] `npm run build`, frontend tests, Rust tests (including mock IPC round-trip), and `npm run tauri build` producing a `.deb`

Acceptance: the user can launch Ultron, use menus or `/status`, `/open`, `/save` to see real runtime facts and move a local note through native dialogs, switch themes, reopen the window from the tray, and install the generated `.deb`.

## Phase 2: Local assistant core

Goal: real model-backed conversation on the user's machine.

- [x] Provider settings for Ollama and OpenAI-compatible endpoints; keys in OS keychain
- [x] Streaming chat with stop, retry, error states, and conversation persistence
- [x] Orb states driven by real request phases; transcript export includes replies
- [x] Tool-call approval model defined and tested before any tool ships

Acceptance: the user configures a local or hosted model and gets a real streamed answer that survives restart.

## Phase 3: Voice and presence

Goal: hands-free interaction with an honest voice state.

- [x] Push-to-talk and optional wake word with on-device speech-to-text
- [x] Spoken replies, mute/stop controls, and visible microphone state
- [x] Global quick-panel shortcut and compact always-on-top orb window
- [x] Voice states feed the orb without simulated audio

Acceptance: the user can speak a request, see and hear a real reply, and stop playback from keyboard or tray.

## Phase 4: Guarded actions

Goal: useful computer actions with consent at the point of change.

- [x] File/search/clipboard tools behind an allowlist and visible activity log
- [x] Pilot-style UI automation that previews each step and requires approval before send/post/buy/delete
- [x] Global emergency stop (Esc twice) and per-action cancellation
- [x] Reminders and routine runner stored locally

Acceptance: a user can approve a multi-step action, watch it run, cancel it, and review exactly what changed.

## Phase 5: Release and updates

Goal: signed, updatable installers on every desktop platform.

- [x] Windows NSIS and macOS `.dmg`/`.app` builds in CI with platform signing secrets
- [x] Tauri updater with signed `latest.json` on a release channel and in-app update prompt
- [x] Crash reporting opt-in and privacy page
- [x] Release checklist with rollback and version bump automation

Acceptance: an installed build updates to a newer signed release, and a failed update leaves the working version intact.
