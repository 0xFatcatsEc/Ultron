import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowUp,
  Command,
  Cpu,
  FileText,
  LoaderCircle,
  Lock,
  Mic,
  MicOff,
  Moon,
  Radio,
  RotateCcw,
  Save,
  Settings2,
  ShieldCheck,
  Square,
  Sun,
  Terminal,
  Trash2,
  Volume2,
  VolumeX,
} from "lucide-react";
import { AboutDialog } from "./components/AboutDialog";
import { BrandMark } from "./components/BrandMark";
import { CommandPalette } from "./components/CommandPalette";
import { GuardPanel } from "./components/GuardPanel";
import { NeuralOrb, type OrbMood } from "./components/NeuralOrb";
import { PrivacyDialog } from "./components/PrivacyDialog";
import { ProviderDialog } from "./components/ProviderDialog";
import { StreamEntryView } from "./components/StreamEntryView";
import { UpdatePrompt } from "./components/UpdatePrompt";
import { installCrashReporter } from "./lib/privacy";
import {
  buildChatMessages,
  conversationFromEntries,
  conversationToEntries,
  createLocalId,
  EMPTY_PROVIDER_SETTINGS,
  maxTurnSequence,
  parseChatEvent,
  type ChatEvent,
  type ChatMessage,
  type ProviderSettings,
} from "./lib/chat";
import { parseComposerInput } from "./lib/commands";
import { parseDeepLink } from "./lib/deeplink";
import {
  formatTimestamp,
  parseGuardEvent,
  type GuardSnapshot,
} from "./lib/guard";
import { basename } from "./lib/format";
import {
  hasDesktopBridge,
  runShell,
  ShellBridgeError,
  toShellBridgeError,
  type BridgeState,
  type OpenedNote,
  type ShellStatus,
} from "./lib/shell";
import {
  applyTheme,
  nextTheme,
  readStoredTheme,
  storeTheme,
  themeLabel,
  type Theme,
} from "./lib/theme";
import {
  describeUpdateError,
  parseUpdateEvent,
  reduceUpdateEvent,
  startDownloading,
  type UpdatePromptState,
} from "./lib/update";
import { useVoice, type VoiceHandle } from "./lib/useVoice";
import {
  buildTranscript,
  suggestedTranscriptName,
  type StreamEntry,
} from "./lib/transcript";

type CommandName =
  | "status"
  | "open"
  | "save"
  | "theme"
  | "providers"
  | "about"
  | "help"
  | "clear";

type StreamDraft =
  | { role: "user"; text: string }
  | {
      role: "ultron";
      kind: "message";
      tone: "info" | "success" | "error";
      title: string;
      text: string;
    }
  | { role: "ultron"; kind: "status"; status: ShellStatus }
  | { role: "ultron"; kind: "note"; note: OpenedNote }
  | {
      role: "ultron";
      kind: "reply";
      text: string;
      provider?: string;
      model?: string;
      stopped?: boolean;
      error?: string;
    };

interface ActiveChat {
  requestId: string;
  replyId: string;
  messages: ChatMessage[];
  prompt: string;
  providerId: string;
  providerName: string;
  model: string;
}

const MOOD_COPY: Record<OrbMood, { label: string; detail: string }> = {
  dormant: {
    label: "Standing by",
    detail: "The local shell is ready for its next command.",
  },
  engaged: {
    label: "Awake",
    detail: "Type a message, or open a note to begin.",
  },
  working: {
    label: "Working",
    detail: "Talking to the Rust bridge on this machine.",
  },
  ready: {
    label: "Signal locked",
    detail: "Done. The reply is in the stream.",
  },
  alert: {
    label: "Fault",
    detail: "The last request did not complete. The detail is in the stream.",
  },
  connecting: {
    label: "Connecting",
    detail: "Opening a connection to the active provider.",
  },
  awaiting: {
    label: "Awaiting reply",
    detail: "The request is sent. Waiting for the model to start.",
  },
  streaming: {
    label: "Streaming",
    detail: "Receiving the reply token by token.",
  },
  listening: {
    label: "Listening",
    detail: "Capturing the microphone for on-device transcription.",
  },
  speaking: {
    label: "Speaking",
    detail: "Reading the reply aloud. Press Esc or use Voice › Stop Speaking to stop.",
  },
};

const BRIDGE_COPY: Record<BridgeState, string> = {
  checking: "Checking bridge",
  online: "Bridge online",
  offline: "Bridge offline",
  browser: "Browser preview",
};

const BRIDGE_TITLE: Record<BridgeState, string> = {
  checking: "Checking the local Rust bridge",
  online: "Local Rust bridge online",
  offline: "Local Rust bridge unavailable",
  browser: "Browser preview — native actions live in the desktop app",
};

const HELP_TEXT = [
  "/status — read real host, OS, CPU and bridge facts",
  "/open — open a local text note through the native dialog",
  "/save — save this session as a Markdown transcript",
  "/providers — add an Ollama or OpenAI-compatible provider",
  "/theme — switch between Ember and Daylight",
  "/about — version and bridge details",
  "/clear — start a fresh session",
  "",
  "Anything without a slash is sent to your active model provider. Replies stream into the stream; stop a reply from the composer.",
].join("\n");

function platformShortcutLabel(): string {
  if (typeof navigator === "undefined") {
    return "Ctrl K";
  }
  const platform = `${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`;
  return /Mac|iPhone|iPad|iPod/i.test(platform) ? "⌘K" : "Ctrl K";
}

