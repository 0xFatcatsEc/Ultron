import { invoke } from "@tauri-apps/api/core";
import type {
  ChatMessage,
  Conversation,
  ConversationSummary,
  ProviderSettings,
  SaveProviderInput,
} from "./chat";
import type {
  ActionRun,
  GuardConfig,
  GuardSnapshot,
  Reminder,
  Routine,
  RoutineStep,
} from "./guard";
import type { PrivacySettings } from "./privacy";
import type { UpdateInfo } from "./update";
import type { VoiceCapabilities, VoiceState } from "./voice";

export interface ShellStatus {
  appName: string;
  appVersion: string;
  tauriVersion: string;
  os: string;
  osName: string;
  arch: string;
  hostname: string;
  logicalCpus: number;
  pid: number;
}

export interface OpenedNote {
  name: string;
  path: string;
  extension: string;
  sizeBytes: number;
  modifiedMs: number | null;
  content: string;
}

export type ShellRequest =
  | { kind: "status" }
  | { kind: "openNote" }
  | { kind: "saveTranscript"; contents: string; suggestedName: string }
  | { kind: "getProviderSettings" }
  | { kind: "saveProvider"; provider: SaveProviderInput }
  | { kind: "deleteProvider"; id: string }
  | { kind: "setActiveProvider"; id: string }
  | {
      kind: "startChat";
      requestId: string;
      providerId: string | null;
      messages: ChatMessage[];
    }
  | { kind: "cancelChat"; requestId: string }
  | { kind: "saveConversation"; conversation: Conversation }
  | { kind: "loadConversation"; id: string }
  | { kind: "listConversations" }
  | { kind: "deleteConversation"; id: string }
  | { kind: "getVoiceCapabilities" }
  | { kind: "transcribe"; audioBase64: string; sampleRate: number }
  | { kind: "setVoiceState"; state: VoiceState }
  | { kind: "toggleQuickPanel" }
  | { kind: "showMainWindow" }
  | { kind: "getGuardSnapshot" }
  | {
      kind: "previewAction";
      title?: string;
      source?: string;
      steps: RoutineStep[];
    }
  | { kind: "decideAction"; runId: string; approve: boolean }
  | { kind: "cancelAction"; runId: string }
  | { kind: "emergencyStop" }
  | { kind: "addAllowedRoot" }
  | { kind: "removeAllowedRoot"; path: string }
  | { kind: "saveRoutine"; id?: string; name: string; steps: RoutineStep[] }
  | { kind: "deleteRoutine"; id: string }
  | { kind: "addReminder"; title: string; dueAtMs: number }
  | { kind: "completeReminder"; id: string }
  | { kind: "deleteReminder"; id: string }
  | { kind: "checkUpdate" }
  | { kind: "installUpdate" }
  | { kind: "restartApp" }
  | { kind: "getPrivacySettings" }
  | { kind: "setCrashReports"; enabled: boolean }
  | { kind: "reportCrash"; reportKind: string; message: string; stack: string }
  | { kind: "clearCrashReports" };

export type ShellResponse =
  | { kind: "status"; status: ShellStatus }
  | { kind: "noteOpened"; note: OpenedNote }
  | { kind: "transcriptSaved"; path: string }
  | { kind: "cancelled" }
  | { kind: "providerSettings"; settings: ProviderSettings }
  | { kind: "providerSaved"; settings: ProviderSettings }
  | { kind: "providerDeleted"; settings: ProviderSettings }
  | { kind: "activeProviderSet"; settings: ProviderSettings }
  | { kind: "chatStarted"; requestId: string; provider: string; model: string }
  | { kind: "chatCancelRequested"; requestId: string; wasActive: boolean }
  | { kind: "conversationSaved"; summary: ConversationSummary }
  | { kind: "conversationLoaded"; conversation: Conversation }
  | { kind: "conversationsListed"; conversations: ConversationSummary[] }
  | { kind: "conversationDeleted"; id: string; removed: boolean }
  | { kind: "voiceCapabilities"; capabilities: VoiceCapabilities }
  | { kind: "transcribed"; text: string; engine: string }
  | { kind: "voiceStateSet"; state: VoiceState }
  | { kind: "quickPanelToggled"; visible: boolean }
  | { kind: "mainWindowShown" }
  | { kind: "guardSnapshot"; snapshot: GuardSnapshot }
  | { kind: "actionPreviewed"; run: ActionRun }
  | { kind: "actionDecided"; run: ActionRun }
  | { kind: "actionCancelRequested"; runId: string; cancelled: boolean }
  | { kind: "emergencyStopped"; cancelledRuns: number }
  | { kind: "allowedRootAdded"; config: GuardConfig }
  | { kind: "allowedRootRemoved"; config: GuardConfig }
  | { kind: "routineSaved"; routine: Routine }
  | { kind: "routineDeleted"; removed: boolean }
  | { kind: "reminderAdded"; reminder: Reminder }
  | { kind: "reminderCompleted"; reminder: Reminder }
  | { kind: "reminderDeleted"; removed: boolean }
  | { kind: "updateInfo"; update: UpdateInfo }
  | { kind: "privacySettings"; settings: PrivacySettings }
  | { kind: "crashReportsSet"; settings: PrivacySettings }
  | { kind: "crashReported"; recorded: boolean }
  | { kind: "crashReportsCleared"; removed: number };

