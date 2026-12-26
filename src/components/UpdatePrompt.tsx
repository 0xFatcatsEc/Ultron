import { AlertTriangle, Download, LoaderCircle, RefreshCw, RotateCw, X } from "lucide-react";
import { progressPercent, type UpdatePromptState } from "../lib/update";

interface UpdatePromptProps {
  state: UpdatePromptState;
  bridgeOnline: boolean;
  onInstall: () => void;
  onRestart: () => void;
  onDismiss: () => void;
  onRetry: () => void;
}

export function UpdatePrompt({
  state,
  bridgeOnline,
  onInstall,
  onRestart,
  onDismiss,
  onRetry,
}: UpdatePromptProps) {
  if (state.status === "idle" || state.status === "current") {
    return null;
  }

  if (state.status === "checking") {
    return (
      <div className="update-banner" role="status">
        <LoaderCircle className="spin" size={16} aria-hidden="true" />
        <span className="update-banner__title">Checking for updates…</span>
      </div>
    );
  }

  if (state.status === "available") {
    return (
      <div className="update-banner update-banner--ready" role="status">
        <Download size={16} aria-hidden="true" />
        <div className="update-banner__copy">
          <strong>Ultron {state.info.version} is available</strong>
          <span>
            You have {state.info.currentVersion}. Updates are signature-verified before install; a
            failed update leaves this version intact.
          </span>
          {state.info.notes ? <p className="update-banner__notes">{state.info.notes}</p> : null}
        </div>
        <button
          type="button"
          className="button button--primary update-banner__action"
          onClick={onInstall}
          disabled={!bridgeOnline}
        >
          Install update
        </button>
        <button
          type="button"
          className="icon-button icon-button--ghost"
          aria-label="Dismiss update"
          onClick={onDismiss}
        >
          <X size={16} aria-hidden="true" />
        </button>
      </div>
    );
  }

  if (state.status === "downloading") {
    const percent = progressPercent(state.downloaded, state.total);
    return (
      <div className="update-banner" role="status">
        <LoaderCircle className="spin" size={16} aria-hidden="true" />
        <div className="update-banner__copy">
          <strong>Downloading Ultron {state.info.version}…</strong>
          <span>
            {percent === null
              ? `${Math.max(1, Math.round(state.downloaded / 1024))} KB downloaded`
              : `${percent}% downloaded`}
          </span>
        </div>
      </div>
    );
  }

  if (state.status === "ready") {
    return (
      <div className="update-banner update-banner--ready" role="status">
        <RotateCw size={16} aria-hidden="true" />
        <div className="update-banner__copy">
          <strong>Ultron {state.version} is installed</strong>
          <span>Restart to finish updating. Until then, this version keeps running.</span>
        </div>
        <button
          type="button"
          className="button button--primary update-banner__action"
          onClick={onRestart}
          disabled={!bridgeOnline}
        >
          Restart now
        </button>
      </div>
    );
  }

  return (
    <div className="update-banner update-banner--error" role="alert">
      <AlertTriangle size={16} aria-hidden="true" />
      <div className="update-banner__copy">
        <strong>Update unavailable</strong>
        <span>{state.message}</span>
      </div>
      <button type="button" className="button update-banner__action" onClick={onRetry}>
        <RefreshCw size={14} aria-hidden="true" />
        Try again
      </button>
      <button
        type="button"
        className="icon-button icon-button--ghost"
        aria-label="Dismiss update message"
        onClick={onDismiss}
      >
        <X size={16} aria-hidden="true" />
      </button>
    </div>
  );
}
