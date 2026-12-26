import { useEffect, useState } from "react";
import { parseChatEvent } from "../lib/chat";
import { runShell } from "../lib/shell";
import { readStoredTheme } from "../lib/theme";
import { orbMoodForVoice, parseVoiceStateEvent } from "../lib/voice";
import { NeuralOrb, type OrbMood } from "./NeuralOrb";

const MOOD_LABELS: Record<OrbMood, string> = {
  dormant: "Standing by",
  engaged: "Awake",
  working: "Working",
  ready: "Ready",
  alert: "Fault",
  connecting: "Connecting",
  awaiting: "Awaiting reply",
  streaming: "Streaming",
  listening: "Listening",
  speaking: "Speaking",
};

export function OrbPanel() {
  const [mood, setMood] = useState<OrbMood>("dormant");
  const [theme] = useState(() => readStoredTheme());

  useEffect(() => {
    document.documentElement.dataset.view = "orb";
    return () => {
      delete document.documentElement.dataset.view;
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const register = async () => {
      const eventApi = await import("@tauri-apps/api/event");
      const unlistenChat = await eventApi.listen<unknown>("chat-event", (event) => {
        const parsed = parseChatEvent(event.payload);
        if (!parsed) {
          return;
        }
        if (parsed.kind === "phase") {
          setMood(parsed.phase);
        } else if (parsed.kind === "delta") {
          setMood("streaming");
        } else if (parsed.kind === "done") {
          setMood(parsed.stopped ? "engaged" : "ready");
        } else if (parsed.kind === "error") {
          setMood("alert");
        }
      });
      const unlistenVoice = await eventApi.listen<unknown>("voice-state", (event) => {
        const state = parseVoiceStateEvent(event.payload);
        if (!state) {
          return;
        }
        const next = orbMoodForVoice(state);
        if (next) {
          setMood(next);
        } else if (state === "error") {
          setMood("alert");
        } else if (state === "muted") {
          setMood("dormant");
        }
      });
      if (disposed) {
        unlistenChat();
        unlistenVoice();
        return;
      }
      unlisteners.push(unlistenChat, unlistenVoice);
    };
    void register().catch(() => {});
    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, []);

  return (
    <main className="orb-panel" aria-label="Ultron quick panel">
      <div className="orb-panel__drag" data-tauri-drag-region>
        <span className="orb-panel__title">Ultron</span>
        <span className="orb-panel__state" role="status" aria-live="polite">
          {MOOD_LABELS[mood]}
        </span>
      </div>
      <div className="orb-panel__orb">
        <NeuralOrb mood={mood} theme={theme} />
      </div>
      <button
        type="button"
        className="orb-panel__open"
        onClick={() => void runShell({ kind: "showMainWindow" }).catch(() => {})}
      >
        Open deck
      </button>
    </main>
  );
}
