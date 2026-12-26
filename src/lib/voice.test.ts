import { describe, expect, it } from "vitest";
import {
  bytesToBase64,
  DEFAULT_VOICE_SETTINGS,
  detectWakeWord,
  downsampleTo16k,
  encodeWavPcm16,
  isSilent,
  mergeChunks,
  orbMoodForVoice,
  parseVoiceSettings,
  parseVoiceStateEvent,
  rms,
  voiceStateLabel,
} from "./voice";

describe("voice state helpers", () => {
  it("parses voice-state events from strings and objects", () => {
    expect(parseVoiceStateEvent("listening")).toBe("listening");
    expect(parseVoiceStateEvent({ state: "speaking" })).toBe("speaking");
    expect(parseVoiceStateEvent({ state: "unknown" })).toBeNull();
    expect(parseVoiceStateEvent(42)).toBeNull();
  });

  it("maps real voice states to orb moods", () => {
    expect(orbMoodForVoice("listening")).toBe("listening");
    expect(orbMoodForVoice("transcribing")).toBe("working");
    expect(orbMoodForVoice("thinking")).toBe("working");
    expect(orbMoodForVoice("speaking")).toBe("speaking");
    expect(orbMoodForVoice("idle")).toBeNull();
    expect(orbMoodForVoice("muted")).toBeNull();
    expect(voiceStateLabel("transcribing")).toBe("Transcribing on device");
  });

  it("validates stored voice settings", () => {
    expect(parseVoiceSettings(null)).toEqual(DEFAULT_VOICE_SETTINGS);
    expect(parseVoiceSettings({ muted: true, wakeWord: "yes" })).toEqual({
      muted: true,
      wakeWord: false,
      autoSpeak: true,
    });
    expect(parseVoiceSettings({ muted: false, wakeWord: true, autoSpeak: false })).toEqual({
      muted: false,
      wakeWord: true,
      autoSpeak: false,
    });
  });
});

describe("wake word detection", () => {
  it("accepts ultron with optional hey prefix and punctuation", () => {
    expect(detectWakeWord("Ultron, open the note")).toEqual({
      detected: true,
      request: "open the note",
    });
    expect(detectWakeWord("hey ultron what is the time?")).toEqual({
      detected: true,
      request: "what is the time?",
    });
    expect(detectWakeWord("Hey, Ultron")).toEqual({ detected: true, request: "" });
  });

  it("ignores phrases without the wake word at the start", () => {
    expect(detectWakeWord("tell ultron hello")).toEqual({ detected: false, request: "" });
    expect(detectWakeWord("")).toEqual({ detected: false, request: "" });
  });
});

describe("audio encoding", () => {
  it("encodes a valid 16-bit mono PCM WAV header and samples", () => {
    const samples = new Float32Array([0, 0.5, -0.5, 1]);
    const wav = encodeWavPcm16(samples, 16_000);
    const view = new DataView(wav.buffer, wav.byteOffset, wav.byteLength);
    const ascii = (start: number, length: number) =>
      String.fromCharCode(...wav.subarray(start, start + length));
    expect(ascii(0, 4)).toBe("RIFF");
    expect(ascii(8, 4)).toBe("WAVE");
    expect(ascii(12, 4)).toBe("fmt ");
    expect(ascii(36, 4)).toBe("data");
    expect(view.getUint32(4, true)).toBe(36 + samples.length * 2);
    expect(view.getUint16(20, true)).toBe(1);
    expect(view.getUint16(22, true)).toBe(1);
    expect(view.getUint32(24, true)).toBe(16_000);
    expect(view.getUint32(40, true)).toBe(samples.length * 2);
    expect(view.getInt16(44, true)).toBe(0);
    expect(view.getInt16(46, true)).toBe(Math.round(0.5 * 0x7fff));
    expect(view.getInt16(48, true)).toBe(Math.round(-0.5 * 0x8000));
    expect(view.getInt16(50, true)).toBe(0x7fff);
    expect(wav.byteLength).toBe(44 + samples.length * 2);
  });

  it("downsamples 48 kHz audio to 16 kHz by averaging windows", () => {
    const input = new Float32Array(480);
    input.fill(1);
    const output = downsampleTo16k(input, 48_000);
    expect(output.length).toBe(160);
    expect(output[0]).toBeCloseTo(1);
    const already = new Float32Array([0.25, 0.5]);
    const same = downsampleTo16k(already, 16_000);
    expect(same).toEqual(already);
    expect(same).not.toBe(already);
  });

  it("computes loudness and silence honestly", () => {
    expect(rms(new Float32Array())).toBe(0);
    expect(isSilent(new Float32Array(10))).toBe(true);
    expect(isSilent(new Float32Array(10).fill(0.4))).toBe(false);
    const merged = mergeChunks([new Float32Array([1, 2]), new Float32Array([3])]);
    expect(Array.from(merged)).toEqual([1, 2, 3]);
  });

  it("base64 encodes bytes in chunks", () => {
    const bytes = new Uint8Array(40_000).fill(65);
    const encoded = bytesToBase64(bytes);
    expect(encoded.length).toBe(Math.ceil(40_000 / 3) * 4);
    expect(encoded.startsWith("QUFB")).toBe(true);
  });
});
