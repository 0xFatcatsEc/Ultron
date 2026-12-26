import { describe, expect, it } from "vitest";
import {
  describeUpdateError,
  parseUpdateEvent,
  progressPercent,
  reduceUpdateEvent,
  startDownloading,
  type UpdateInfo,
  type UpdatePromptState,
} from "./update";

const info: UpdateInfo = {
  available: true,
  currentVersion: "0.1.0",
  version: "0.2.0",
  notes: "Faster Guard panel",
  dateMs: 1_800_000_000_000,
};

describe("parseUpdateEvent", () => {
  it("parses download progress with and without a total", () => {
    expect(parseUpdateEvent({ phase: "downloading", downloaded: 128, total: 1024 })).toEqual({
      phase: "downloading",
      downloaded: 128,
      total: 1024,
    });
    expect(parseUpdateEvent({ phase: "downloading", downloaded: 128, total: 0 })).toEqual({
      phase: "downloading",
      downloaded: 128,
      total: null,
    });
    expect(parseUpdateEvent({ phase: "downloading", downloaded: -1, total: 10 })).toBeNull();
  });

  it("parses installed and failed events and rejects malformed payloads", () => {
    expect(parseUpdateEvent({ phase: "installed", version: "0.2.0" })).toEqual({
      phase: "installed",
      version: "0.2.0",
    });
    expect(parseUpdateEvent({ phase: "failed", message: "signature mismatch" })).toEqual({
      phase: "failed",
      message: "signature mismatch",
    });
    expect(parseUpdateEvent({ phase: "installed", version: " " })).toBeNull();
    expect(parseUpdateEvent({ phase: "failed" })).toBeNull();
    expect(parseUpdateEvent(null)).toBeNull();
    expect(parseUpdateEvent("downloading")).toBeNull();
  });
});

describe("progressPercent", () => {
  it("clamps percentages and returns null without a total", () => {
    expect(progressPercent(512, 1024)).toBe(50);
    expect(progressPercent(2000, 1024)).toBe(100);
    expect(progressPercent(10, null)).toBeNull();
    expect(progressPercent(10, 0)).toBeNull();
  });
});

describe("update prompt state", () => {
  it("moves from available to downloading to ready", () => {
    const available: UpdatePromptState = { status: "available", info };
    const downloading = startDownloading(available);
    expect(downloading).toEqual({
      status: "downloading",
      info,
      downloaded: 0,
      total: null,
    });
    const halfway = reduceUpdateEvent(downloading, {
      phase: "downloading",
      downloaded: 256,
      total: 512,
    });
    expect(halfway).toEqual({
      status: "downloading",
      info,
      downloaded: 256,
      total: 512,
    });
    expect(reduceUpdateEvent(halfway, { phase: "installed", version: "0.2.0" })).toEqual({
      status: "ready",
      version: "0.2.0",
    });
  });

  it("ignores download events before a download starts and records failures", () => {
    const idle: UpdatePromptState = { status: "idle" };
    expect(
      reduceUpdateEvent(idle, { phase: "downloading", downloaded: 10, total: 20 }),
    ).toEqual(idle);
    expect(startDownloading(idle)).toEqual(idle);
    expect(reduceUpdateEvent(idle, { phase: "failed", message: "bad signature" })).toEqual({
      status: "error",
      message: "bad signature",
    });
  });

  it("extracts readable error messages", () => {
    expect(describeUpdateError({ code: "x", message: "No update channel" })).toBe(
      "No update channel",
    );
    expect(describeUpdateError("Network unreachable")).toBe("Network unreachable");
    expect(describeUpdateError(null)).toBe("Ultron could not check for updates.");
  });
});