export default function App() {
  const [theme, setTheme] = useState<Theme>(() => readStoredTheme());
  const [entries, setEntries] = useState<StreamEntry[]>([]);
  const [input, setInput] = useState("");
  const [mood, setMood] = useState<OrbMood>("dormant");
  const [busy, setBusy] = useState(false);
  const [bridge, setBridge] = useState<BridgeState>(() =>
    hasDesktopBridge() ? "checking" : "browser",
  );
  const [status, setStatus] = useState<ShellStatus | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [providersOpen, setProvidersOpen] = useState(false);
  const [guardOpen, setGuardOpen] = useState(false);
  const [privacyOpen, setPrivacyOpen] = useState(false);
  const [updatePrompt, setUpdatePrompt] = useState<UpdatePromptState>({ status: "idle" });
  const [guardSnapshot, setGuardSnapshot] = useState<GuardSnapshot | null>(null);
  const [providerSettings, setProviderSettings] = useState<ProviderSettings>(
    EMPTY_PROVIDER_SETTINGS,
  );
  const [moodDetail, setMoodDetail] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);
  const [retryReady, setRetryReady] = useState(false);

  const composerRef = useRef<HTMLTextAreaElement>(null);
  const streamEndRef = useRef<HTMLDivElement>(null);
  const sequenceRef = useRef(0);
  const busyRef = useRef(false);
  const moodTimerRef = useRef<number | null>(null);
  const entriesRef = useRef<StreamEntry[]>([]);
  const themeRef = useRef(theme);
  const statusRef = useRef(status);
  const modalOpenRef = useRef(false);
  const coldStartHandledRef = useRef(false);
  const providersRef = useRef(providerSettings);
  const activeChatRef = useRef<ActiveChat | null>(null);
  const retryRef = useRef<{ messages: ChatMessage[]; prompt: string } | null>(null);
  const conversationIdRef = useRef<string | null>(null);
  const conversationCreatedAtRef = useRef<string | null>(null);
  const requestCounterRef = useRef(0);
  const stoppingRef = useRef(false);
  const hydratedRef = useRef(false);
  const voiceRef = useRef<VoiceHandle | null>(null);
  const lastEscapeRef = useRef(0);
  const updateCheckedRef = useRef(false);

  themeRef.current = theme;
  statusRef.current = status;
  modalOpenRef.current = paletteOpen || aboutOpen || providersOpen || guardOpen || privacyOpen;
  providersRef.current = providerSettings;

  const clearMoodTimer = useCallback(() => {
    if (moodTimerRef.current !== null) {
      window.clearTimeout(moodTimerRef.current);
      moodTimerRef.current = null;
    }
  }, []);

  useEffect(() => {
    applyTheme(theme);
    storeTheme(theme);
  }, [theme]);

  useEffect(() => () => clearMoodTimer(), [clearMoodTimer]);

  const pushEntry = useCallback((draft: StreamDraft): StreamEntry => {
    sequenceRef.current += 1;
    const entry = {
      ...draft,
      id: `turn-${sequenceRef.current}`,
      at: new Date().toISOString(),
    } as StreamEntry;
    const next = [...entriesRef.current, entry];
    entriesRef.current = next;
    setEntries(next);
    return entry;
  }, []);

  const pushMessage = useCallback(
    (tone: "info" | "success" | "error", title: string, text: string) => {
      pushEntry({ role: "ultron", kind: "message", tone, title, text });
    },
    [pushEntry],
  );

  const updateEntry = useCallback((id: string, update: (entry: StreamEntry) => StreamEntry) => {
    const next = entriesRef.current.map((entry) => (entry.id === id ? update(entry) : entry));
    entriesRef.current = next;
    setEntries(next);
  }, []);

  const persistConversation = useCallback(
    (meta?: { providerId?: string; model?: string }) => {
      const id = conversationIdRef.current;
      if (!id || !hasDesktopBridge()) {
        return;
      }
      const activeProvider = providersRef.current.providers.find(
        (provider) => provider.id === providersRef.current.activeProviderId,
      );
      const conversation = conversationFromEntries(entriesRef.current, {
        id,
        createdAt: conversationCreatedAtRef.current ?? new Date().toISOString(),
        updatedAt: new Date().toISOString(),
        providerId: meta?.providerId ?? activeProvider?.id ?? null,
        model: meta?.model ?? activeProvider?.model ?? null,
      });
      if (!conversation) {
        return;
      }
      void runShell({ kind: "saveConversation", conversation }).catch(() => {});
    },
    [],
  );

  const settleMood = useCallback(
    (peak: OrbMood, delay = 2400) => {
      clearMoodTimer();
      setMood(peak);
      moodTimerRef.current = window.setTimeout(() => {
        moodTimerRef.current = null;
        setMood(document.activeElement === composerRef.current ? "engaged" : "dormant");
      }, delay);
    },
    [clearMoodTimer],
  );

  const startWork = useCallback(() => {
    busyRef.current = true;
    setBusy(true);
    clearMoodTimer();
    setMood("working");
  }, [clearMoodTimer]);

  const endWork = useCallback(() => {
    busyRef.current = false;
    setBusy(false);
  }, []);

  const focusComposer = useCallback(() => {
    composerRef.current?.focus();
    if (!busyRef.current) {
      clearMoodTimer();
      setMood("engaged");
    }
  }, [clearMoodTimer]);

  const clearSession = useCallback(() => {
    if (busyRef.current) {
      return;
    }
    entriesRef.current = [];
    setEntries([]);
    clearMoodTimer();
    setInput("");
    setMood("engaged");
    setMoodDetail(null);
    setStopping(false);
    setRetryReady(false);
    stoppingRef.current = false;
    retryRef.current = null;
    voiceRef.current?.stopSpeaking();
    conversationIdRef.current = null;
    conversationCreatedAtRef.current = null;
    window.setTimeout(() => composerRef.current?.focus(), 0);
  }, [clearMoodTimer]);

  const toggleTheme = useCallback(
    (announce = false, echo?: string) => {
      if (announce && echo) {
        pushEntry({ role: "user", text: echo });
      }
      const next = nextTheme(themeRef.current);
      themeRef.current = next;
      setTheme(next);
      if (announce) {
        pushMessage("success", "Appearance switched", `Ultron is now using ${themeLabel(next)}.`);
      }
    },
    [pushEntry, pushMessage],
  );

  const openPalette = useCallback(() => {
    setAboutOpen(false);
    setGuardOpen(false);
    setPrivacyOpen(false);
    setPaletteOpen(true);
  }, []);

  const togglePalette = useCallback(() => {
    setAboutOpen(false);
    setGuardOpen(false);
    setPrivacyOpen(false);
    setPaletteOpen((previous) => !previous);
  }, []);

  const closePalette = useCallback(() => {
    setPaletteOpen(false);
    window.setTimeout(() => composerRef.current?.focus(), 0);
  }, []);

  const openAbout = useCallback(() => {
    setPaletteOpen(false);
    setGuardOpen(false);
    setPrivacyOpen(false);
    setAboutOpen(true);
  }, []);

  const closeAbout = useCallback(() => {
    setAboutOpen(false);
    window.setTimeout(() => composerRef.current?.focus(), 0);
  }, []);

  const openProviders = useCallback(() => {
    setPaletteOpen(false);
    setAboutOpen(false);
    setGuardOpen(false);
    setPrivacyOpen(false);
    setProvidersOpen(true);
  }, []);

  const closeProviders = useCallback(() => {
    setProvidersOpen(false);
    window.setTimeout(() => composerRef.current?.focus(), 0);
  }, []);

  const refreshGuard = useCallback(async () => {
    if (!hasDesktopBridge()) {
      return;
    }
    try {
      const response = await runShell({ kind: "getGuardSnapshot" });
      if (response.kind === "guardSnapshot") {
        setGuardSnapshot(response.snapshot);
      }
    } catch {
      // The Guard panel shows the bridge state when the snapshot is unavailable.
    }
  }, []);

  const openGuard = useCallback(() => {
    setPaletteOpen(false);
    setAboutOpen(false);
    setProvidersOpen(false);
    setPrivacyOpen(false);
    setGuardOpen(true);
    void refreshGuard();
  }, [refreshGuard]);

  const closeGuard = useCallback(() => {
    setGuardOpen(false);
    window.setTimeout(() => composerRef.current?.focus(), 0);
  }, []);

  const openPrivacy = useCallback(() => {
    setPaletteOpen(false);
    setAboutOpen(false);
    setProvidersOpen(false);
    setGuardOpen(false);
    setPrivacyOpen(true);
  }, []);

  const closePrivacy = useCallback(() => {
    setPrivacyOpen(false);
    window.setTimeout(() => composerRef.current?.focus(), 0);
  }, []);

  const checkForUpdates = useCallback(async (manual: boolean) => {
    if (!hasDesktopBridge()) {
      if (manual) {
        setUpdatePrompt({
          status: "error",
          message:
            "Updates are checked inside the desktop app. This browser preview has no local bridge.",
        });
      }
      return;
    }
    setUpdatePrompt({ status: "checking" });
    try {
      const response = await runShell({ kind: "checkUpdate" });
      if (response.kind !== "updateInfo") {
        throw new Error("Unexpected response from the desktop bridge.");
      }
      const info = response.update;
      if (info.available && info.version) {
        setUpdatePrompt({ status: "available", info });
      } else if (manual) {
        setUpdatePrompt({
          status: "current",
          currentVersion: info.currentVersion,
          checkedAt: Date.now(),
        });
      } else {
        setUpdatePrompt({ status: "idle" });
      }
    } catch (cause) {
      const code = cause instanceof ShellBridgeError ? cause.code : null;
      if (!manual && code === "update-not-configured") {
        setUpdatePrompt({ status: "idle" });
        return;
      }
      setUpdatePrompt({ status: "error", message: describeUpdateError(cause) });
    }
  }, []);

  const installUpdate = useCallback(async () => {
    setUpdatePrompt((current) => startDownloading(current));
    try {
      const response = await runShell({ kind: "installUpdate" });
      if (response.kind === "updateInfo" && response.update.version) {
        setUpdatePrompt({ status: "ready", version: response.update.version });
      }
    } catch (cause) {
      setUpdatePrompt({ status: "error", message: describeUpdateError(cause) });
    }
  }, []);

  const restartApp = useCallback(() => {
    void runShell({ kind: "restartApp" }).catch(() => {});
  }, []);

  const dismissUpdate = useCallback(() => {
    setUpdatePrompt({ status: "idle" });
  }, []);

  const applyProviderSettings = useCallback((next: ProviderSettings) => {
    providersRef.current = next;
    setProviderSettings(next);
  }, []);

  const runCommand = useCallback(
    async (command: CommandName, options: { echo?: string | null } = {}) => {
      if (busyRef.current) {
        return;
      }
      const echo = options.echo === undefined ? `/${command}` : options.echo;

      if (command === "clear") {
        clearSession();
        return;
      }
      if (command === "about") {
        openAbout();
        return;
      }
      if (command === "providers") {
        openProviders();
        return;
      }
      if (command === "theme") {
        toggleTheme(true, echo ?? "/theme");
        return;
      }
      if (command === "help") {
        if (echo) {
          pushEntry({ role: "user", text: echo });
        }
        pushMessage("info", "Shell commands", HELP_TEXT);
        clearMoodTimer();
        setMood("engaged");
        return;
      }

      if (echo) {
        pushEntry({ role: "user", text: echo });
      }
      startWork();

      try {
        if (command === "status") {
          const response = await runShell({ kind: "status" });
          if (response.kind !== "status") {
            throw new ShellBridgeError(
              "invalid-response",
              "The desktop bridge returned an unexpected response.",
            );
          }
          statusRef.current = response.status;
          setStatus(response.status);
          setBridge("online");
          pushEntry({ role: "ultron", kind: "status", status: response.status });
          settleMood("ready");
          return;
        }

        if (command === "open") {
          const response = await runShell({ kind: "openNote" });
          if (response.kind === "cancelled") {
            pushMessage("info", "Open cancelled", "No note was opened. Your session is unchanged.");
            settleMood("ready", 1600);
            return;
          }
          if (response.kind !== "noteOpened") {
            throw new ShellBridgeError(
              "invalid-response",
              "The desktop bridge returned an unexpected response.",
            );
          }
          pushEntry({ role: "ultron", kind: "note", note: response.note });
          settleMood("ready");
          return;
        }

        const transcript = buildTranscript(entriesRef.current, {
          appVersion: statusRef.current?.appVersion ?? __APP_VERSION__,
        });
        const response = await runShell({
          kind: "saveTranscript",
          contents: transcript,
          suggestedName: suggestedTranscriptName(),
        });
        if (response.kind === "cancelled") {
          pushMessage("info", "Save cancelled", "No file was written. Your session is still here.");
          settleMood("ready", 1600);
          return;
        }
        if (response.kind !== "transcriptSaved") {
          throw new ShellBridgeError(
            "invalid-response",
            "The desktop bridge returned an unexpected response.",
          );
        }
        pushMessage(
          "success",
          "Transcript saved",
          `Saved ${basename(response.path)} to ${response.path}`,
        );
        settleMood("ready");
      } catch (error) {
        const bridgeError = toShellBridgeError(error);
        if (bridgeError.code === "bridge-unavailable") {
          pushMessage("info", "This action lives in the desktop app", bridgeError.message);
          settleMood("engaged", 1800);
          return;
        }
        if (command === "status") {
          setBridge(hasDesktopBridge() ? "offline" : "browser");
        }
        const title =
          command === "status"
            ? "Runtime check failed"
            : command === "open"
              ? "Could not open that note"
              : "Could not save the transcript";
        pushMessage("error", title, bridgeError.message);
        settleMood("alert", 3000);
      } finally {
        endWork();
      }
    },
    [
      clearMoodTimer,
      clearSession,
      endWork,
      openAbout,
      openProviders,
      pushEntry,
      pushMessage,
      settleMood,
      startWork,
      toggleTheme,
    ],
  );

  const runPaletteCommand = useCallback(
    (command: string) => {
      setPaletteOpen(false);
      const action = parseComposerInput(command);
      switch (action.kind) {
        case "freeText":
        case "unknown":
          return;
        case "clear":
          clearSession();
          return;
        case "about":
          setAboutOpen(true);
          return;
        case "providers":
          openProviders();
          return;
        case "theme":
          toggleTheme(true, "/theme");
          window.setTimeout(() => composerRef.current?.focus(), 0);
          return;
        case "help":
          void runCommand("help");
          window.setTimeout(() => composerRef.current?.focus(), 0);
          return;
        default:
          void runCommand(action.kind);
          window.setTimeout(() => composerRef.current?.focus(), 0);
      }
    },
    [clearSession, openProviders, runCommand, toggleTheme],
  );

  const finishChat = useCallback(
    (requestId: string, outcome: { stopped?: boolean; error?: boolean }) => {
      const active = activeChatRef.current;
      if (!active || active.requestId !== requestId) {
        return;
      }
      activeChatRef.current = null;
      busyRef.current = false;
      setBusy(false);
      stoppingRef.current = false;
      setStopping(false);
      clearMoodTimer();
      setMoodDetail(null);
      if (outcome.error || outcome.stopped) {
        retryRef.current = { messages: active.messages, prompt: active.prompt };
        setRetryReady(true);
        setMood(outcome.error ? "alert" : "engaged");
      } else {
        retryRef.current = null;
        setRetryReady(false);
        setMood("ready");
      }
      persistConversation({ providerId: active.providerId, model: active.model });
    },
    [clearMoodTimer, persistConversation],
  );

  const startChat = useCallback(
    async (rawPrompt: string, options: { retry?: boolean } = {}) => {
      if (busyRef.current || activeChatRef.current) {
        return;
      }
      voiceRef.current?.stopSpeaking();
      let messages: ChatMessage[];
      let prompt: string;
      if (options.retry) {
        const retry = retryRef.current;
        if (!retry) {
          return;
        }
        messages = retry.messages;
        prompt = retry.prompt;
      } else {
        prompt = rawPrompt.trim();
        if (!prompt) {
          return;
        }
        retryRef.current = null;
        setRetryReady(false);
        pushEntry({ role: "user", text: prompt });
        messages = buildChatMessages(entriesRef.current);
        if (!conversationIdRef.current) {
          conversationIdRef.current = createLocalId("conv");
          conversationCreatedAtRef.current = new Date().toISOString();
        }
      }

      if (!hasDesktopBridge()) {
        pushMessage(
          "info",
          "Chat runs inside the desktop app",
          "This browser preview has no bridge or keychain. Open the desktop build to chat with your configured provider.",
        );
        clearMoodTimer();
        setMood("engaged");
        persistConversation();
        return;
      }

      const settings = providersRef.current;
      const activeProvider =
        settings.providers.find((provider) => provider.id === settings.activeProviderId) ?? null;
      if (!activeProvider) {
        pushMessage(
          "info",
          "No model provider yet",
          "Add an Ollama or OpenAI-compatible provider, then choose it as active. Free text goes to the active provider. Opening the Providers dialog now.",
        );
        clearMoodTimer();
        setMood("engaged");
        persistConversation();
        openProviders();
        return;
      }

      let replyId: string | null = null;
      if (options.retry) {
        const entries = entriesRef.current;
        const last = entries[entries.length - 1];
        if (
          last &&
          last.role === "ultron" &&
          last.kind === "reply" &&
          (last.error || last.stopped)
        ) {
          replyId = last.id;
          const replacement: StreamEntry = {
            id: last.id,
            at: new Date().toISOString(),
            role: "ultron",
            kind: "reply",
            text: "",
            provider: activeProvider.name,
            model: activeProvider.model,
          };
          const next = entries.map((entry) => (entry.id === last.id ? replacement : entry));
          entriesRef.current = next;
          setEntries(next);
        }
      }
      if (!replyId) {
        const reply = pushEntry({
          role: "ultron",
          kind: "reply",
          text: "",
          provider: activeProvider.name,
          model: activeProvider.model,
        });
        replyId = reply.id;
      }

      requestCounterRef.current += 1;
      const requestId = `req-${Date.now().toString(36)}-${requestCounterRef.current}`;
      const active: ActiveChat = {
        requestId,
        replyId,
        messages,
        prompt,
        providerId: activeProvider.id,
        providerName: activeProvider.name,
        model: activeProvider.model,
      };
      activeChatRef.current = active;
      busyRef.current = true;
      setBusy(true);
      stoppingRef.current = false;
      setStopping(false);
      retryRef.current = null;
      setRetryReady(false);
      clearMoodTimer();
      setMood("connecting");
      setMoodDetail(`${activeProvider.name} · ${activeProvider.model}`);
      setInput("");

      try {
        const response = await runShell({
          kind: "startChat",
          requestId,
          providerId: activeProvider.id,
          messages,
        });
        if (response.kind !== "chatStarted") {
          throw new ShellBridgeError(
            "invalid-response",
            "The desktop bridge returned an unexpected response.",
          );
        }
        if (activeChatRef.current && activeChatRef.current.requestId === requestId) {
          active.providerName = response.provider;
          active.model = response.model;
          setMoodDetail(`${response.provider} · ${response.model}`);
          updateEntry(replyId, (entry) =>
            entry.role === "ultron" && entry.kind === "reply"
              ? { ...entry, provider: response.provider, model: response.model }
              : entry,
          );
        }
      } catch (error) {
        if (!activeChatRef.current || activeChatRef.current.requestId !== requestId) {
          return;
        }
        const bridgeError = toShellBridgeError(error);
        updateEntry(replyId, (entry) =>
          entry.role === "ultron" && entry.kind === "reply"
            ? { ...entry, error: bridgeError.message }
            : entry,
        );
        finishChat(requestId, { error: true });
      }
    },
    [
      clearMoodTimer,
      finishChat,
      openProviders,
      persistConversation,
      pushEntry,
      pushMessage,
      updateEntry,
    ],
  );

  const stopChat = useCallback(async () => {
    const active = activeChatRef.current;
    if (!active || stoppingRef.current) {
      return;
    }
    stoppingRef.current = true;
    setStopping(true);
    try {
      await runShell({ kind: "cancelChat", requestId: active.requestId });
    } catch (error) {
      stoppingRef.current = false;
      setStopping(false);
      if (activeChatRef.current && activeChatRef.current.requestId === active.requestId) {
        const bridgeError = toShellBridgeError(error);
        pushMessage("error", "Could not stop the reply", bridgeError.message);
      }
    }
  }, [pushMessage]);

  const retryLast = useCallback(() => {
    if (busyRef.current || activeChatRef.current || !retryRef.current) {
      return;
    }
    void startChat(retryRef.current.prompt, { retry: true });
  }, [startChat]);

  const voice = useVoice({
    bridge,
    onTranscript: (text) => {
      const action = parseComposerInput(text);
      if (action.kind === "freeText") {
        if (action.text) {
          void startChat(action.text);
        }
        return;
      }
      if (action.kind === "providers") {
        openProviders();
        return;
      }
      if (action.kind === "unknown") {
        pushEntry({ role: "user", text: text.trim() });
        pushMessage(
          "error",
          `Unknown command ${action.name}`,
          "Type /help to see the commands this shell understands.",
        );
        clearMoodTimer();
        setMood("engaged");
        return;
      }
      void runCommand(action.kind, { echo: text.trim() });
    },
  });
  voiceRef.current = voice;

  const emergencyStop = useCallback(() => {
    const handle = voiceRef.current;
    if (handle?.speaking) {
      handle.stopSpeaking();
    }
    if (handle?.listening) {
      handle.toggleListening();
    }
    if (!hasDesktopBridge()) {
      pushMessage("info", "Emergency stop", "No desktop actions are running in this browser preview.");
      return;
    }
    void runShell({ kind: "emergencyStop" })
      .then((response) => {
        if (response.kind !== "emergencyStopped") {
          return;
        }
        if (response.cancelledRuns > 0) {
          pushMessage(
            "success",
            "Emergency stop",
            `Stopped ${response.cancelledRuns} active action${response.cancelledRuns === 1 ? "" : "s"}.`,
          );
        } else {
          pushMessage("info", "Emergency stop", "No active actions were running.");
        }
        void refreshGuard();
      })
      .catch((error) => {
        pushMessage("error", "Emergency stop failed", toShellBridgeError(error).message);
      });
  }, [pushMessage, refreshGuard]);

  const handleChatEvent = useCallback(
    (event: ChatEvent) => {
      const active = activeChatRef.current;
      if (!active || active.requestId !== event.requestId) {
        return;
      }
      switch (event.kind) {
        case "phase":
          clearMoodTimer();
          active.providerName = event.provider;
          active.model = event.model;
          setMood(event.phase);
          setMoodDetail(`${event.provider} · ${event.model}`);
          updateEntry(active.replyId, (entry) =>
            entry.role === "ultron" && entry.kind === "reply"
              ? { ...entry, provider: event.provider, model: event.model }
              : entry,
          );
          break;
        case "delta":
          clearMoodTimer();
          setMood("streaming");
          updateEntry(active.replyId, (entry) =>
            entry.role === "ultron" && entry.kind === "reply"
              ? { ...entry, text: entry.text + event.text }
              : entry,
          );
          break;
        case "done": {
          const reply = entriesRef.current.find((entry) => entry.id === active.replyId);
          const replyText =
            reply && reply.role === "ultron" && reply.kind === "reply" ? reply.text : "";
          updateEntry(active.replyId, (entry) =>
            entry.role === "ultron" && entry.kind === "reply"
              ? { ...entry, stopped: event.stopped || undefined }
              : entry,
          );
          finishChat(event.requestId, { stopped: event.stopped });
          if (!event.stopped && replyText.trim()) {
            voiceRef.current?.speakReply(replyText);
          }
          break;
        }
        case "error":
          updateEntry(active.replyId, (entry) =>
            entry.role === "ultron" && entry.kind === "reply"
              ? { ...entry, error: event.message }
              : entry,
          );
          finishChat(event.requestId, { error: true });
          break;
      }
    },
    [clearMoodTimer, finishChat, updateEntry],
  );

  const submitInput = useCallback(() => {
    if (busyRef.current) {
      return;
    }
    const action = parseComposerInput(input);
    if (action.kind === "freeText") {
      if (!action.text) {
        return;
      }
      setInput("");
      void startChat(action.text);
      return;
    }
    if (action.kind === "providers") {
      setInput("");
      openProviders();
      return;
    }
    if (action.kind === "unknown") {
      pushEntry({ role: "user", text: input.trim() });
      pushMessage(
        "error",
        `Unknown command ${action.name}`,
        "Type /help to see the commands this shell understands.",
      );
      clearMoodTimer();
      setMood("engaged");
      setInput("");
      return;
    }

    setInput("");
    if (action.kind === "clear") {
      clearSession();
    } else if (action.kind === "about") {
      setAboutOpen(true);
    } else if (action.kind === "theme") {
      toggleTheme(true, "/theme");
    } else if (action.kind === "help") {
      void runCommand("help");
    } else {
      void runCommand(action.kind);
    }
  }, [
    clearMoodTimer,
    clearSession,
    input,
    openProviders,
    pushEntry,
    pushMessage,
    runCommand,
    startChat,
    toggleTheme,
  ]);

  const handleDeepLinks = useCallback(
    (urls: string[]) => {
      for (const raw of urls) {
        const result = parseDeepLink(raw);
        if (!result.ok) {
          pushMessage(
            "info",
            "Deep link not recognized",
            `${result.reason}\nReceived: ${result.raw}`,
          );
          continue;
        }
        const action = result.action;
        if (action.kind === "clear") {
          clearSession();
        } else if (action.kind === "status") {
          void runCommand("status", { echo: raw });
        } else if (action.kind === "open") {
          void runCommand("open", { echo: raw });
        } else if (action.kind === "help") {
          void runCommand("help", { echo: raw });
        }
      }
    },
    [clearSession, pushMessage, runCommand],
  );

  const handlersRef = useRef({
    runCommand,
    clearSession,
    toggleTheme,
    focusComposer,
    openPalette,
    togglePalette,
    openAbout,
    openProviders,
    openGuard,
    openPrivacy,
    checkForUpdates,
    emergencyStop,
    setPaletteOpen,
    setAboutOpen,
    handleChatEvent,
  });
  handlersRef.current = {
    runCommand,
    clearSession,
    toggleTheme,
    focusComposer,
    openPalette,
    togglePalette,
    openAbout,
    openProviders,
    openGuard,
    openPrivacy,
    checkForUpdates,
    emergencyStop,
    setPaletteOpen,
    setAboutOpen,
    handleChatEvent,
  };

  useEffect(() => {
    if (!hasDesktopBridge()) {
      setBridge("browser");
      return;
    }
    let cancelled = false;
    runShell({ kind: "status" })
      .then((response) => {
        if (cancelled) {
          return;
        }
        if (response.kind === "status") {
          statusRef.current = response.status;
          setStatus(response.status);
          setBridge("online");
        } else {
          setBridge("offline");
        }
      })
      .catch(() => {
        if (!cancelled) {
          setBridge("offline");
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!hasDesktopBridge()) {
      return;
    }
    return installCrashReporter((report) => {
      void runShell({
        kind: "reportCrash",
        reportKind: report.reportKind,
        message: report.message,
        stack: report.stack,
      }).catch(() => {
        // Crash reports are local and opt-in; a failed report must stay silent.
      });
    });
  }, []);

  useEffect(() => {
    if (bridge !== "online" || updateCheckedRef.current) {
      return;
    }
    updateCheckedRef.current = true;
    void checkForUpdates(false);
  }, [bridge, checkForUpdates]);

  useEffect(() => {
    if (bridge !== "online" || hydratedRef.current) {
      return;
    }
    hydratedRef.current = true;
    let cancelled = false;
    const hydrate = async () => {
      try {
        const response = await runShell({ kind: "getProviderSettings" });
        if (!cancelled && response.kind === "providerSettings") {
          providersRef.current = response.settings;
          setProviderSettings(response.settings);
        }
      } catch {
        // Provider settings stay empty when the backend cannot read them yet.
      }
      try {
        const listed = await runShell({ kind: "listConversations" });
        if (
          cancelled ||
          listed.kind !== "conversationsListed" ||
          listed.conversations.length === 0
        ) {
          return;
        }
        if (entriesRef.current.length > 0 || activeChatRef.current) {
          return;
        }
        const loaded = await runShell({
          kind: "loadConversation",
          id: listed.conversations[0].id,
        });
        if (cancelled || loaded.kind !== "conversationLoaded") {
          return;
        }
        if (entriesRef.current.length > 0 || activeChatRef.current) {
          return;
        }
        const restored = conversationToEntries(loaded.conversation);
        if (restored.length === 0) {
          return;
        }
        entriesRef.current = restored;
        setEntries(restored);
        sequenceRef.current = Math.max(maxTurnSequence(restored), restored.length);
        conversationIdRef.current = loaded.conversation.id;
        conversationCreatedAtRef.current = loaded.conversation.createdAt;
      } catch {
        // History restoration is best-effort; a fresh session still works.
      }
    };
    void hydrate();
    return () => {
      cancelled = true;
    };
  }, [bridge]);

  useEffect(() => {
    if (!hasDesktopBridge()) {
      return;
    }
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    const register = async () => {
      const [eventApi, deepLinkApi] = await Promise.all([
        import("@tauri-apps/api/event"),
        import("@tauri-apps/plugin-deep-link"),
      ]);

      const unlistenMenu = await eventApi.listen<string>("menu-action", (event) => {
        const handlers = handlersRef.current;
        switch (event.payload) {
          case "new-session":
            handlers.clearSession();
            break;
          case "open-note":
            void handlers.runCommand("open");
            break;
          case "save-transcript":
            void handlers.runCommand("save");
            break;
          case "command-palette":
            handlers.openPalette();
            break;
          case "toggle-theme":
            handlers.toggleTheme(false);
            break;
          case "focus-composer":
            handlers.focusComposer();
            break;
          case "about":
            handlers.openAbout();
            break;
          case "help":
            void handlers.runCommand("help");
            break;
          case "push-to-talk":
            voiceRef.current?.toggleListening();
            break;
          case "toggle-wake-word":
            voiceRef.current?.toggleWakeWord();
            break;
          case "toggle-mute":
            voiceRef.current?.toggleMute();
            break;
          case "stop-speaking":
            voiceRef.current?.stopSpeaking();
            break;
          case "open-guard":
            handlers.openGuard();
            break;
          case "privacy":
            handlers.openPrivacy();
            break;
          case "check-updates":
            void handlers.checkForUpdates(true);
            break;
          case "emergency-stop":
            handlers.emergencyStop();
            break;
          default:
            break;
        }
      });
      if (disposed) {
        unlistenMenu();
        return;
      }
      unlisteners.push(unlistenMenu);

      const unlistenUpdate = await eventApi.listen<unknown>("update-event", (event) => {
        const parsed = parseUpdateEvent(event.payload);
        if (parsed) {
          setUpdatePrompt((current) => reduceUpdateEvent(current, parsed));
        }
      });
      if (disposed) {
        unlistenUpdate();
        return;
      }
      unlisteners.push(unlistenUpdate);

      const unlistenChat = await eventApi.listen<unknown>("chat-event", (event) => {
        const parsed = parseChatEvent(event.payload);
        if (parsed) {
          handlersRef.current.handleChatEvent(parsed);
        }
      });
      if (disposed) {
        unlistenChat();
        return;
      }
      unlisteners.push(unlistenChat);

      const unlistenGuard = await eventApi.listen<unknown>("guard-event", (event) => {
        const parsed = parseGuardEvent(event.payload);
        if (!parsed) {
          return;
        }
        if (parsed.kind === "runUpdated") {
          setGuardSnapshot((current) => {
            if (!current) {
              return current;
            }
            const runs = current.runs.some((run) => run.id === parsed.run.id)
              ? current.runs.map((run) => (run.id === parsed.run.id ? parsed.run : run))
              : [parsed.run, ...current.runs];
            return {
              ...current,
              runs: [...runs].sort((a, b) => b.createdAtMs - a.createdAtMs),
            };
          });
        } else if (parsed.kind === "activity") {
          setGuardSnapshot((current) =>
            current
              ? {
                  ...current,
                  activity: [
                    parsed.entry,
                    ...current.activity.filter((entry) => entry.id !== parsed.entry.id),
                  ].slice(0, 200),
                }
              : current,
          );
        } else if (parsed.kind === "reminderAdded") {
          setGuardSnapshot((current) =>
            current
              ? {
                  ...current,
                  reminders: current.reminders.some(
                    (reminder) => reminder.id === parsed.reminder.id,
                  )
                    ? current.reminders
                    : [...current.reminders, parsed.reminder],
                }
              : current,
          );
        } else if (parsed.kind === "reminderDue") {
          setGuardSnapshot((current) =>
            current
              ? {
                  ...current,
                  reminders: current.reminders.map((reminder) =>
                    reminder.id === parsed.reminder.id
                      ? { ...reminder, notified: true }
                      : reminder,
                  ),
                }
              : current,
          );
          pushMessage(
            "info",
            "Reminder",
            `${parsed.reminder.title} · due ${formatTimestamp(parsed.reminder.dueAtMs)}`,
          );
        }
      });
      if (disposed) {
        unlistenGuard();
        return;
      }
      unlisteners.push(unlistenGuard);

      const unlistenLinks = await deepLinkApi.onOpenUrl((urls) => handleDeepLinks(urls));
      if (disposed) {
        unlistenLinks();
        return;
      }
      unlisteners.push(unlistenLinks);

      if (!coldStartHandledRef.current) {
        coldStartHandledRef.current = true;
        const current = await deepLinkApi.getCurrent();
        if (!disposed && current && current.length > 0) {
          handleDeepLinks(current);
        }
      }
    };

    register().catch(() => {
      // Native events are optional when the bridge is still starting.
    });

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [handleDeepLinks]);

  useEffect(() => {
    const onVoiceKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !modalOpenRef.current && voiceRef.current?.speaking) {
        event.preventDefault();
        voiceRef.current.stopSpeaking();
      }
    };
    window.addEventListener("keydown", onVoiceKey);
    return () => window.removeEventListener("keydown", onVoiceKey);
  }, []);

  useEffect(() => {
    if (hasDesktopBridge()) {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey) {
        return;
      }
      const key = event.key.toLowerCase();
      const handlers = handlersRef.current;
      if (key === "k") {
        event.preventDefault();
        handlers.togglePalette();
        return;
      }
      if (modalOpenRef.current) {
        return;
      }
      switch (key) {
        case "o":
          event.preventDefault();
          void handlers.runCommand("open");
          break;
        case "s":
          event.preventDefault();
          void handlers.runCommand("save");
          break;
        case "n":
          event.preventDefault();
          handlers.clearSession();
          break;
        case "l":
          event.preventDefault();
          handlers.focusComposer();
          break;
        case "d":
          if (event.shiftKey) {
            event.preventDefault();
            handlers.toggleTheme(false);
          }
          break;
        default:
          break;
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    const textarea = composerRef.current;
    if (!textarea) {
      return;
    }
    textarea.style.height = "auto";
    const nextHeight = Math.min(textarea.scrollHeight, 132);
    if (nextHeight > 0) {
      textarea.style.height = `${nextHeight}px`;
    }
  }, [input]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.repeat) {
        return;
      }
      const now = performance.now();
      if (now - lastEscapeRef.current <= 700) {
        lastEscapeRef.current = 0;
        event.preventDefault();
        handlersRef.current.emergencyStop();
      } else {
        lastEscapeRef.current = now;
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    if (entries.length === 0) {
      return;
    }
    const end = streamEndRef.current;
    const reduced =
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    end?.scrollIntoView?.({ block: "end", behavior: reduced ? "auto" : "smooth" });
  }, [entries]);

  const displayMood: OrbMood = voice.orbMood ?? mood;
  const moodCopy = MOOD_COPY[displayMood];
  const stageDetail = voice.orbMood ? voice.stateLabel : (moodDetail ?? moodCopy.detail);
  const nextThemeName = themeLabel(nextTheme(theme));
  const shortcutLabel = platformShortcutLabel();
  const streaming = busy && activeChatRef.current !== null;
  const modalOpen = paletteOpen || aboutOpen || providersOpen || guardOpen || privacyOpen;

  return (
    <>
    <div
      className={`app${modalOpen ? " app--modal" : ""}`}
      inert={modalOpen ? true : undefined}
    >
      <header className="topbar">
        <div className="brand">
          <BrandMark className="brand__mark" size={38} />
          <div className="brand__copy">
            <span className="brand__name">ULTRON</span>
            <span className="brand__sub">Command deck · 04</span>
          </div>
        </div>
        <div className="topbar__spacer" />
        <div
          className="bridge"
          data-state={bridge}
          role="status"
          aria-label={BRIDGE_TITLE[bridge]}
          title={BRIDGE_TITLE[bridge]}
        >
          <span className="bridge__dot" aria-hidden="true" />
          <span className="bridge__text">{BRIDGE_COPY[bridge]}</span>
        </div>
        <div className="topbar__actions">
          <button
            type="button"
            className="cmd-trigger"
            aria-label={`Open command palette (${shortcutLabel})`}
            onClick={openPalette}
          >
            <Command size={16} aria-hidden="true" />
            <span className="cmd-trigger__label">Commands</span>
            <kbd>{shortcutLabel}</kbd>
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label="Guarded actions"
            title="Guarded actions"
            onClick={openGuard}
          >
            <ShieldCheck size={18} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label="Privacy"
            title="Privacy"
            onClick={openPrivacy}
          >
            <Lock size={18} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label="Model providers"
            title="Model providers"
            onClick={openProviders}
          >
            <Settings2 size={18} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label={`Switch to ${nextThemeName} appearance`}
            title={`Switch to ${nextThemeName} appearance`}
            onClick={() => toggleTheme(false)}
          >
            {theme === "dark" ? (
              <Sun size={18} aria-hidden="true" />
            ) : (
              <Moon size={18} aria-hidden="true" />
            )}
          </button>
        </div>
      </header>

      <div className="deck">
        <section className="stage" aria-label="Neural core">
          <div className="stage__top">
            <p className="micro">Neural core</p>
            <span className="micro micro--plain">Shell / 04</span>
          </div>
          <div className="stage__orb">
            <NeuralOrb mood={displayMood} theme={theme} />
          </div>
          <div className="stage__readout">
            <div className="stage__state">
              <span className="stage__mood">{moodCopy.label}</span>
              <span className="stage__detail">{stageDetail}</span>
            </div>
            <div className="stage__meta">
              <span>Bridge</span>
              <strong>{status ? `Tauri ${status.tauriVersion}` : "Tauri 2"}</strong>
            </div>
          </div>
        </section>

        <main className="console">
          <div className="console__inner">
            <section className="hero" aria-labelledby="hero-title">
              <p className="hero__kicker">Command deck · Shell 04</p>
              <h1 id="hero-title">
                <span className="hero__line">The desk is awake.</span>
                <span className="hero__line hero__line--accent">Every change, previewed.</span>
              </h1>
              <p className="hero__lede">
                Preview file, clipboard, reminder and UI steps before they run. Approve changes,
                cancel mid-run, or press Esc twice for emergency stop. Voice, the orb quick panel
                and your active model provider stay close.
              </p>
            </section>

            <section className="composer-section" aria-label="Local composer">
              <div className="composer__label-row">
                <p className="micro">Composer</p>
                <span className="composer__hint">Enter runs · Shift+Enter adds a line</span>
              </div>
              <form
                className="composer"
                aria-busy={busy}
                onSubmit={(event) => {
                  event.preventDefault();
                  submitInput();
                }}
              >
                <label className="sr-only" htmlFor="composer-input">
                  Message or shell command
                </label>
                <textarea
                  id="composer-input"
                  ref={composerRef}
                  className="composer__input"
                  rows={1}
                  value={input}
                  onChange={(event) => setInput(event.target.value)}
                  onFocus={() => {
                    if (!busyRef.current && mood === "dormant") {
                      clearMoodTimer();
                      setMood("engaged");
                    }
                  }}
                  onBlur={() => {
                    if (!busyRef.current && mood === "engaged") {
                      setMood("dormant");
                    }
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && !event.shiftKey) {
                      event.preventDefault();
                      submitInput();
                    }
                  }}
                  placeholder="Message Ultron or type /status, /providers, /help"
                  readOnly={busy}
                  spellCheck={false}
                  autoCapitalize="off"
                  autoCorrect="off"
                  autoComplete="off"
                />
                {streaming ? (
                  <button
                    type="button"
                    className="composer__submit composer__submit--stop"
                    aria-label={stopping ? "Stopping reply" : "Stop reply"}
                    title="Stop reply"
                    onClick={() => void stopChat()}
                    disabled={stopping}
                  >
                    {stopping ? (
                      <LoaderCircle className="spin" size={18} aria-hidden="true" />
                    ) : (
                      <Square size={15} aria-hidden="true" />
                    )}
                  </button>
                ) : (
                  <button
                    type="submit"
                    className="composer__submit"
                    aria-label={busy ? "Running command" : "Send message or run command"}
                    disabled={busy || !input.trim()}
                  >
                    {busy ? (
                      <LoaderCircle className="spin" size={18} aria-hidden="true" />
                    ) : (
                      <ArrowUp size={18} aria-hidden="true" />
                    )}
                  </button>
                )}
              </form>
              <div className="voice-bar" role="group" aria-label="Voice controls">
                <span
                  className={`voice-state voice-state--${voice.state}`}
                  role="status"
                  aria-live="polite"
                >
                  <span className="voice-state__dot" aria-hidden="true" />
                  {voice.stateLabel}
                </span>
                <button
                  type="button"
                  className={`quick-button voice-button${voice.listening ? " voice-button--active" : ""}`}
                  onClick={voice.toggleListening}
                  aria-pressed={voice.listening}
                  aria-label={voice.listening ? "Stop listening" : "Push to talk"}
                >
                  {voice.listening ? (
                    <Square size={14} aria-hidden="true" />
                  ) : (
                    <Mic size={16} aria-hidden="true" />
                  )}
                  {voice.listening ? "Stop" : "Talk"}
                </button>
                <button
                  type="button"
                  className="quick-button"
                  onClick={voice.toggleWakeWord}
                  aria-pressed={voice.settings.wakeWord}
                >
                  <Radio size={15} aria-hidden="true" />
                  Wake word {voice.settings.wakeWord ? "on" : "off"}
                </button>
                <button
                  type="button"
                  className="quick-button"
                  onClick={voice.toggleAutoSpeak}
                  aria-pressed={voice.settings.autoSpeak}
                >
                  <Volume2 size={15} aria-hidden="true" />
                  Speak replies {voice.settings.autoSpeak ? "on" : "off"}
                </button>
                <button
                  type="button"
                  className="quick-button"
                  onClick={voice.toggleMute}
                  aria-pressed={voice.settings.muted}
                >
                  {voice.settings.muted ? (
                    <MicOff size={15} aria-hidden="true" />
                  ) : (
                    <VolumeX size={15} aria-hidden="true" />
                  )}
                  {voice.settings.muted ? "Unmute" : "Mute"}
                </button>
                {voice.speaking ? (
                  <button
                    type="button"
                    className="quick-button quick-button--danger"
                    onClick={voice.stopSpeaking}
                  >
                    <Square size={14} aria-hidden="true" />
                    Stop speech
                  </button>
                ) : null}
              </div>
              {(voice.notice ||
                (voice.capabilities && !voice.capabilities.sttAvailable) ||
                !voice.speechSupported) && (
                <p className="voice-hint" role="status">
                  {voice.notice
                    ? voice.notice
                    : voice.capabilities && !voice.capabilities.sttAvailable
                      ? voice.capabilities.detail
                      : "Speech output is not available in this runtime; replies stay as text."}
                </p>
              )}
              <div className="quick-row" role="group" aria-label="Quick shell actions">
                <button
                  type="button"
                  className="quick-button"
                  onClick={openProviders}
                >
                  <Settings2 size={16} aria-hidden="true" />
                  Providers
                </button>
                <button
                  type="button"
                  className="quick-button"
                  onClick={() => void runCommand("status")}
                  disabled={busy}
                >
                  <Cpu size={16} aria-hidden="true" />
                  Check runtime
                </button>
                <button
                  type="button"
                  className="quick-button"
                  onClick={() => void runCommand("open")}
                  disabled={busy}
                >
                  <FileText size={16} aria-hidden="true" />
                  Open a note
                </button>
                <button
                  type="button"
                  className="quick-button"
                  onClick={() => void runCommand("save")}
                  disabled={busy}
                >
                  <Save size={16} aria-hidden="true" />
                  Save transcript
                </button>
                <button
                  type="button"
                  className="quick-button"
                  onClick={openGuard}
                >
                  <ShieldCheck size={16} aria-hidden="true" />
                  Guarded actions
                </button>
                {retryReady && !busy ? (
                  <button
                    type="button"
                    className="quick-button quick-button--retry"
                    onClick={retryLast}
                  >
                    <RotateCcw size={16} aria-hidden="true" />
                    Retry last reply
                  </button>
                ) : null}
              </div>
            </section>

            <UpdatePrompt
              state={updatePrompt}
              bridgeOnline={bridge === "online"}
              onInstall={() => void installUpdate()}
              onRestart={restartApp}
              onDismiss={dismissUpdate}
              onRetry={() => void checkForUpdates(true)}
            />

            <section className="stream" aria-labelledby="stream-title">
              <div className="stream__head">
                <h2 id="stream-title" className="micro">
                  Session stream
                </h2>
                <span className="stream__rule" aria-hidden="true" />
                <span className="stream__count">
                  {entries.length} {entries.length === 1 ? "entry" : "entries"}
                </span>
                <button
                  type="button"
                  className="icon-button icon-button--ghost"
                  aria-label="Clear session stream"
                  title="Clear session stream"
                  onClick={clearSession}
                  disabled={busy || entries.length === 0}
                >
                  <Trash2 size={16} aria-hidden="true" />
                </button>
              </div>

              {entries.length === 0 ? (
                <div className="empty">
                  <span className="empty__mark">
                    <Terminal size={20} aria-hidden="true" />
                  </span>
                  <div>
                    <p className="empty__title">The deck is quiet.</p>
                    <p className="empty__text">
                      Type a message or press Talk to speak to your active model provider.
                      Open <code className="inline-code">/providers</code> to connect one, or
                      preview a multi-step action in Guarded actions.
                    </p>
                  </div>
                </div>
              ) : (
                <ol className="stream__list" aria-live="polite" aria-relevant="additions">
                  {entries.map((entry) => (
                    <StreamEntryView key={entry.id} entry={entry} />
                  ))}
                </ol>
              )}
              <div ref={streamEndRef} aria-hidden="true" />
            </section>

            <footer className="console__footer">
              <span>Phase 05 · Release and updates</span>
              <span className="footer__sep" aria-hidden="true" />
              <span>Signed updates · crash reports off by default</span>
              <span className="footer__sep" aria-hidden="true" />
              <span>v{__APP_VERSION__}</span>
            </footer>
          </div>
        </main>
      </div>
    </div>

      {paletteOpen ? <CommandPalette onClose={closePalette} onSelect={runPaletteCommand} /> : null}
      {aboutOpen ? <AboutDialog status={status} bridge={bridge} onClose={closeAbout} /> : null}
      {privacyOpen ? <PrivacyDialog bridge={bridge} onClose={closePrivacy} /> : null}
      {guardOpen ? (
        <GuardPanel
          snapshot={guardSnapshot}
          bridge={bridge}
          onClose={closeGuard}
          onRefresh={refreshGuard}
        />
      ) : null}
      {providersOpen ? (
        <ProviderDialog
          settings={providerSettings}
          bridge={bridge}
          onClose={closeProviders}
          onSettingsChange={applyProviderSettings}
        />
      ) : null}
    </>
  );
}
