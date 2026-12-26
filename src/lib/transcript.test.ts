import { describe, expect, it } from "vitest";
import type { ShellStatus } from "./shell";
import { buildTranscript, suggestedTranscriptName, type StreamEntry } from "./transcript";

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

const entries: StreamEntry[] = [
  { id: "turn-1", at: "10:00:00", role: "user", text: "/status" },
  { id: "turn-2", at: "10:00:01", role: "ultron", kind: "status", status },
  {
    id: "turn-3",
    at: "10:00:02",
    role: "ultron",
    kind: "note",
    note: {
      name: "todo.md",
      path: "/home/runner/todo.md",
      extension: "md",
      sizeBytes: 18,
      modifiedMs: null,
      content: "- ship desktop shell\n",
    },
  },
  {
    id: "turn-4",
    at: "10:00:03",
    role: "ultron",
    kind: "message",
    tone: "info",
    title: "The model is not connected yet",
    text: "Phase 02 arrives next.",
  },
];

describe("suggestedTranscriptName", () => {
  it("uses local date and time with zero padding", () => {
    expect(suggestedTranscriptName(new Date(2026, 2, 5, 9, 7))).toBe(
      "ultron-session-2026-03-05-0907.md",
    );
    expect(suggestedTranscriptName(new Date(2026, 11, 31, 23, 59))).toBe(
      "ultron-session-2026-12-31-2359.md",
    );
  });
});

describe("buildTranscript", () => {
  const exportedAt = new Date("2026-12-26T10:30:00.000Z");

  it("writes a header with exported time, version and one section per entry", () => {
    const transcript = buildTranscript(entries, { exportedAt, appVersion: "9.9.9" });
    expect(transcript).toContain("# Ultron session");
    expect(transcript).toContain("- Exported: 2026-12-26T10:30:00.000Z");
    expect(transcript).toContain("- App: Ultron 9.9.9 (Phase 2 local assistant core)");
    expect(transcript).toContain(`- Turns: ${entries.length}`);
    expect(transcript.match(/^## /gm)).toHaveLength(entries.length);
    expect(transcript).toContain("| Host | ultron-test |");
    expect(transcript).toContain("| Logical CPUs | 8 |");
    expect(transcript).toContain("**todo.md** · MD · 18 bytes");
    expect(transcript).toContain("- ship desktop shell");
    expect(transcript.endsWith("Exported locally by Ultron.\n")).toBe(true);
  });

  it("exports model replies with provider, model, stopped and error notes", () => {
    const withReply: StreamEntry[] = [
      { id: "turn-1", at: "10:00:00", role: "user", text: "Hello there" },
      {
        id: "turn-2",
        at: "10:00:03",
        role: "ultron",
        kind: "reply",
        text: "General Kenobi.",
        provider: "Local Ollama",
        model: "llama3.2",
        stopped: true,
      },
      {
        id: "turn-3",
        at: "10:00:05",
        role: "ultron",
        kind: "reply",
        text: "",
        provider: "OpenAI",
        model: "gpt-4o-mini",
        error: "Provider returned HTTP 401.",
      },
    ];
    const transcript = buildTranscript(withReply, { exportedAt, appVersion: "9.9.9" });
    expect(transcript).toContain("## Ultron · 10:00:03 — Local Ollama · llama3.2");
    expect(transcript).toContain("General Kenobi.");
    expect(transcript).toContain("_Stopped by the user._");
    expect(transcript).toContain("> Error: Provider returned HTTP 401.");
    expect(transcript).toContain("_No reply text._");
  });

  it("states plainly when the session is empty", () => {
    const transcript = buildTranscript([], { exportedAt, appVersion: "9.9.9" });
    expect(transcript).toContain("- Turns: 0");
    expect(transcript).toContain("_This session was empty when exported._");
    expect(transcript.match(/^## /gm)).toBeNull();
  });
});
