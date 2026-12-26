import { describe, expect, it } from "vitest";
import {
  buildChatMessages,
  conversationFromEntries,
  conversationTitle,
  conversationToEntries,
  createLocalId,
  maxTurnSequence,
  parseChatEvent,
} from "./chat";
import type { StreamEntry } from "./transcript";

describe("parseChatEvent", () => {
  it("accepts every well-formed chat event", () => {
    expect(
      parseChatEvent({
        kind: "phase",
        requestId: "req-1",
        phase: "streaming",
        provider: "Ollama",
        model: "llama3.2",
      }),
    ).toEqual({
      kind: "phase",
      requestId: "req-1",
      phase: "streaming",
      provider: "Ollama",
      model: "llama3.2",
    });
    expect(parseChatEvent({ kind: "delta", requestId: "req-1", text: "Hi" })).toEqual({
      kind: "delta",
      requestId: "req-1",
      text: "Hi",
    });
    expect(
      parseChatEvent({ kind: "done", requestId: "req-1", stopped: true, finishReason: null }),
    ).toEqual({ kind: "done", requestId: "req-1", stopped: true, finishReason: null });
    expect(
      parseChatEvent({ kind: "error", requestId: "req-1", code: "provider-http", message: "nope" }),
    ).toEqual({ kind: "error", requestId: "req-1", code: "provider-http", message: "nope" });
  });

  it("rejects malformed payloads", () => {
    expect(parseChatEvent(null)).toBeNull();
    expect(parseChatEvent("delta")).toBeNull();
    expect(parseChatEvent({ kind: "delta", requestId: "", text: "x" })).toBeNull();
    expect(parseChatEvent({ kind: "delta", requestId: "req-1", text: 4 })).toBeNull();
    expect(parseChatEvent({ kind: "phase", requestId: "req-1", phase: "done" })).toBeNull();
    expect(
      parseChatEvent({ kind: "done", requestId: "req-1", stopped: "yes", finishReason: null }),
    ).toBeNull();
    expect(parseChatEvent({ kind: "error", requestId: "req-1", code: "x" })).toBeNull();
    expect(parseChatEvent({ kind: "other", requestId: "req-1" })).toBeNull();
  });
});

describe("conversationTitle", () => {
  it("collapses whitespace and truncates long prompts", () => {
    expect(conversationTitle("  hello \n  world  ")).toBe("hello world");
    expect(conversationTitle("   ")).toBe("Untitled session");
    const long = "a".repeat(80);
    const title = conversationTitle(long);
    expect(title.length).toBe(60);
    expect(title.endsWith("…")).toBe(true);
  });
});

describe("buildChatMessages", () => {
  it("keeps user messages and reply text in order, skipping UI entries", () => {
    const entries: StreamEntry[] = [
      { id: "turn-1", at: "t1", role: "user", text: "First question" },
      {
        id: "turn-2",
        at: "t2",
        role: "ultron",
        kind: "message",
        tone: "info",
        title: "Info",
        text: "UI only",
      },
      { id: "turn-3", at: "t3", role: "ultron", kind: "reply", text: "First answer" },
      { id: "turn-4", at: "t4", role: "user", text: "Second question" },
      { id: "turn-5", at: "t5", role: "ultron", kind: "reply", text: "   " },
    ];
    expect(buildChatMessages(entries)).toEqual([
      { role: "user", content: "First question" },
      { role: "assistant", content: "First answer" },
      { role: "user", content: "Second question" },
    ]);
  });
});

describe("conversation round trip", () => {
  const entries: StreamEntry[] = [
    { id: "turn-1", at: "2026-12-26T10:00:00.000Z", role: "user", text: "Hello there" },
    {
      id: "turn-2",
      at: "2026-12-26T10:00:02.000Z",
      role: "ultron",
      kind: "reply",
      text: "General Kenobi.",
      model: "llama3.2",
      stopped: true,
    },
    {
      id: "turn-3",
      at: "2026-12-26T10:00:04.000Z",
      role: "ultron",
      kind: "message",
      tone: "success",
      title: "Saved",
      text: "Not persisted",
    },
  ];

  it("persists only user and reply turns and restores the same shape", () => {
    const conversation = conversationFromEntries(entries, {
      id: "conv-1",
      createdAt: "2026-12-26T10:00:00.000Z",
      updatedAt: "2026-12-26T10:00:05.000Z",
      providerId: "prov-1",
      model: "llama3.2",
    });
    expect(conversation).not.toBeNull();
    expect(conversation?.title).toBe("Hello there");
    expect(conversation?.turns).toHaveLength(2);
    expect(conversation?.providerId).toBe("prov-1");
    expect(conversationToEntries(conversation!)).toEqual([entries[0], entries[1]]);
  });

  it("returns null when there are no chat turns", () => {
    expect(
      conversationFromEntries([entries[2]], {
        id: "conv-2",
        createdAt: "2026-12-26T10:00:00.000Z",
      }),
    ).toBeNull();
  });

  it("finds the highest turn sequence and creates collision-free ids", () => {
    expect(maxTurnSequence(entries)).toBe(3);
    expect(maxTurnSequence([{ id: "restored-1", at: "t", role: "user", text: "x" }])).toBe(0);
    const first = createLocalId("prov");
    const second = createLocalId("prov", [first]);
    expect(first).toMatch(/^prov-[a-z0-9]+$/);
    expect(second).not.toBe(first);
  });
});
