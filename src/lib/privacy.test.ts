import { describe, expect, it, vi } from "vitest";
import {
  crashKindLabel,
  formatCrashTime,
  installCrashReporter,
  parsePrivacySettings,
  type CrashReportInput,
  type CrashTarget,
} from "./privacy";

function fakeTarget() {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  const target: CrashTarget = {
    addEventListener(type, listener) {
      const set = listeners.get(type) ?? new Set();
      set.add(listener);
      listeners.set(type, set);
    },
    removeEventListener(type, listener) {
      listeners.get(type)?.delete(listener);
    },
  };
  const dispatch = (type: string, event: Event) => {
    for (const listener of listeners.get(type) ?? []) {
      listener(event);
    }
  };
  return { target, dispatch, listeners };
}

describe("privacy settings", () => {
  it("parses valid settings and filters malformed crash entries", () => {
    expect(
      parsePrivacySettings({
        crashReports: true,
        crashCount: 2,
        dataDir: "/home/user/.local/share/ai.ultron.desktop",
        crashes: [
          { id: "1", reportKind: "error", message: "boom", atMs: 10 },
          { id: "bad" },
        ],
      }),
    ).toEqual({
      crashReports: true,
      crashCount: 2,
      dataDir: "/home/user/.local/share/ai.ultron.desktop",
      crashes: [{ id: "1", reportKind: "error", message: "boom", atMs: 10 }],
    });
    expect(parsePrivacySettings({ crashReports: "yes" })).toBeNull();
    expect(parsePrivacySettings(null)).toBeNull();
  });

  it("labels crash kinds and formats timestamps", () => {
    expect(crashKindLabel("error")).toBe("Script error");
    expect(crashKindLabel("panic")).toBe("Rust panic");
    expect(crashKindLabel("custom")).toBe("custom");
    expect(formatCrashTime(0)).toBe("—");
    expect(formatCrashTime(Number.NaN)).toBe("—");
  });
});

describe("installCrashReporter", () => {
  it("forwards script errors and unhandled rejections and stops after cleanup", async () => {
    const { target, dispatch, listeners } = fakeTarget();
    const sent: CrashReportInput[] = [];
    const stop = installCrashReporter((report) => sent.push(report), target);

    const error = new Error("render failed");
    dispatch(
      "error",
      { message: "render failed", error } as unknown as Event,
    );
    expect(sent).toHaveLength(1);
    expect(sent[0]).toEqual({
      reportKind: "error",
      message: "render failed",
      stack: error.stack ?? "",
    });

    await new Promise((resolve) => setTimeout(resolve, 0));
    dispatch(
      "unhandledrejection",
      { reason: new Error("promise failed") } as unknown as Event,
    );
    expect(sent).toHaveLength(2);
    expect(sent[1].reportKind).toBe("unhandledrejection");
    expect(sent[1].message).toBe("promise failed");

    stop();
    dispatch("error", { message: "late", error: null } as unknown as Event);
    expect(sent).toHaveLength(2);
    expect(listeners.get("error")?.size).toBe(0);
    expect(listeners.get("unhandledrejection")?.size).toBe(0);
  });

  it("drops bursts in the same tick and survives a throwing sender", () => {
    const { target, dispatch } = fakeTarget();
    const sender = vi.fn(() => {
      throw new Error("bridge offline");
    });
    const stop = installCrashReporter(sender, target);
    dispatch("error", { message: "first", error: null } as unknown as Event);
    dispatch("error", { message: "second", error: null } as unknown as Event);
    expect(sender).toHaveBeenCalledTimes(1);
    stop();
  });
});
