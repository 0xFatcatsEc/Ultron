export type ToolRisk = "readOnly" | "localWrite" | "externalSend" | "destructive";

export interface ToolSpec {
  name: string;
  description: string;
  risk: ToolRisk;
}

export interface ApprovalTicket {
  ticketId: string;
  callId: string;
  tool: string;
  argumentsHash: string;
  issuedAtMs: number;
  expiresAtMs: number;
}

export type RunStatus =
  | "preview"
  | "running"
  | "completed"
  | "cancelled"
  | "failed"
  | "emergencyStopped";

export type StepStatus = "pending" | "running" | "done" | "failed" | "cancelled" | "skipped";

export interface StepApproval {
  required: boolean;
  decision: "auto" | "pending" | "approved" | "denied";
  ticket: ApprovalTicket | null;
}

export interface ChangeRecord {
  kind: string;
  summary: string;
  path: string | null;
  beforeBytes: number | null;
  afterBytes: number | null;
  diff: string | null;
  detail: string | null;
}

export interface StepView {
  id: string;
  tool: string;
  arguments: Record<string, unknown>;
  risk: ToolRisk;
  requiresApproval: boolean;
  preview: string;
  approval: StepApproval;
  status: StepStatus;
  summary: string | null;
  detail: string | null;
  error: string | null;
  changes: ChangeRecord[];
}

export interface ActionRun {
  id: string;
  title: string;
  source: string;
  status: RunStatus;
  createdAtMs: number;
  startedAtMs: number | null;
  finishedAtMs: number | null;
  note: string | null;
  steps: StepView[];
}

export interface ActivityEntry {
  id: string;
  runId: string;
  stepId: string;
  atMs: number;
  tool: string;
  summary: string;
  outcome: string;
  detail: string | null;
  changes: ChangeRecord[];
}

export interface Reminder {
  id: string;
  title: string;
  dueAtMs: number;
  createdAtMs: number;
  done: boolean;
  notified: boolean;
  completedAtMs: number | null;
}

export interface RoutineStep {
  tool: string;
  arguments: Record<string, unknown>;
}

export interface Routine {
  id: string;
  name: string;
  steps: RoutineStep[];
  createdAtMs: number;
  updatedAtMs: number;
}

export interface GuardConfig {
  allowedRoots: string[];
}

export interface GuardSnapshot {
  config: GuardConfig;
  workspaceRoot: string;
  tools: ToolSpec[];
  runs: ActionRun[];
  activity: ActivityEntry[];
  reminders: Reminder[];
  routines: Routine[];
}

export type GuardEvent =
  | { kind: "runUpdated"; run: ActionRun }
  | { kind: "activity"; entry: ActivityEntry }
  | { kind: "reminderAdded"; reminder: Reminder }
  | { kind: "reminderDue"; reminder: Reminder };

const RUN_STATUSES: RunStatus[] = [
  "preview",
  "running",
  "completed",
  "cancelled",
  "failed",
  "emergencyStopped",
];

const STEP_STATUSES: StepStatus[] = [
  "pending",
  "running",
  "done",
  "failed",
  "cancelled",
  "skipped",
];

const RISKS: ToolRisk[] = ["readOnly", "localWrite", "externalSend", "destructive"];

export function isRunStatus(value: unknown): value is RunStatus {
  return typeof value === "string" && (RUN_STATUSES as string[]).includes(value);
}

export function isStepStatus(value: unknown): value is StepStatus {
  return typeof value === "string" && (STEP_STATUSES as string[]).includes(value);
}

export function isToolRisk(value: unknown): value is ToolRisk {
  return typeof value === "string" && (RISKS as string[]).includes(value);
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function parseGuardEvent(value: unknown): GuardEvent | null {
  if (!isObject(value) || typeof value.kind !== "string") {
    return null;
  }
  switch (value.kind) {
    case "runUpdated": {
      const run = value.run;
      if (isObject(run) && typeof run.id === "string" && isRunStatus(run.status)) {
        return value as unknown as GuardEvent;
      }
      return null;
    }
    case "activity": {
      const entry = value.entry;
      if (isObject(entry) && typeof entry.id === "string" && typeof entry.summary === "string") {
        return value as unknown as GuardEvent;
      }
      return null;
    }
    case "reminderAdded":
    case "reminderDue": {
      const reminder = value.reminder;
      if (isObject(reminder) && typeof reminder.id === "string") {
        return value as unknown as GuardEvent;
      }
      return null;
    }
    default:
      return null;
  }
}

export function riskLabel(risk: ToolRisk): string {
  switch (risk) {
    case "readOnly":
      return "Read only";
    case "localWrite":
      return "Local change";
    case "externalSend":
      return "External send";
    case "destructive":
      return "Destructive";
  }
}

export function runStatusLabel(status: RunStatus): string {
  switch (status) {
    case "preview":
      return "Awaiting approval";
    case "running":
      return "Running";
    case "completed":
      return "Completed";
    case "cancelled":
      return "Cancelled";
    case "failed":
      return "Failed";
    case "emergencyStopped":
      return "Stopped";
  }
}

export function stepStatusLabel(status: StepStatus): string {
  switch (status) {
    case "pending":
      return "Pending";
    case "running":
      return "Running";
    case "done":
      return "Done";
    case "failed":
      return "Failed";
    case "cancelled":
      return "Cancelled";
    case "skipped":
      return "Skipped";
  }
}

export function approvalLabel(step: StepView): string {
  switch (step.approval.decision) {
    case "auto":
      return "No approval needed";
    case "pending":
      return "Needs your approval";
    case "approved":
      return "Approved";
    case "denied":
      return "Declined";
  }
}

export function formatTimestamp(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "—";
  }
  try {
    return new Date(ms).toLocaleString();
  } catch {
    return new Date(ms).toISOString();
  }
}

