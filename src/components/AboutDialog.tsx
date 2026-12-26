import { useEffect, useRef } from "react";
import { Check, X } from "lucide-react";
import type { BridgeState, ShellStatus } from "../lib/shell";
import { BrandMark } from "./BrandMark";

interface AboutDialogProps {
  status: ShellStatus | null;
  bridge: BridgeState;
  onClose: () => void;
}

const CAPABILITIES = [
  "Native menus, shortcuts and file dialogs",
  "Tray lifecycle with close-to-tray and clean Quit",
  "Typed Rust bridge with runtime facts, note open and transcript save",
  "Streaming chat to Ollama or OpenAI-compatible providers with keychain keys",
  "Push-to-talk, optional wake word and local whisper.cpp transcription",
  "Spoken replies with mute and stop from keyboard, menu or tray",
  "Always-on-top orb quick panel with a global shortcut",
  "Guarded file, search, clipboard and reminder tools behind an allowlist",
  "Step previews with approval, cancellation and Esc-twice emergency stop",
  "Local reminders, routine runner and visible activity log with exact changes",
  "Signed in-app updates from a release manifest with restart prompt",
  "Opt-in local crash reports, privacy page and one-command version bumps",
  "ultron:// deep links and remembered window size",
];

const BRIDGE_COPY: Record<BridgeState, string> = {
  checking: "Checking the local Rust bridge",
  online: "Local Rust bridge online",
  offline: "Local Rust bridge unavailable",
  browser: "Browser preview — desktop bridge not attached",
};

export function AboutDialog({ status, bridge, onClose }: AboutDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) {
      return;
    }
    if (typeof dialog.showModal === "function") {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else {
      dialog.setAttribute("open", "");
    }
    closeRef.current?.focus();
    return () => {
      if (dialog.open) {
        if (typeof dialog.close === "function") {
          dialog.close();
        } else {
          dialog.removeAttribute("open");
        }
      }
    };
  }, []);

  return (
    <dialog
      ref={dialogRef}
      className="dialog about"
      aria-labelledby="about-title"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div className="about__top">
        <BrandMark className="about__mark" size={64} />
        <div>
          <h2 id="about-title">Ultron</h2>
          <p className="about__version">
            Release and updates · Phase 05 · v{status?.appVersion ?? __APP_VERSION__}
          </p>
        </div>
        <button
          type="button"
          className="icon-button icon-button--ghost about__close"
          aria-label="Close about dialog"
          onClick={onClose}
        >
          <X size={18} aria-hidden="true" />
        </button>
      </div>

      <p className="about__body">
        A local-first command deck for your machine: native shell behavior, real local files,
        and a narrow Rust bridge that streams replies from the model provider you configure.
        Voice capture stays on device through local whisper.cpp, API keys stay in the OS
        keychain, and guarded actions preview every step before you approve changes, cancel
        them, or stop everything with Esc twice.
      </p>

      <div className="about__facts">
        <div className="about__fact">
          <span>Bridge</span>
          <strong>{BRIDGE_COPY[bridge]}</strong>
        </div>
        <div className="about__fact">
          <span>Runtime</span>
          <strong>
            {status ? `Tauri ${status.tauriVersion} · ${status.appName} ${status.appVersion}` : "Tauri 2 · React 19"}
          </strong>
        </div>
        <div className="about__fact">
          <span>Machine</span>
          <strong>{status ? `${status.hostname} · ${status.osName} · ${status.arch}` : "Loads inside the desktop app"}</strong>
        </div>
        <div className="about__fact">
          <span>Data path</span>
          <strong>Allowlisted files, clipboard and schedules stay local</strong>
        </div>
      </div>

      <ul className="about__list">
        {CAPABILITIES.map((item) => (
          <li key={item}>
            <Check size={16} aria-hidden="true" />
            <span>{item}</span>
          </li>
        ))}
      </ul>

      <div className="about__actions">
        <button ref={closeRef} type="button" className="button button--primary" onClick={onClose}>
          Back to the deck
        </button>
      </div>
    </dialog>
  );
}
