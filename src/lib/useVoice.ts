import { useCallback, useEffect, useRef, useState } from "react";
import type { OrbMood } from "../components/NeuralOrb";
import { runShell, ShellBridgeError, toShellBridgeError, type BridgeState } from "./shell";
import {
  bytesToBase64,
  detectWakeWord,
  downsampleTo16k,
  encodeWavPcm16,
  isSilent,
  loadVoiceSettings,
  mergeChunks,
  orbMoodForVoice,
  saveVoiceSettings,
  voiceStateLabel,
  type VoiceCapabilities,
  type VoiceSettings,
  type VoiceState,
} from "./voice";

const TARGET_RATE = 16_000;
const MAX_RECORD_MS = 30_000;
const WAKE_CHUNK_MS = 4_500;
const MIN_SPEECH_MS = 650;
const SILENCE_HOLD_MS = 1_100;
const SILENCE_THRESHOLD = 0.012;

type CaptureMode = "push" | "wake";

export interface VoiceHandle {
  state: VoiceState;
  stateLabel: string;
  capabilities: VoiceCapabilities | null;
  settings: VoiceSettings;
  speechSupported: boolean;
  micSupported: boolean;
  listening: boolean;
  speaking: boolean;
  orbMood: OrbMood | null;
  notice: string | null;
  toggleListening: () => void;
  stopSpeaking: () => void;
  speakReply: (text: string) => void;
  toggleMute: () => void;
  toggleWakeWord: () => void;
  toggleAutoSpeak: () => void;
  refreshCapabilities: () => void;
  clearNotice: () => void;
}

interface UseVoiceOptions {
  bridge: BridgeState;
  onTranscript: (text: string) => void;
}

