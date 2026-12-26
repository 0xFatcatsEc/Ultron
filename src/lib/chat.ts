import type { StreamEntry } from "./transcript";

export type ProviderKind = "ollama" | "openAiCompatible";

export interface ProviderConfig {
  id: string;
  name: string;
  kind: ProviderKind;
  baseUrl: string;
  model: string;
  hasKey: boolean;
}

export interface ProviderSettings {
  providers: ProviderConfig[];
  activeProviderId: string | null;
}

export interface SaveProviderInput {
  id: string;
  name: string;
  kind: ProviderKind;
  baseUrl: string;
  model: string;
  apiKey: string | null;
}

export type ChatRole = "user" | "assistant";

export interface ChatMessage {
  role: ChatRole;
  content: string;
}

export interface ChatTurn {
  id: string;
  role: ChatRole;
  content: string;
  at: string;
  model?: string;
  stopped?: boolean;
  error?: string;
}

export interface Conversation {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  providerId?: string;
  model?: string;
  turns: ChatTurn[];
}

export interface ConversationSummary {
  id: string;
  title: string;
  updatedAt: string;
  turnCount: number;
}

export type ChatPhase = "connecting" | "awaiting" | "streaming";

export type ChatEvent =
  | {
      kind: "phase";
      requestId: string;
      phase: ChatPhase;
      provider: string;
      model: string;
    }
  | { kind: "delta"; requestId: string; text: string }
  | { kind: "done"; requestId: string; stopped: boolean; finishReason: string | null }
  | { kind: "error"; requestId: string; code: string; message: string };

export const EMPTY_PROVIDER_SETTINGS: ProviderSettings = {
  providers: [],
  activeProviderId: null,
};

export const PROVIDER_DEFAULTS: Record<ProviderKind, { baseUrl: string; model: string }> = {
  ollama: { baseUrl: "http://127.0.0.1:11434", model: "llama3.2" },
  openAiCompatible: { baseUrl: "https://api.openai.com/v1", model: "gpt-4o-mini" },
};

export function providerKindLabel(kind: ProviderKind): string {
  return kind === "ollama" ? "Ollama" : "OpenAI-compatible";
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isChatPhase(value: unknown): value is ChatPhase {
  return value === "connecting" || value === "awaiting" || value === "streaming";
}

export function parseChatEvent(payload: unknown): ChatEvent | null {
  if (!isRecord(payload)) {
    return null;
  }
  const requestId = payload.requestId;
  if (typeof requestId !== "string" || !requestId) {
    return null;
  }
  switch (payload.kind) {
    case "phase":
      if (
        !isChatPhase(payload.phase) ||
        typeof payload.provider !== "string" ||
        typeof payload.model !== "string"
      ) {
        return null;
      }
      return {
        kind: "phase",
        requestId,
        phase: payload.phase,
        provider: payload.provider,
        model: payload.model,
      };
    case "delta":
      if (typeof payload.text !== "string") {
        return null;
      }
      return { kind: "delta", requestId, text: payload.text };
    case "done":
      if (typeof payload.stopped !== "boolean") {
        return null;
      }
      if (payload.finishReason !== null && typeof payload.finishReason !== "string") {
        return null;
      }
      return {
        kind: "done",
        requestId,
        stopped: payload.stopped,
        finishReason: (payload.finishReason as string | null) ?? null,
      };
    case "error":
      if (typeof payload.code !== "string" || typeof payload.message !== "string") {
        return null;
      }
      return {
        kind: "error",
        requestId,
        code: payload.code,
        message: payload.message,
      };
    default:
      return null;
  }
}

export function conversationTitle(firstUserText: string): string {
  const normalized = firstUserText.replace(/\s+/g, " ").trim();
  if (!normalized) {
    return "Untitled session";
  }
  if (normalized.length <= 60) {
    return normalized;
  }
  return `${normalized.slice(0, 59).trimEnd()}…`;
}

export function buildChatMessages(entries: StreamEntry[]): ChatMessage[] {
  const messages: ChatMessage[] = [];
  for (const entry of entries) {
    if (entry.role === "user") {
      const content = entry.text.trim();
      if (content) {
        messages.push({ role: "user", content });
      }
      continue;
    }
    if (entry.kind === "reply" && entry.text.trim()) {
      messages.push({ role: "assistant", content: entry.text });
    }
  }
  return messages;
}

export function conversationFromEntries(
  entries: StreamEntry[],
  meta: {
    id: string;
    createdAt: string;
    updatedAt?: string;
    providerId?: string | null;
    model?: string | null;
  },
): Conversation | null {
  const turns: ChatTurn[] = [];
  let firstUserText = "";
  for (const entry of entries) {
    if (entry.role === "user") {
      if (!firstUserText) {
        firstUserText = entry.text;
      }
      turns.push({
        id: entry.id,
        role: "user",
        content: entry.text,
        at: entry.at,
      });
      continue;
    }
    if (entry.kind === "reply") {
      const turn: ChatTurn = {
        id: entry.id,
        role: "assistant",
        content: entry.text,
        at: entry.at,
      };
      if (entry.model) {
        turn.model = entry.model;
      }
      if (entry.stopped) {
        turn.stopped = true;
      }
      if (entry.error) {
        turn.error = entry.error;
      }
      turns.push(turn);
    }
  }
  if (turns.length === 0) {
    return null;
  }
  const conversation: Conversation = {
    id: meta.id,
    title: conversationTitle(firstUserText),
    createdAt: meta.createdAt,
    updatedAt: meta.updatedAt ?? new Date().toISOString(),
    turns,
  };
  if (meta.providerId) {
    conversation.providerId = meta.providerId;
  }
  if (meta.model) {
    conversation.model = meta.model;
  }
  return conversation;
}

export function conversationToEntries(conversation: Conversation): StreamEntry[] {
  const entries: StreamEntry[] = [];
  conversation.turns.forEach((turn, index) => {
    const id = turn.id || `restored-${index + 1}`;
    if (turn.role === "user") {
      entries.push({ id, at: turn.at, role: "user", text: turn.content });
      return;
    }
    const entry: Extract<StreamEntry, { kind: "reply" }> = {
      id,
      at: turn.at,
      role: "ultron",
      kind: "reply",
      text: turn.content,
    };
    if (turn.model) {
      entry.model = turn.model;
    }
    if (turn.stopped) {
      entry.stopped = true;
    }
    if (turn.error) {
      entry.error = turn.error;
    }
    entries.push(entry);
  });
  return entries;
}

export function maxTurnSequence(entries: StreamEntry[]): number {
  let max = 0;
  for (const entry of entries) {
    const match = /^turn-(\d+)$/.exec(entry.id);
    if (match) {
      const value = Number.parseInt(match[1], 10);
      if (Number.isFinite(value) && value > max) {
        max = value;
      }
    }
  }
  return max;
}

export function createLocalId(prefix: string, existing: string[] = []): string {
  const base = `${prefix}-${Date.now().toString(36)}`;
  let candidate = base;
  let suffix = 1;
  while (existing.includes(candidate)) {
    suffix += 1;
    candidate = `${base}-${suffix}`;
  }
  return candidate;
}
