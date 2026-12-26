# Ultron Privacy

Ultron is a local-first desktop command deck. This page explains what stays on your computer, what leaves it, and how to control both. The same summary is available in the app from the lock icon in the top bar or Help › Privacy….

## Summary

- Ultron has no analytics, telemetry or advertising, and no Ultron account or cloud service.
- Conversations, provider settings, Guard activity, reminders, routines and allowed folders are stored as files on this computer.
- Model provider API keys are stored in your operating system keychain, never in plain text files.
- Network requests go only to the model provider you configure and, when a build has an update channel, to its signed release manifest.
- Crash reports are **off by default**. If you opt in, crash details are saved locally and are never uploaded automatically.

## What stays on this device

| Data | Where | Notes |
| --- | --- | --- |
| Conversations and transcripts | App data folder | JSON files; delete them by clearing chats or removing the folder |
| Provider settings (name, base URL, model) | App data folder | API keys are not included |
| Provider API keys | OS keychain (macOS Keychain, Windows Credential Manager, Linux Secret Service) | Removing a provider deletes its key |
| Guard activity, runs, reminders, routines, allowed roots | App data folder | File diffs and clipboard text are recorded in activity entries |
| Voice preferences, theme | Local storage of the app window | Device-local UI settings |
| Crash reports (only if enabled) | `<app data>/crashes/*.json` | Capped at 20 reports; never uploaded automatically |

The app data folder is shown in the Privacy dialog. Typical locations:

- Linux: `~/.local/share/ai.ultron.desktop`
- macOS: `~/Library/Application Support/ai.ultron.desktop`
- Windows: `%APPDATA%\ai.ultron.desktop`

## Network connections

- **Model providers:** chat requests and speech replies go only to the Ollama or OpenAI-compatible provider you configure. The request is sent from the Rust bridge, not the web view.
- **Voice:** speech-to-text runs locally with whisper.cpp. Microphone audio is never uploaded.
- **Updates:** a release build checks the signed update manifest configured for that build (hosted with the project's GitHub Releases). The manifest and installer are verified with the updater public key before anything is installed. A failed or unverified update leaves the current version unchanged.
- **Guarded actions:** file, search, clipboard and UI actions stay local. Opening a link or running a UI action affects only what you approved.

## Crash reports

Crash reporting is opt-in and local-only.

- Turn it on in **Privacy** (lock icon in the top bar, or Help › Privacy… in the desktop menu).
- When enabled, Ultron records script errors, unhandled promise rejections and Rust panics with a short message, optional stack or source location, and a timestamp.
- Reports are saved under `<app data>/crashes/` on this device, capped at 20 most recent entries, and never sent anywhere automatically.
- Turn it off at any time to stop new reports; use **Clear reports** to delete the stored files. Removing the app data folder deletes everything.

## Your controls

- Delete conversations from the app or remove the app data folder.
- Remove provider keys by deleting the provider in **Providers**.
- Clear crash reports in the **Privacy** dialog.
- Remove folders from the Guard allowlist at any time.

## Changes

If this policy changes, the update ships with the app and this page is updated in the same release. Questions or requests: open an issue in the project repository.