export interface ShellErrorShape {
  code: string;
  message: string;
}

export type BridgeState = "checking" | "online" | "offline" | "browser";

export class ShellBridgeError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "ShellBridgeError";
    this.code = code;
  }
}

export type ShellTransport = (request: ShellRequest) => Promise<unknown>;

const tauriTransport: ShellTransport = (request) =>
  invoke<ShellResponse>("shell", { request });

export function hasDesktopBridge(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

function isShellErrorShape(value: unknown): value is ShellErrorShape {
  return (
    typeof value === "object" &&
    value !== null &&
    "code" in value &&
    "message" in value &&
    typeof (value as ShellErrorShape).code === "string" &&
    typeof (value as ShellErrorShape).message === "string"
  );
}

export function toShellBridgeError(value: unknown): ShellBridgeError {
  if (value instanceof ShellBridgeError) {
    return value;
  }
  if (isShellErrorShape(value)) {
    return new ShellBridgeError(value.code, value.message);
  }
  if (value instanceof Error) {
    return new ShellBridgeError("bridge-failed", value.message);
  }
  if (typeof value === "string" && value.trim()) {
    return new ShellBridgeError("bridge-failed", value);
  }
  return new ShellBridgeError(
    "bridge-failed",
    "The desktop bridge returned an unexpected response.",
  );
}

function assertShellResponse(value: unknown): ShellResponse {
  if (typeof value !== "object" || value === null || !("kind" in value)) {
    throw new ShellBridgeError(
      "invalid-response",
      "The desktop bridge returned an unexpected response.",
    );
  }
  const kind = (value as { kind: unknown }).kind;
  if (
    kind === "status" ||
    kind === "noteOpened" ||
    kind === "transcriptSaved" ||
    kind === "cancelled" ||
    kind === "providerSettings" ||
    kind === "providerSaved" ||
    kind === "providerDeleted" ||
    kind === "activeProviderSet" ||
    kind === "chatStarted" ||
    kind === "chatCancelRequested" ||
    kind === "conversationSaved" ||
    kind === "conversationLoaded" ||
    kind === "conversationsListed" ||
    kind === "conversationDeleted" ||
    kind === "voiceCapabilities" ||
    kind === "transcribed" ||
    kind === "voiceStateSet" ||
    kind === "quickPanelToggled" ||
    kind === "mainWindowShown" ||
    kind === "guardSnapshot" ||
    kind === "actionPreviewed" ||
    kind === "actionDecided" ||
    kind === "actionCancelRequested" ||
    kind === "emergencyStopped" ||
    kind === "allowedRootAdded" ||
    kind === "allowedRootRemoved" ||
    kind === "routineSaved" ||
    kind === "routineDeleted" ||
    kind === "reminderAdded" ||
    kind === "reminderCompleted" ||
    kind === "reminderDeleted" ||
    kind === "updateInfo" ||
    kind === "privacySettings" ||
    kind === "crashReportsSet" ||
    kind === "crashReported" ||
    kind === "crashReportsCleared"
  ) {
    return value as ShellResponse;
  }
  throw new ShellBridgeError(
    "invalid-response",
    "The desktop bridge returned an unexpected response.",
  );
}

export async function runShell(
  request: ShellRequest,
  transport: ShellTransport = tauriTransport,
): Promise<ShellResponse> {
  if (transport === tauriTransport && !hasDesktopBridge()) {
    throw new ShellBridgeError(
      "bridge-unavailable",
      "Native actions run inside the Ultron desktop app. This browser preview has no Tauri bridge.",
    );
  }
  try {
    return assertShellResponse(await transport(request));
  } catch (error) {
    throw toShellBridgeError(error);
  }
}