export function toLocalDatetimeInput(ms: number): string {
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(
    date.getHours(),
  )}:${pad(date.getMinutes())}`;
}

export function datetimeInputToMs(value: string): number {
  const ms = new Date(value).getTime();
  return Number.isFinite(ms) ? ms : 0;
}

export interface FieldSpec {
  key: string;
  label: string;
  kind: "text" | "textarea" | "select" | "datetime";
  placeholder?: string;
  optional?: boolean;
  trim?: boolean;
  argKey?: string;
  options?: Array<{ value: string; label: string }>;
}

export const TOOL_FIELDS: Record<string, FieldSpec[]> = {
  "file.search": [
    { key: "query", label: "Search for", kind: "text", placeholder: "phrase", trim: true },
    {
      key: "root",
      label: "Folder (optional)",
      kind: "text",
      optional: true,
      trim: true,
      placeholder: "First allowed folder",
    },
  ],
  "file.read": [{ key: "path", label: "File path", kind: "text", placeholder: "notes.md", trim: true }],
  "file.write": [
    { key: "path", label: "File path", kind: "text", placeholder: "notes.md", trim: true },
    {
      key: "mode",
      label: "Mode",
      kind: "select",
      options: [
        { value: "overwrite", label: "Overwrite" },
        { value: "append", label: "Append" },
      ],
    },
    { key: "content", label: "Content", kind: "textarea", placeholder: "Text to write" },
  ],
  "clipboard.read": [],
  "clipboard.write": [{ key: "text", label: "Clipboard text", kind: "textarea" }],
  "reminder.add": [
    { key: "title", label: "Reminder", kind: "text", placeholder: "Stand up", trim: true },
    { key: "dueAt", label: "Due", kind: "datetime", argKey: "dueAtMs" },
  ],
  "ui.open": [
    { key: "target", label: "Link or allowed file", kind: "text", placeholder: "https://…", trim: true },
  ],
  "ui.type": [{ key: "text", label: "Text to type", kind: "textarea" }],
  "ui.send": [{ key: "text", label: "Message to send", kind: "textarea" }],
  "ui.post": [{ key: "text", label: "Post text", kind: "textarea" }],
  "ui.buy": [{ key: "text", label: "Confirmation text", kind: "textarea" }],
  "ui.delete": [
    { key: "text", label: "Text to type first (optional)", kind: "textarea", optional: true },
  ],
};

export interface StepDraft {
  id: string;
  tool: string;
  fields: Record<string, string>;
}

export function defaultFields(tool: string, nowMs: number): Record<string, string> {
  const fields: Record<string, string> = {};
  for (const spec of TOOL_FIELDS[tool] ?? []) {
    if (spec.kind === "select") {
      fields[spec.key] = spec.options?.[0]?.value ?? "";
    } else if (spec.kind === "datetime") {
      fields[spec.key] = toLocalDatetimeInput(nowMs + 60 * 60 * 1000);
    } else {
      fields[spec.key] = "";
    }
  }
  return fields;
}

export function newStepDraft(tool: string, nowMs: number, id: string): StepDraft {
  return { id, tool, fields: defaultFields(tool, nowMs) };
}

export function buildStepArguments(tool: string, fields: Record<string, string>): Record<string, unknown> {
  const args: Record<string, unknown> = {};
  for (const spec of TOOL_FIELDS[tool] ?? []) {
    if (spec.kind === "datetime") {
      args[spec.argKey ?? spec.key] = datetimeInputToMs(fields[spec.key] ?? "");
      continue;
    }
    let raw = fields[spec.key] ?? "";
    if (spec.kind === "select") {
      raw = raw || spec.options?.[0]?.value || "";
    }
    if (spec.trim) {
      raw = raw.trim();
    }
    if (spec.optional && raw === "") {
      continue;
    }
    args[spec.argKey ?? spec.key] = raw;
  }
  return args;
}

export function draftsToSteps(drafts: StepDraft[]): RoutineStep[] {
  return drafts.map((draft) => ({
    tool: draft.tool,
    arguments: buildStepArguments(draft.tool, draft.fields),
  }));
}

export function draftFromStep(step: RoutineStep, index: number, nowMs: number): StepDraft {
  const fields = defaultFields(step.tool, nowMs);
  for (const spec of TOOL_FIELDS[step.tool] ?? []) {
    const raw = step.arguments[spec.argKey ?? spec.key];
    if (raw === undefined || raw === null) {
      continue;
    }
    if (spec.kind === "datetime" && typeof raw === "number") {
      fields[spec.key] = toLocalDatetimeInput(raw);
    } else if (typeof raw === "string") {
      fields[spec.key] = raw;
    } else {
      fields[spec.key] = String(raw);
    }
  }
  return { id: `step-${index + 1}`, tool: step.tool, fields };
}
