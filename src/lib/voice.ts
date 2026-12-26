import type { OrbMood } from "../components/NeuralOrb";

export type VoiceState =
  | "idle"
  | "listening"
  | "transcribing"
  | "thinking"
  | "speaking"
  | "muted"
  | "error";

export interface VoiceCapabilities {
  sttAvailable: boolean;
  whisperBinary: string | null;
  modelPath: string | null;
  detail: string;
}

export interface VoiceSettings {
  muted: boolean;
  wakeWord: boolean;
  autoSpeak: boolean;
}

export const DEFAULT_VOICE_SETTINGS: VoiceSettings = {
  muted: false,
  wakeWord: false,
  autoSpeak: true,
};

export const VOICE_SETTINGS_KEY = "ultron.voice.v1";

export const VOICE_STATES: VoiceState[] = [
  "idle",
  "listening",
  "transcribing",
  "thinking",
  "speaking",
  "muted",
  "error",
];

export function isVoiceState(value: unknown): value is VoiceState {
  return typeof value === "string" && (VOICE_STATES as string[]).includes(value);
}

export function parseVoiceStateEvent(payload: unknown): VoiceState | null {
  if (isVoiceState(payload)) {
    return payload;
  }
  if (payload && typeof payload === "object" && "state" in payload) {
    const state = (payload as { state: unknown }).state;
    if (isVoiceState(state)) {
      return state;
    }
  }
  return null;
}

export function parseVoiceSettings(raw: unknown): VoiceSettings {
  if (!raw || typeof raw !== "object") {
    return { ...DEFAULT_VOICE_SETTINGS };
  }
  const record = raw as Record<string, unknown>;
  return {
    muted: typeof record.muted === "boolean" ? record.muted : DEFAULT_VOICE_SETTINGS.muted,
    wakeWord:
      typeof record.wakeWord === "boolean" ? record.wakeWord : DEFAULT_VOICE_SETTINGS.wakeWord,
    autoSpeak:
      typeof record.autoSpeak === "boolean"
        ? record.autoSpeak
        : DEFAULT_VOICE_SETTINGS.autoSpeak,
  };
}

export function loadVoiceSettings(): VoiceSettings {
  try {
    const stored = window.localStorage.getItem(VOICE_SETTINGS_KEY);
    if (!stored) {
      return { ...DEFAULT_VOICE_SETTINGS };
    }
    return parseVoiceSettings(JSON.parse(stored));
  } catch {
    return { ...DEFAULT_VOICE_SETTINGS };
  }
}

export function saveVoiceSettings(settings: VoiceSettings): void {
  try {
    window.localStorage.setItem(VOICE_SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    // Storage can be unavailable; settings still apply for this session.
  }
}

export function orbMoodForVoice(state: VoiceState): OrbMood | null {
  switch (state) {
    case "listening":
      return "listening";
    case "transcribing":
    case "thinking":
      return "working";
    case "speaking":
      return "speaking";
    default:
      return null;
  }
}

export function voiceStateLabel(state: VoiceState): string {
  switch (state) {
    case "idle":
      return "Mic idle";
    case "listening":
      return "Listening";
    case "transcribing":
      return "Transcribing on device";
    case "thinking":
      return "Thinking";
    case "speaking":
      return "Speaking";
    case "muted":
      return "Voice muted";
    case "error":
      return "Voice error";
  }
}

export function rms(samples: Float32Array): number {
  if (samples.length === 0) {
    return 0;
  }
  let sum = 0;
  for (let index = 0; index < samples.length; index += 1) {
    sum += samples[index] * samples[index];
  }
  return Math.sqrt(sum / samples.length);
}

export function isSilent(samples: Float32Array, threshold = 0.012): boolean {
  return rms(samples) < threshold;
}

export function downsampleTo16k(samples: Float32Array, inputRate: number): Float32Array {
  if (!Number.isFinite(inputRate) || inputRate <= 16_000) {
    return samples.slice();
  }
  const ratio = inputRate / 16_000;
  const outputLength = Math.max(1, Math.floor(samples.length / ratio));
  const output = new Float32Array(outputLength);
  for (let index = 0; index < outputLength; index += 1) {
    const start = Math.floor(index * ratio);
    const end = Math.min(samples.length, Math.floor((index + 1) * ratio));
    let sum = 0;
    const count = Math.max(1, end - start);
    for (let cursor = start; cursor < end; cursor += 1) {
      sum += samples[cursor];
    }
    output[index] = sum / count;
  }
  return output;
}

export function encodeWavPcm16(samples: Float32Array, sampleRate: number): Uint8Array {
  const dataBytes = samples.length * 2;
  const buffer = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buffer);
  const writeAscii = (offset: number, text: string) => {
    for (let index = 0; index < text.length; index += 1) {
      view.setUint8(offset + index, text.charCodeAt(index));
    }
  };
  writeAscii(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeAscii(8, "WAVE");
  writeAscii(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeAscii(36, "data");
  view.setUint32(40, dataBytes, true);
  let offset = 44;
  for (let index = 0; index < samples.length; index += 1) {
    const clamped = Math.max(-1, Math.min(1, samples[index]));
    const value = clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff;
    view.setInt16(offset, Math.round(value), true);
    offset += 2;
  }
  return new Uint8Array(buffer);
}

export function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    const chunk = bytes.subarray(offset, offset + chunkSize);
    let part = "";
    for (let index = 0; index < chunk.length; index += 1) {
      part += String.fromCharCode(chunk[index]);
    }
    binary += part;
  }
  return btoa(binary);
}

export function detectWakeWord(text: string): { detected: boolean; request: string } {
  const cleaned = text.trim();
  if (!cleaned) {
    return { detected: false, request: "" };
  }
  const match = /^(?:hey[\s,]+)?ultron\b[\s,.:;!?-]*/i.exec(cleaned);
  if (!match) {
    return { detected: false, request: "" };
  }
  return { detected: true, request: cleaned.slice(match[0].length).trim() };
}

export function mergeChunks(chunks: Float32Array[]): Float32Array {
  let total = 0;
  for (const chunk of chunks) {
    total += chunk.length;
  }
  const merged = new Float32Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.length;
  }
  return merged;
}
