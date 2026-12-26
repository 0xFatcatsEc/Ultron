import { describe, expect, it, vi } from "vitest";
import {
  hasDesktopBridge,
  runShell,
  ShellBridgeError,
  toShellBridgeError,
  type ShellStatus,
} from "./shell";

const status: ShellStatus = {
  appName: "Ultron",
  appVersion: "0.1.0",
  tauriVersion: "2.13.1",
  os: "linux",
  osName: "Debian GNU/Linux 12 (bookworm)",
  arch: "x86_64",
  hostname: "ultron-test",
  logicalCpus: 8,
  pid: 4242,
};

describe("hasDesktopBridge", () => {
  it("is false without a Tauri global", () => {
    expect(hasDesktopBridge()).toBe(false);
  });

  it("is true when __TAURI_INTERNALS__ is present", () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    expect(hasDesktopBridge()).toBe(true);
  });
});

describe("runShell", () => {
  it("returns a validated status response from the transport", async () => {
    const transport = vi.fn().mockResolvedValue({ kind: "status", status });
    await expect(runShell({ kind: "status" }, transport)).resolves.toEqual({
      kind: "status",
      status,
    });
    expect(transport).toHaveBeenCalledWith({ kind: "status" });
  });

  it("rejects a malformed response as invalid-response", async () => {
    const transport = vi.fn().mockResolvedValue({ ok: true });
    await expect(runShell({ kind: "status" }, transport)).rejects.toMatchObject({
      name: "ShellBridgeError",
      code: "invalid-response",
    });
  });

  it("rejects an unknown response kind as invalid-response", async () => {
    const transport = vi.fn().mockResolvedValue({ kind: "surprise" });
    await expect(runShell({ kind: "status" }, transport)).rejects.toMatchObject({
      code: "invalid-response",
    });
  });

  it("preserves the Rust error code and message", async () => {
    const transport = vi
      .fn()
      .mockRejectedValue({ code: "note-too-large", message: "That note is 201 KB." });
    const failure = await runShell({ kind: "openNote" }, transport).catch((error) => error);
    expect(failure).toBeInstanceOf(ShellBridgeError);
    expect(failure.code).toBe("note-too-large");
    expect(failure.message).toBe("That note is 201 KB.");
  });

  it("passes the saveTranscript request straight through", async () => {
    const transport = vi.fn().mockResolvedValue({ kind: "transcriptSaved", path: "/tmp/a.md" });
    const request = {
      kind: "saveTranscript" as const,
      contents: "# Ultron session",
      suggestedName: "ultron-session.md",
    };
    await expect(runShell(request, transport)).resolves.toEqual({
      kind: "transcriptSaved",
      path: "/tmp/a.md",
    });
    expect(transport).toHaveBeenCalledWith(request);
  });

  it("refuses to use the default transport outside the desktop app", async () => {
    await expect(runShell({ kind: "status" })).rejects.toMatchObject({
      code: "bridge-unavailable",
    });
  });
});

describe("toShellBridgeError", () => {
  it("returns an existing ShellBridgeError unchanged", () => {
    const existing = new ShellBridgeError("busy", "Still working.");
    expect(toShellBridgeError(existing)).toBe(existing);
  });

  it("wraps a plain Error as bridge-failed", () => {
    expect(toShellBridgeError(new Error("boom"))).toMatchObject({
      code: "bridge-failed",
      message: "boom",
    });
  });

  it("wraps an empty value with a readable fallback", () => {
    expect(toShellBridgeError(undefined)).toMatchObject({
      code: "bridge-failed",
      message: "The desktop bridge returned an unexpected response.",
    });
  });
});
