export interface UpdateInfo {
  available: boolean;
  currentVersion: string;
  version: string | null;
  notes: string | null;
  dateMs: number | null;
}

export type UpdateEvent =
  | { phase: "downloading"; downloaded: number; total: number | null }
  | { phase: "installed"; version: string }
  | { phase: "failed"; message: string };

export type UpdatePromptState =
  | { status: "idle" }
  | { status: "checking" }
  | { status: "current"; currentVersion: string; checkedAt: number }
  | { status: "available"; info: UpdateInfo }
  | { status: "downloading"; info: UpdateInfo; downloaded: number; total: number | null }
  | { status: "ready"; version: string }
  | { status: "error"; message: string };

export function parseUpdateEvent(value: unknown): UpdateEvent | null {
  if (typeof value !== "object" || value === null || !("phase" in value)) {
    return null;
  }
  const phase = (value as { phase: unknown }).phase;
  if (phase === "downloading") {
    const downloaded = (value as { downloaded?: unknown }).downloaded;
    const total = (value as { total?: unknown }).total;
    if (typeof downloaded !== "number" || !Number.isFinite(downloaded) || downloaded < 0) {
      return null;
    }
    const normalizedTotal =
      typeof total === "number" && Number.isFinite(total) && total > 0 ? total : null;
    return { phase, downloaded, total: normalizedTotal };
  }
  if (phase === "installed") {
    const version = (value as { version?: unknown }).version;
    return typeof version === "string" && version.trim()
      ? { phase, version: version.trim() }
      : null;
  }
  if (phase === "failed") {
    const message = (value as { message?: unknown }).message;
    return typeof message === "string" && message.trim()
      ? { phase, message: message.trim() }
      : null;
  }
  return null;
}

export function progressPercent(downloaded: number, total: number | null): number | null {
  if (total === null || total <= 0) {
    return null;
  }
  return Math.max(0, Math.min(100, Math.round((downloaded / total) * 100)));
}

export function startDownloading(state: UpdatePromptState): UpdatePromptState {
  if (state.status !== "available") {
    return state;
  }
  return { status: "downloading", info: state.info, downloaded: 0, total: null };
}

export function reduceUpdateEvent(state: UpdatePromptState, event: UpdateEvent): UpdatePromptState {
  if (event.phase === "downloading") {
    if (state.status !== "downloading" && state.status !== "available") {
      return state;
    }
    return {
      status: "downloading",
      info: state.info,
      downloaded: event.downloaded,
      total: event.total,
    };
  }
  if (event.phase === "installed") {
    return { status: "ready", version: event.version };
  }
  return { status: "error", message: event.message };
}

export function describeUpdateError(error: unknown): string {
  if (
    error &&
    typeof error === "object" &&
    "message" in error &&
    typeof (error as { message: unknown }).message === "string" &&
    (error as { message: string }).message.trim()
  ) {
    return (error as { message: string }).message;
  }
  if (typeof error === "string" && error.trim()) {
    return error;
  }
  return "Ultron could not check for updates.";
}
