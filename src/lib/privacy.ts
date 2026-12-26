export interface CrashSummary {
  id: string;
  reportKind: string;
  message: string;
  atMs: number;
}

export interface PrivacySettings {
  crashReports: boolean;
  crashCount: number;
  dataDir: string;
  crashes: CrashSummary[];
}

export interface CrashReportInput {
  reportKind: string;
  message: string;
  stack: string;
}

const CRASH_KIND_LABELS: Record<string, string> = {
  error: "Script error",
  unhandledrejection: "Unhandled promise",
  panic: "Rust panic",
};

export function crashKindLabel(kind: string): string {
  return CRASH_KIND_LABELS[kind] ?? kind;
}

export function formatCrashTime(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "—";
  }
  try {
    return new Date(ms).toLocaleString();
  } catch {
    return "—";
  }
}

function isCrashSummary(value: unknown): value is CrashSummary {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const item = value as Record<string, unknown>;
  return (
    typeof item.id === "string" &&
    typeof item.reportKind === "string" &&
    typeof item.message === "string" &&
    typeof item.atMs === "number"
  );
}

export function parsePrivacySettings(value: unknown): PrivacySettings | null {
  if (typeof value !== "object" || value === null) {
    return null;
  }
  const settings = value as Record<string, unknown>;
  if (
    typeof settings.crashReports !== "boolean" ||
    typeof settings.crashCount !== "number" ||
    typeof settings.dataDir !== "string" ||
    !Array.isArray(settings.crashes)
  ) {
    return null;
  }
  return {
    crashReports: settings.crashReports,
    crashCount: settings.crashCount,
    dataDir: settings.dataDir,
    crashes: settings.crashes.filter(isCrashSummary),
  };
}

export interface CrashTarget {
  addEventListener(type: "error" | "unhandledrejection", listener: (event: Event) => void): void;
  removeEventListener(type: "error" | "unhandledrejection", listener: (event: Event) => void): void;
}

export function installCrashReporter(
  send: (report: CrashReportInput) => void,
  target: CrashTarget = window as unknown as CrashTarget,
): () => void {
  let active = true;
  let cooling = false;
  let releaseTimer: number | null = null;

  const report = (reportKind: string, message: string, stack: string) => {
    if (!active || cooling) {
      return;
    }
    cooling = true;
    try {
      send({ reportKind, message, stack });
    } catch {
      // Crash reporting must never break the app it is reporting on.
    }
    releaseTimer = window.setTimeout(() => {
      cooling = false;
      releaseTimer = null;
    }, 0);
  };

  const onError = (event: Event) => {
    const errorEvent = event as ErrorEvent;
    const stack = errorEvent.error instanceof Error ? errorEvent.error.stack ?? "" : "";
    report("error", errorEvent.message || "Script error", stack);
  };

  const onRejection = (event: Event) => {
    const reason = (event as PromiseRejectionEvent).reason;
    const message =
      reason instanceof Error
        ? reason.message
        : typeof reason === "string" && reason.trim()
          ? reason
          : "Unhandled promise rejection";
    const stack = reason instanceof Error ? reason.stack ?? "" : "";
    report("unhandledrejection", message, stack);
  };

  target.addEventListener("error", onError);
  target.addEventListener("unhandledrejection", onRejection);

  return () => {
    active = false;
    if (releaseTimer !== null) {
      window.clearTimeout(releaseTimer);
    }
    target.removeEventListener("error", onError);
    target.removeEventListener("unhandledrejection", onRejection);
  };
}
