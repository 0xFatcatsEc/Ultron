import { useCallback, useEffect, useRef, useState } from "react";
import { LoaderCircle, ShieldCheck, Trash2, X } from "lucide-react";
import {
  crashKindLabel,
  formatCrashTime,
  parsePrivacySettings,
  type PrivacySettings,
} from "../lib/privacy";
import { hasDesktopBridge, runShell, type BridgeState } from "../lib/shell";

interface PrivacyDialogProps {
  bridge: BridgeState;
  onClose: () => void;
}

const PRIVACY_POINTS = [
  "Conversations, Guard activity, reminders and routines stay in the app data folder on this machine.",
  "Model provider keys are stored in your operating system keychain, not in plain text files.",
  "Voice audio is transcribed locally with whisper.cpp when you use the local engine.",
  "Update checks contact only the signed release manifest configured for this build.",
  "Crash reports are off by default. When you opt in, errors are saved locally in the app data folder and never uploaded automatically.",
];

export function PrivacyDialog({ bridge, onClose }: PrivacyDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const online = bridge === "online" && hasDesktopBridge();
  const [settings, setSettings] = useState<PrivacySettings | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!online) {
      return;
    }
    try {
      const response = await runShell({ kind: "getPrivacySettings" });
      if (response.kind === "privacySettings") {
        setSettings(parsePrivacySettings(response.settings));
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Privacy settings could not be loaded.");
    }
  }, [online]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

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

  const toggleCrashReports = async () => {
    if (!online || busy || !settings) {
      return;
    }
    const next = !settings.crashReports;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const response = await runShell({ kind: "setCrashReports", enabled: next });
      if (response.kind === "crashReportsSet") {
        setSettings(parsePrivacySettings(response.settings));
        setNotice(
          next
            ? "Crash reports are on. Errors stay on this device in the app data folder."
            : "Crash reports are off. New errors will not be recorded.",
        );
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "The crash report setting could not be saved.");
    } finally {
      setBusy(false);
    }
  };

  const clearReports = async () => {
    if (!online || busy) {
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const response = await runShell({ kind: "clearCrashReports" });
      if (response.kind === "crashReportsCleared") {
        setNotice(
          response.removed === 0
            ? "No crash reports to clear."
            : `Cleared ${response.removed} crash report${response.removed === 1 ? "" : "s"}.`,
        );
        await refresh();
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Crash reports could not be cleared.");
    } finally {
      setBusy(false);
    }
  };

  return (
    <dialog
      ref={dialogRef}
      className="dialog privacy"
      aria-labelledby="privacy-title"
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
      <div className="privacy__head">
        <span className="privacy__mark" aria-hidden="true">
          <ShieldCheck size={20} />
        </span>
        <div>
          <h2 id="privacy-title">Privacy</h2>
          <p className="privacy__sub">What stays on this device, and the crash reports you opt into.</p>
        </div>
        <button
          type="button"
          className="icon-button icon-button--ghost privacy__close"
          aria-label="Close privacy dialog"
          onClick={onClose}
        >
          <X size={18} aria-hidden="true" />
        </button>
      </div>

      {!online ? (
        <p className="privacy__notice" role="status">
          Crash reporting settings live in the desktop app. This browser preview has no local bridge.
        </p>
      ) : null}

      <ul className="privacy__points">
        {PRIVACY_POINTS.map((point) => (
          <li key={point}>{point}</li>
        ))}
      </ul>

      <section className="privacy__section" aria-label="Crash reports">
        <div className="privacy__row">
          <div className="privacy__copy">
            <p className="privacy__label">Local crash reports</p>
            <p className="privacy__hint">
              Off by default. When on, script errors, unhandled promises and Rust panics are saved
              to{" "}
              <code className="inline-code">{settings?.dataDir ?? "the app data folder"}</code> and
              are never sent anywhere automatically.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={settings?.crashReports ?? false}
            aria-label="Record crash reports locally"
            className={`privacy__switch${settings?.crashReports ? " privacy__switch--on" : ""}`}
            disabled={!online || busy || !settings}
            onClick={() => void toggleCrashReports()}
          >
            <span className="privacy__switch-thumb" aria-hidden="true" />
          </button>
        </div>

        <div className="privacy__row privacy__row--meta">
          <span className="privacy__count">
            {settings
              ? `${settings.crashCount} stored report${settings.crashCount === 1 ? "" : "s"}`
              : online
                ? "Loading crash reports…"
                : "Crash reports unavailable in the browser preview"}
          </span>
          <button
            type="button"
            className="button privacy__clear"
            onClick={() => void clearReports()}
            disabled={!online || busy || !settings || settings.crashCount === 0}
          >
            <Trash2 size={15} aria-hidden="true" />
            Clear reports
          </button>
        </div>

        {settings && settings.crashes.length > 0 ? (
          <ul className="privacy__crashes">
            {settings.crashes.slice(0, 5).map((crash) => (
              <li key={crash.id}>
                <div className="privacy__crash-meta">
                  <span className="privacy__crash-kind">{crashKindLabel(crash.reportKind)}</span>
                  <span className="privacy__crash-time">{formatCrashTime(crash.atMs)}</span>
                </div>
                <p className="privacy__crash-message">{crash.message}</p>
              </li>
            ))}
          </ul>
        ) : null}

        {notice ? (
          <p className="privacy__notice" role="status">
            {notice}
          </p>
        ) : null}
        {error ? (
          <p className="privacy__error" role="alert">
            {error}
          </p>
        ) : null}
        {busy ? (
          <p className="privacy__busy" role="status">
            <LoaderCircle className="spin" size={14} aria-hidden="true" />
            Saving…
          </p>
        ) : null}
      </section>

      <p className="privacy__footer">
        Full policy: <code className="inline-code">docs/PRIVACY.md</code> in the app repository.
      </p>

      <div className="privacy__actions">
        <button ref={closeRef} type="button" className="button button--primary" onClick={onClose}>
          Close
        </button>
      </div>
    </dialog>
  );
}
