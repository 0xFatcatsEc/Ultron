import { describe, expect, it } from "vitest";
import {
  approvalLabel,
  buildStepArguments,
  datetimeInputToMs,
  defaultFields,
  draftFromStep,
  draftsToSteps,
  formatTimestamp,
  newStepDraft,
  parseGuardEvent,
  riskLabel,
  runStatusLabel,
  toLocalDatetimeInput,
  type ActionRun,
  type StepView,
} from "./guard";

const sampleRun: ActionRun = {
  id: "run-1",
  title: "Write note",
  source: "pilot",
  status: "preview",
  createdAtMs: 1000,
  startedAtMs: null,
  finishedAtMs: null,
  note: null,
  steps: [],
};

const sampleStep: StepView = {
  id: "step-1",
  tool: "file.write",
  arguments: { path: "notes.md", content: "hello" },
  risk: "localWrite",
  requiresApproval: true,
  preview: "Write 5 bytes to /workspace/notes.md",
  approval: { required: true, decision: "pending", ticket: null },
  status: "pending",
  summary: null,
  detail: null,
  error: null,
  changes: [],
};

describe("parseGuardEvent", () => {
  it("accepts valid run, activity and reminder events", () => {
    expect(parseGuardEvent({ kind: "runUpdated", run: sampleRun })).toEqual({
      kind: "runUpdated",
      run: sampleRun,
    });
    expect(
      parseGuardEvent({
        kind: "activity",
        entry: {
          id: "act-1",
          runId: "run-1",
          stepId: "step-1",
          atMs: 1000,
          tool: "file.write",
          summary: "Wrote 5 bytes",
          outcome: "done",
          detail: null,
          changes: [],
        },
      }),
    ).not.toBeNull();
    expect(
      parseGuardEvent({
        kind: "reminderDue",
        reminder: {
          id: "rem-1",
          title: "Stand up",
          dueAtMs: 2000,
          createdAtMs: 1000,
          done: false,
          notified: true,
          completedAtMs: null,
        },
      }),
    ).not.toBeNull();
  });

  it("rejects malformed events", () => {
    expect(parseGuardEvent(null)).toBeNull();
    expect(parseGuardEvent({ kind: "runUpdated", run: { id: "x", status: "bogus" } })).toBeNull();
    expect(parseGuardEvent({ kind: "activity", entry: {} })).toBeNull();
    expect(parseGuardEvent({ kind: "unknown" })).toBeNull();
  });
});

describe("step drafts and arguments", () => {
  it("builds tool-specific arguments and omits empty optional fields", () => {
    expect(
      buildStepArguments("file.write", {
        path: " notes.md ",
        mode: "append",
        content: "line",
      }),
    ).toEqual({ path: "notes.md", content: "line", mode: "append" });
    expect(buildStepArguments("file.search", { query: " needle ", root: "" })).toEqual({
      query: "needle",
    });
    expect(buildStepArguments("file.search", { query: "needle", root: "sub" })).toEqual({
      query: "needle",
      root: "sub",
    });
    expect(buildStepArguments("clipboard.read", {})).toEqual({});
    expect(buildStepArguments("ui.delete", { text: "" })).toEqual({});
    expect(buildStepArguments("ui.delete", { text: "draft" })).toEqual({ text: "draft" });
    expect(buildStepArguments("ui.send", { text: "hello" })).toEqual({ text: "hello" });
  });

  it("converts local datetime input to epoch milliseconds", () => {
    const local = "2026-12-26T09:30";
    const ms = datetimeInputToMs(local);
    expect(ms).toBeGreaterThan(0);
    expect(toLocalDatetimeInput(ms)).toBe(local);
    expect(datetimeInputToMs("")).toBe(0);
    expect(datetimeInputToMs("not-a-date")).toBe(0);
  });

  it("round-trips routine steps through drafts", () => {
    const now = 1_700_000_000_000;
    const draft = newStepDraft("reminder.add", now, "draft-1");
    expect(draft.fields.title).toBe("");
    expect(datetimeInputToMs(draft.fields.dueAt)).toBeGreaterThan(now);
    const reminderStep = {
      tool: "reminder.add",
      arguments: { title: "Stretch", dueAtMs: 1_800_000_000_000 },
    };
    const restored = draftFromStep(reminderStep, 0, now);
    expect(restored.fields.title).toBe("Stretch");
    expect(draftsToSteps([restored])).toEqual([
      {
        tool: "reminder.add",
        arguments: { title: "Stretch", dueAtMs: datetimeInputToMs(restored.fields.dueAt) },
      },
    ]);
    expect(defaultFields("clipboard.read", now)).toEqual({});
  });
});

describe("labels and timestamps", () => {
  it("describes risk, approval and run state", () => {
    expect(riskLabel("readOnly")).toBe("Read only");
    expect(riskLabel("externalSend")).toBe("External send");
    expect(riskLabel("destructive")).toBe("Destructive");
    expect(approvalLabel(sampleStep)).toBe("Needs your approval");
    expect(approvalLabel({ ...sampleStep, approval: { required: false, decision: "auto", ticket: null } })).toBe(
      "No approval needed",
    );
    expect(runStatusLabel("emergencyStopped")).toBe("Stopped");
    expect(formatTimestamp(0)).toBe("—");
    expect(formatTimestamp(1_700_000_000_000)).not.toBe("—");
  });
});