export function useVoice({ bridge, onTranscript }: UseVoiceOptions): VoiceHandle {
  const [state, setState] = useState<VoiceState>(() =>
    loadVoiceSettings().muted ? "muted" : "idle",
  );
  const [settings, setSettings] = useState<VoiceSettings>(() => loadVoiceSettings());
  const [capabilities, setCapabilities] = useState<VoiceCapabilities | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [speechSupported] = useState(
    () =>
      typeof window !== "undefined" &&
      "speechSynthesis" in window &&
      typeof window.SpeechSynthesisUtterance !== "undefined",
  );
  const [micSupported] = useState(
    () =>
      typeof navigator !== "undefined" &&
      typeof navigator.mediaDevices?.getUserMedia === "function",
  );

  const stateRef = useRef(state);
  const settingsRef = useRef(settings);
  const bridgeRef = useRef(bridge);
  const onTranscriptRef = useRef(onTranscript);
  const recordingRef = useRef(false);
  const modeRef = useRef<CaptureMode | null>(null);
  const wakeActiveRef = useRef(false);
  const awaitingCommandRef = useRef(false);
  const recordStartRef = useRef(0);
  const silenceSinceRef = useRef(0);
  const chunksRef = useRef<Float32Array[]>([]);
  const streamRef = useRef<MediaStream | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const sourceRef = useRef<MediaStreamAudioSourceNode | null>(null);
  const processorRef = useRef<ScriptProcessorNode | null>(null);
  const utteranceRef = useRef<SpeechSynthesisUtterance | null>(null);
  const startCaptureRef = useRef<(mode: CaptureMode) => Promise<void>>(async () => {});
  const finishCaptureRef = useRef<() => Promise<void>>(async () => {});
  const speechNoticeShownRef = useRef(false);
  const mountedRef = useRef(true);

  stateRef.current = state;
  settingsRef.current = settings;
  bridgeRef.current = bridge;
  onTranscriptRef.current = onTranscript;

  const announce = useCallback((message: string | null) => {
    if (mountedRef.current) {
      setNotice(message);
    }
  }, []);

  const applyState = useCallback((next: VoiceState) => {
    stateRef.current = next;
    if (mountedRef.current) {
      setState(next);
    }
    if (bridgeRef.current === "online") {
      void runShell({ kind: "setVoiceState", state: next }).catch(() => {});
    }
  }, []);

  const updateSettings = useCallback((patch: Partial<VoiceSettings>) => {
    const next = { ...settingsRef.current, ...patch };
    settingsRef.current = next;
    saveVoiceSettings(next);
    if (mountedRef.current) {
      setSettings(next);
    }
  }, []);

  const cleanupCapture = useCallback(() => {
    recordingRef.current = false;
    try {
      processorRef.current?.disconnect();
    } catch {
      // Already disconnected.
    }
    try {
      sourceRef.current?.disconnect();
    } catch {
      // Already disconnected.
    }
    processorRef.current = null;
    sourceRef.current = null;
    if (audioCtxRef.current) {
      void audioCtxRef.current.close().catch(() => {});
      audioCtxRef.current = null;
    }
    streamRef.current?.getTracks().forEach((track) => track.stop());
    streamRef.current = null;
  }, []);

  const stopSpeaking = useCallback(() => {
    if (utteranceRef.current) {
      utteranceRef.current = null;
      try {
        window.speechSynthesis?.cancel();
      } catch {
        // Nothing to cancel.
      }
    }
    if (stateRef.current === "speaking") {
      applyState("idle");
    }
  }, [applyState]);

  const finishCapture = useCallback(async () => {
    if (!recordingRef.current) {
      return;
    }
    recordingRef.current = false;
    const mode = modeRef.current;
    modeRef.current = null;
    const sampleRate = audioCtxRef.current?.sampleRate ?? 48_000;
    cleanupCapture();
    const chunks = chunksRef.current;
    chunksRef.current = [];
    const merged = mergeChunks(chunks);

    if (merged.length === 0 || isSilent(merged, SILENCE_THRESHOLD)) {
      if (mode === "wake" && wakeActiveRef.current && settingsRef.current.wakeWord && !settingsRef.current.muted) {
        void startCaptureRef.current("wake");
        return;
      }
      applyState(settingsRef.current.muted ? "muted" : "idle");
      if (mode === "push") {
        announce("No speech was detected.");
      }
      return;
    }

    const wav = encodeWavPcm16(downsampleTo16k(merged, sampleRate), TARGET_RATE);
    const audioBase64 = bytesToBase64(wav);
    applyState("transcribing");
    try {
      const response = await runShell({
        kind: "transcribe",
        audioBase64,
        sampleRate: TARGET_RATE,
      });
      if (response.kind !== "transcribed") {
        throw new ShellBridgeError(
          "invalid-response",
          "The desktop bridge returned an unexpected response.",
        );
      }
      const text = response.text.trim();
      if (mode === "wake") {
        if (awaitingCommandRef.current) {
          awaitingCommandRef.current = false;
          if (text) {
            wakeActiveRef.current = false;
            applyState("thinking");
            onTranscriptRef.current(text);
            return;
          }
        }
        const wake = detectWakeWord(text);
        if (wake.detected) {
          if (wake.request) {
            wakeActiveRef.current = false;
            applyState("thinking");
            onTranscriptRef.current(wake.request);
            return;
          }
          awaitingCommandRef.current = true;
          announce("Ultron is listening for your request.");
        }
        if (wakeActiveRef.current && settingsRef.current.wakeWord && !settingsRef.current.muted) {
          void startCaptureRef.current("wake");
          return;
        }
        applyState(settingsRef.current.muted ? "muted" : "idle");
        return;
      }
      if (!text) {
        applyState("idle");
        announce("No speech was recognized.");
        return;
      }
      applyState("thinking");
      onTranscriptRef.current(text);
    } catch (error) {
      const bridgeError = toShellBridgeError(error);
      applyState("error");
      announce(bridgeError.message);
      if (
        mode === "wake" &&
        wakeActiveRef.current &&
        settingsRef.current.wakeWord &&
        !settingsRef.current.muted &&
        bridgeError.code !== "stt-unavailable" &&
        bridgeError.code !== "stt-model-missing" &&
        bridgeError.code !== "bridge-unavailable"
      ) {
        void startCaptureRef.current("wake");
      }
    }
  }, [announce, applyState, cleanupCapture]);

  const startCapture = useCallback(
    async (mode: CaptureMode) => {
      if (!micSupported) {
        announce("Microphone capture is not available in this runtime.");
        applyState("error");
        return;
      }
      if (settingsRef.current.muted) {
        announce("Voice is muted. Unmute to talk.");
        return;
      }
      if (bridgeRef.current !== "online") {
        announce("Voice capture runs inside the desktop app.");
        return;
      }
      if (recordingRef.current) {
        return;
      }
      if (mode === "push" && stateRef.current === "speaking") {
        stopSpeaking();
      }
      announce(null);
      let stream: MediaStream;
      try {
        stream = await navigator.mediaDevices.getUserMedia({
          audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true },
        });
      } catch {
        announce("Microphone permission was denied or no input device was found.");
        applyState("error");
        return;
      }
      if (
        settingsRef.current.muted ||
        recordingRef.current ||
        (mode === "wake" && !settingsRef.current.wakeWord)
      ) {
        stream.getTracks().forEach((track) => track.stop());
        return;
      }
      const AudioCtor =
        window.AudioContext ??
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!AudioCtor) {
        stream.getTracks().forEach((track) => track.stop());
        announce("Web audio capture is not available in this runtime.");
        applyState("error");
        return;
      }
      const ctx = new AudioCtor();
      const source = ctx.createMediaStreamSource(stream);
      const processor = ctx.createScriptProcessor(4096, 1, 1);
      chunksRef.current = [];
      silenceSinceRef.current = 0;
      recordStartRef.current = performance.now();
      processor.onaudioprocess = (event) => {
        if (!recordingRef.current) {
          return;
        }
        const data = event.inputBuffer.getChannelData(0);
        chunksRef.current.push(new Float32Array(data));
        const now = performance.now();
        const elapsed = now - recordStartRef.current;
        if (isSilent(data, SILENCE_THRESHOLD)) {
          if (!silenceSinceRef.current) {
            silenceSinceRef.current = now;
          }
        } else {
          silenceSinceRef.current = 0;
        }
        const silenceMs = silenceSinceRef.current ? now - silenceSinceRef.current : 0;
        const maxMs = mode === "wake" ? WAKE_CHUNK_MS : MAX_RECORD_MS;
        if (elapsed >= maxMs || (elapsed >= MIN_SPEECH_MS && silenceMs >= SILENCE_HOLD_MS)) {
          void finishCaptureRef.current();
        }
      };
      source.connect(processor);
      processor.connect(ctx.destination);
      streamRef.current = stream;
      audioCtxRef.current = ctx;
      sourceRef.current = source;
      processorRef.current = processor;
      recordingRef.current = true;
      modeRef.current = mode;
      if (mode === "wake") {
        wakeActiveRef.current = true;
      } else {
        wakeActiveRef.current = false;
        awaitingCommandRef.current = false;
      }
      applyState("listening");
    },
    [announce, applyState, micSupported, stopSpeaking],
  );

  useEffect(() => {
    startCaptureRef.current = startCapture;
    finishCaptureRef.current = finishCapture;
  }, [finishCapture, startCapture]);

  const cancelCapture = useCallback(() => {
    chunksRef.current = [];
    modeRef.current = null;
    cleanupCapture();
  }, [cleanupCapture]);

  const toggleListening = useCallback(() => {
    if (settingsRef.current.muted) {
      announce("Voice is muted. Unmute to talk.");
      return;
    }
    if (recordingRef.current) {
      const mode = modeRef.current;
      if (mode === "push") {
        void finishCaptureRef.current();
        return;
      }
      wakeActiveRef.current = false;
      awaitingCommandRef.current = false;
      cancelCapture();
      void startCaptureRef.current("push");
      return;
    }
    if (stateRef.current === "transcribing") {
      announce("Still transcribing the last clip.");
      return;
    }
    void startCaptureRef.current("push");
  }, [announce, cancelCapture]);

  const toggleMute = useCallback(() => {
    const nextMuted = !settingsRef.current.muted;
    updateSettings({ muted: nextMuted });
    if (nextMuted) {
      stopSpeaking();
      wakeActiveRef.current = false;
      awaitingCommandRef.current = false;
      cancelCapture();
      applyState("muted");
    } else {
      announce(null);
      applyState("idle");
      if (settingsRef.current.wakeWord && micSupported) {
        void startCaptureRef.current("wake");
      }
    }
  }, [announce, applyState, cancelCapture, micSupported, stopSpeaking, updateSettings]);

  const toggleWakeWord = useCallback(() => {
    const nextWake = !settingsRef.current.wakeWord;
    updateSettings({ wakeWord: nextWake });
    announce(null);
    if (!nextWake) {
      wakeActiveRef.current = false;
      awaitingCommandRef.current = false;
      if (recordingRef.current && modeRef.current === "wake") {
        cancelCapture();
        applyState(settingsRef.current.muted ? "muted" : "idle");
      }
      return;
    }
    if (settingsRef.current.muted) {
      announce("Wake word is on; unmute to start listening.");
      return;
    }
    if (recordingRef.current && modeRef.current === "wake") {
      return;
    }
    if (recordingRef.current) {
      cancelCapture();
    }
    void startCaptureRef.current("wake");
  }, [announce, applyState, cancelCapture, updateSettings]);

  const toggleAutoSpeak = useCallback(() => {
    const nextAuto = !settingsRef.current.autoSpeak;
    updateSettings({ autoSpeak: nextAuto });
    announce(null);
    if (!nextAuto) {
      stopSpeaking();
    }
  }, [announce, stopSpeaking, updateSettings]);

  const speakReply = useCallback(
    (text: string) => {
      const current = settingsRef.current;
      if (!current.autoSpeak || current.muted) {
        return;
      }
      const trimmed = text.trim();
      if (!trimmed) {
        return;
      }
      if (!speechSupported) {
        if (!speechNoticeShownRef.current) {
          speechNoticeShownRef.current = true;
          announce("Speech output is not available in this runtime; replies stay as text.");
        }
        return;
      }
      try {
        window.speechSynthesis.cancel();
      } catch {
        // No active utterance.
      }
      const utterance = new window.SpeechSynthesisUtterance(trimmed.slice(0, 4000));
      utterance.lang = navigator.language || "en-US";
      utterance.rate = 1.02;
      utterance.onstart = () => {
        if (!settingsRef.current.muted) {
          applyState("speaking");
        }
      };
      utterance.onend = () => {
        if (utteranceRef.current === utterance) {
          utteranceRef.current = null;
          if (stateRef.current === "speaking") {
            applyState("idle");
          }
        }
      };
      utterance.onerror = () => {
        if (utteranceRef.current === utterance) {
          utteranceRef.current = null;
          if (stateRef.current === "speaking") {
            applyState("idle");
          }
        }
      };
      utteranceRef.current = utterance;
      try {
        window.speechSynthesis.speak(utterance);
      } catch {
        utteranceRef.current = null;
        announce("Speech output could not start.");
      }
    },
    [announce, applyState, speechSupported],
  );

  const refreshCapabilities = useCallback(() => {
    if (bridgeRef.current !== "online") {
      setCapabilities(null);
      return;
    }
    void runShell({ kind: "getVoiceCapabilities" })
      .then((response) => {
        if (mountedRef.current && response.kind === "voiceCapabilities") {
          setCapabilities(response.capabilities);
        }
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    refreshCapabilities();
  }, [bridge, refreshCapabilities]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      wakeActiveRef.current = false;
      awaitingCommandRef.current = false;
      cleanupCapture();
      if (utteranceRef.current) {
        utteranceRef.current = null;
        try {
          window.speechSynthesis?.cancel();
        } catch {
          // Nothing to cancel.
        }
      }
    };
  }, [cleanupCapture]);

  const clearNotice = useCallback(() => announce(null), [announce]);

  return {
    state,
    stateLabel: voiceStateLabel(state),
    capabilities,
    settings,
    speechSupported,
    micSupported,
    listening: state === "listening",
    speaking: state === "speaking",
    orbMood: orbMoodForVoice(state),
    notice,
    toggleListening,
    stopSpeaking,
    speakReply,
    toggleMute,
    toggleWakeWord,
    toggleAutoSpeak,
    refreshCapabilities,
    clearNotice,
  };
}
