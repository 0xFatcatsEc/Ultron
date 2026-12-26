import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Bell,
  Check,
  Clock,
  FolderOpen,
  History,
  Play,
  Plus,
  RefreshCw,
  ShieldCheck,
  Square,
  Trash2,
  X,
} from "lucide-react";
import {
  approvalLabel,
  datetimeInputToMs,
  draftFromStep,
  draftsToSteps,
  formatTimestamp,
  newStepDraft,
  riskLabel,
  runStatusLabel,
  stepStatusLabel,
  TOOL_FIELDS,
  toLocalDatetimeInput,
  type ActionRun,
  type ChangeRecord,
  type GuardSnapshot,
  type Reminder,
  type Routine,
  type StepDraft,
  type StepView,
} from "../lib/guard";
import {
  runShell,
  ShellBridgeError,
  toShellBridgeError,
  type BridgeState,
} from "../lib/shell";

interface GuardPanelProps {
  snapshot: GuardSnapshot | null;
  bridge: BridgeState;
  onClose: () => void;
  onRefresh: () => Promise<void>;
}

type GuardTab = "action" | "activity" | "reminders" | "routines" | "folders";

const TABS: Array<{ id: GuardTab; label: string }> = [
  { id: "action", label: "Action" },
  { id: "activity", label: "Activity" },
  { id: "reminders", label: "Reminders" },
  { id: "routines", label: "Routines" },
  { id: "folders", label: "Folders" },
];

function ChangeList({ changes }: { changes: ChangeRecord[] }) {
  if (changes.length === 0) {
    return null;
  }
  return (
    <ul className="guard-changes">
      {changes.map((change, index) => (
        <li key={`${change.kind}-${index}`} className="guard-change">
          <span className="guard-badge guard-badge--kind">{change.kind}</span>
          <span className="guard-change__summary">{change.summary}</span>
          {change.path ? <code className="guard-path">{change.path}</code> : null}
          {change.diff ? <pre className="guard-pre">{change.diff}</pre> : null}
          {change.detail && !change.diff ? <pre className="guard-pre">{change.detail}</pre> : null}
        </li>
      ))}
    </ul>
  );
}

function StepViewItem({ step }: { step: StepView }) {
  return (
    <li className="guard-step" data-status={step.status}>
      <div className="guard-step__head">
        <span className="guard-step__tool">{step.tool}</span>
        <span className={`guard-badge guard-badge--risk guard-badge--${step.risk}`}>
          {riskLabel(step.risk)}
        </span>
        <span className={`guard-badge guard-badge--approval guard-badge--${step.approval.decision}`}>
          {approvalLabel(step)}
        </span>
        <span className={`guard-badge guard-badge--status guard-badge--${step.status}`}>
          {stepStatusLabel(step.status)}
        </span>
      </div>
      <p className="guard-step__preview">{step.preview}</p>
      {step.summary ? <p className="guard-step__summary">{step.summary}</p> : null}
      {step.error ? (
        <p className="guard-step__error" role="alert">
          {step.error}
        </p>
      ) : null}
      {step.detail && !step.error ? <pre className="guard-pre">{step.detail}</pre> : null}
      <ChangeList changes={step.changes} />
    </li>
  );
}

function RunCard({
  run,
  busy,
  onDecide,
  onCancel,
}: {
  run: ActionRun;
  busy: boolean;
  onDecide: (runId: string, approve: boolean) => void;
  onCancel: (runId: string) => void;
}) {
  return (
    <section className="guard-run" aria-label="Action preview" data-status={run.status}>
      <div className="guard-run__head">
        <div>
          <p className="micro">Current action</p>
          <h3 className="guard-run__title">{run.title}</h3>
        </div>
        <span className={`guard-badge guard-badge--run guard-badge--${run.status}`}>
          {runStatusLabel(run.status)}
        </span>
      </div>
      {run.note ? <p className="guard-run__note">{run.note}</p> : null}
      <ol className="guard-steps">
        {run.steps.map((step) => (
          <StepViewItem key={step.id} step={step} />
        ))}
      </ol>
      <div className="guard-run__actions">
        {run.status === "preview" ? (
          <>
            <button
              type="button"
              className="guard-button guard-button--primary"
              onClick={() => onDecide(run.id, true)}
              disabled={busy}
            >
              <Check size={15} aria-hidden="true" />
              Approve &amp; run
            </button>
            <button
              type="button"
              className="guard-button"
              onClick={() => onDecide(run.id, false)}
              disabled={busy}
            >
              <X size={15} aria-hidden="true" />
              Decline
            </button>
          </>
        ) : null}
        {run.status === "running" ? (
          <button
            type="button"
            className="guard-button guard-button--danger"
            onClick={() => onCancel(run.id)}
            disabled={busy}
          >
            <Square size={14} aria-hidden="true" />
            Cancel action
          </button>
        ) : null}
      </div>
    </section>
  );
}

function StepFields({
  draft,
  onChange,
}: {
  draft: StepDraft;
  onChange: (fields: Record<string, string>) => void;
}) {
  const specs = TOOL_FIELDS[draft.tool] ?? [];
  if (specs.length === 0) {
    return <p className="guard-hint">This step needs no arguments.</p>;
  }
  return (
    <div className="guard-fields">
      {specs.map((spec) => {
        const id = `${draft.id}-${spec.key}`;
        const value = draft.fields[spec.key] ?? "";
        const update = (next: string) => onChange({ ...draft.fields, [spec.key]: next });
        return (
          <label key={spec.key} className="guard-field" htmlFor={id}>
            <span className="guard-field__label">{spec.label}</span>
            {spec.kind === "textarea" ? (
              <textarea
                id={id}
                className="guard-input guard-input--area"
                rows={2}
                value={value}
                placeholder={spec.placeholder}
                onChange={(event) => update(event.target.value)}
              />
            ) : spec.kind === "select" ? (
              <select
                id={id}
                className="guard-input"
                value={value}
                onChange={(event) => update(event.target.value)}
              >
                {(spec.options ?? []).map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            ) : (
              <input
                id={id}
                className="guard-input"
                type={spec.kind === "datetime" ? "datetime-local" : "text"}
                value={value}
                placeholder={spec.placeholder}
                onChange={(event) => update(event.target.value)}
              />
            )}
          </label>
        );
      })}
    </div>
  );
}

export function GuardPanel({ snapshot, bridge, onClose, onRefresh }: GuardPanelProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const draftCounter = useRef(2);
  const online = bridge === "online";
  const [tab, setTab] = useState<GuardTab>("action");
  const [title, setTitle] = useState("");
  const [drafts, setDrafts] = useState<StepDraft[]>(() => [
    newStepDraft("file.write", Date.now(), "draft-1"),
  ]);
  const [routineName, setRoutineName] = useState("");
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [localRun, setLocalRun] = useState<ActionRun | null>(null);
  const [reminderTitle, setReminderTitle] = useState("");
  const [reminderDue, setReminderDue] = useState(() =>
    toLocalDatetimeInput(Date.now() + 60 * 60 * 1000),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) {
      return;
    }
    if (typeof dialog.showModal === "function") {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else {
      dialog.setAttribute("open", "");
    }
    closeRef.current?.focus();
    return () => {
      if (dialog.open) {
        if (typeof dialog.close === "function") {
          dialog.close();
        } else {
          dialog.removeAttribute("open");
        }
      }
    };
  }, []);

  const activeRun = useMemo(() => {
    if (!activeRunId) {
      return null;
    }
    return (
      snapshot?.runs.find((run) => run.id === activeRunId) ??
      (localRun?.id === activeRunId ? localRun : null)
    );
  }, [activeRunId, localRun, snapshot]);

  const tools = snapshot?.tools ?? [];

  const execute = async (action: () => Promise<void>) => {
    if (!online) {
      setError("Guarded actions run inside the desktop app. This browser preview has no local bridge.");
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await action();
      await onRefresh();
    } catch (caught) {
      setError(toShellBridgeError(caught).message);
    } finally {
      setBusy(false);
    }
  };

  const handlePreview = () =>
    void execute(async () => {
      const steps = draftsToSteps(drafts);
      if (steps.length === 0) {
        throw new ShellBridgeError("empty-plan", "Add at least one step first.");
      }
      const response = await runShell({
        kind: "previewAction",
        title: title.trim() || undefined,
        source: "pilot",
        steps,
      });
      if (response.kind === "actionPreviewed") {
        setLocalRun(response.run);
        setActiveRunId(response.run.id);
      }
    });

  const handleDecide = (runId: string, approve: boolean) =>
    void execute(async () => {
      const response = await runShell({ kind: "decideAction", runId, approve });
      if (response.kind === "actionDecided") {
        setLocalRun(response.run);
        setActiveRunId(response.run.id);
        setNotice(
          approve
            ? `Approved — running "${response.run.title}".`
            : `Declined "${response.run.title}".`,
        );
      }
    });

  const handleCancel = (runId: string) =>
    void execute(async () => {
      const response = await runShell({ kind: "cancelAction", runId });
      if (response.kind === "actionCancelRequested") {
        setNotice(response.cancelled ? "Action cancelled." : "That action was no longer active.");
      }
    });

  const handleEmergencyStop = () =>
    void execute(async () => {
      const response = await runShell({ kind: "emergencyStop" });
      if (response.kind === "emergencyStopped") {
        setNotice(
          response.cancelledRuns === 0
            ? "Emergency stop — no active actions."
            : `Emergency stop — stopped ${response.cancelledRuns} active action${
                response.cancelledRuns === 1 ? "" : "s"
              }.`,
        );
      }
    });

  const handleSaveRoutine = () =>
    void execute(async () => {
      const steps = draftsToSteps(drafts);
      const response = await runShell({
        kind: "saveRoutine",
        name: routineName.trim(),
        steps,
      });
      if (response.kind === "routineSaved") {
        setRoutineName("");
        setNotice(`Saved routine "${response.routine.name}".`);
      }
    });

  const handleRunRoutine = (routine: Routine) =>
    void execute(async () => {
      const now = Date.now();
      setDrafts(routine.steps.map((step, index) => draftFromStep(step, index, now)));
      setTitle(routine.name);
      const response = await runShell({
        kind: "previewAction",
        title: routine.name,
        source: "routine",
        steps: routine.steps,
      });
      if (response.kind === "actionPreviewed") {
        setLocalRun(response.run);
        setActiveRunId(response.run.id);
        setTab("action");
      }
    });

  const handleDeleteRoutine = (id: string) =>
    void execute(async () => {
      await runShell({ kind: "deleteRoutine", id });
      setNotice("Routine deleted.");
    });

  const handleAddReminder = () =>
    void execute(async () => {
      const dueAtMs = datetimeInputToMs(reminderDue);
      if (!reminderTitle.trim() || dueAtMs <= 0) {
        throw new ShellBridgeError(
          "reminder-invalid",
          "Add a reminder title and a valid due time.",
        );
      }
      const response = await runShell({
        kind: "addReminder",
        title: reminderTitle.trim(),
        dueAtMs,
      });
      if (response.kind === "reminderAdded") {
        setReminderTitle("");
        setNotice(`Reminder "${response.reminder.title}" saved.`);
      }
    });

  const handleCompleteReminder = (reminder: Reminder) =>
    void execute(async () => {
      await runShell({ kind: "completeReminder", id: reminder.id });
    });

  const handleDeleteReminder = (id: string) =>
    void execute(async () => {
      await runShell({ kind: "deleteReminder", id });
    });

  const handleAddRoot = () =>
    void execute(async () => {
      const response = await runShell({ kind: "addAllowedRoot" });
      if (response.kind === "allowedRootAdded") {
        setNotice("Allowed folder added.");
      }
    });

  const handleRemoveRoot = (path: string) =>
    void execute(async () => {
      const response = await runShell({ kind: "removeAllowedRoot", path });
      if (response.kind === "allowedRootRemoved") {
        setNotice("Folder removed from the allowlist.");
      }
    });

  const updateDraft = (id: string, next: Partial<StepDraft>) => {
    setDrafts((current) =>
      current.map((draft) => (draft.id === id ? { ...draft, ...next } : draft)),
    );
  };

  return (
    <dialog
      ref={dialogRef}
      className="dialog guard-dialog"
      aria-labelledby="guard-title"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div className="guard-dialog__head">
        <div className="guard-dialog__title">
          <span className="guard-dialog__mark" aria-hidden="true">
            <ShieldCheck size={20} />
          </span>
          <div>
            <h2 id="guard-title">Guarded actions</h2>
            <p className="guard-dialog__sub">Preview every step. Approve changes before they happen.</p>
          </div>
        </div>
        <div className="guard-dialog__head-actions">
          <button
            type="button"
            className="guard-button guard-button--danger"
            onClick={handleEmergencyStop}
            disabled={busy}
            title="Stop every running action (Esc twice in the main window)"
          >
            <Square size={13} aria-hidden="true" />
            Emergency stop
          </button>
          <button
            ref={closeRef}
            type="button"
            className="icon-button icon-button--ghost"
            aria-label="Close guarded actions"
            onClick={onClose}
          >
            <X size={18} aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className="guard-tabs" role="tablist" aria-label="Guarded action sections">
        {TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            id={`guard-tab-${item.id}`}
            aria-selected={tab === item.id}
            aria-controls="guard-tabpanel"
            className="guard-tab"
            onClick={() => setTab(item.id)}
          >
            {item.label}
          </button>
        ))}
      </div>

      <div
        className="guard-dialog__body"
        id="guard-tabpanel"
        role="tabpanel"
        aria-labelledby={`guard-tab-${tab}`}
      >
        {!online ? (
          <p className="guard-notice" role="status">
            {bridge === "checking"
              ? "Checking the local Rust bridge…"
              : "Guarded actions run inside the desktop app. This browser preview has no local bridge."}
          </p>
        ) : null}
        {error ? (
          <p className="guard-error" role="alert">
            <AlertTriangle size={15} aria-hidden="true" />
            {error}
          </p>
        ) : null}
        {notice ? (
          <p className="guard-notice guard-notice--ok" role="status">
            {notice}
          </p>
        ) : null}

        {tab === "action" ? (
          <>
            {activeRun ? (
              <RunCard
                run={activeRun}
                busy={busy}
                onDecide={handleDecide}
                onCancel={handleCancel}
              />
            ) : null}
            <section className="guard-section" aria-label="Action builder">
              <div className="guard-section__head">
                <p className="micro">Build a multi-step action</p>
                <button
                  type="button"
                  className="icon-button icon-button--ghost"
                  aria-label="Refresh guarded actions"
                  title="Refresh"
                  onClick={() => void onRefresh()}
                  disabled={busy || !online}
                >
                  <RefreshCw size={15} aria-hidden="true" />
                </button>
              </div>
              <label className="guard-field" htmlFor="guard-title-input">
                <span className="guard-field__label">Action title (optional)</span>
                <input
                  id="guard-title-input"
                  className="guard-input"
                  type="text"
                  value={title}
                  placeholder="Morning note routine"
                  onChange={(event) => setTitle(event.target.value)}
                />
              </label>
              <ol className="guard-draft-list">
                {drafts.map((draft, index) => (
                  <li key={draft.id} className="guard-draft">
                    <div className="guard-draft__top">
                      <span className="guard-draft__index">Step {index + 1}</span>
                      <label className="sr-only" htmlFor={`${draft.id}-tool`}>
                        Tool for step {index + 1}
                      </label>
                      <select
                        id={`${draft.id}-tool`}
                        className="guard-input guard-input--tool"
                        value={draft.tool}
                        onChange={(event) => {
                          const nextTool = event.target.value;
                          updateDraft(draft.id, {
                            tool: nextTool,
                            fields: newStepDraft(nextTool, Date.now(), draft.id).fields,
                          });
                        }}
                      >
                        {tools.length > 0
                          ? tools.map((tool) => (
                              <option key={tool.name} value={tool.name}>
                                {tool.name} — {riskLabel(tool.risk)}
                              </option>
                            ))
                          : Object.keys(TOOL_FIELDS).map((name) => (
                              <option key={name} value={name}>
                                {name}
                              </option>
                            ))}
                      </select>
                      <button
                        type="button"
                        className="icon-button icon-button--ghost"
                        aria-label={`Remove step ${index + 1}`}
                        title="Remove step"
                        onClick={() =>
                          setDrafts((current) =>
                            current.filter((candidate) => candidate.id !== draft.id),
                          )
                        }
                        disabled={drafts.length <= 1}
                      >
                        <Trash2 size={15} aria-hidden="true" />
                      </button>
                    </div>
                    <StepFields
                      draft={draft}
                      onChange={(fields) => updateDraft(draft.id, { fields })}
                    />
                  </li>
                ))}
              </ol>
              <div className="guard-row">
                <button
                  type="button"
                  className="guard-button"
                  onClick={() =>
                    setDrafts((current) => [
                      ...current,
                      newStepDraft(
                        "file.write",
                        Date.now(),
                        `draft-${draftCounter.current++}`,
                      ),
                    ])
                  }
                  disabled={drafts.length >= 12 || busy}
                >
                  <Plus size={15} aria-hidden="true" />
                  Add step
                </button>
                <button
                  type="button"
                  className="guard-button guard-button--primary"
                  onClick={handlePreview}
                  disabled={busy || !online}
                >
                  <Play size={14} aria-hidden="true" />
                  Preview steps
                </button>
              </div>
              <p className="guard-hint">
                Reads run directly. Local changes, sends, purchases and deletes wait for your approval
                after you see the exact step preview.
              </p>
            </section>
          </>
        ) : null}

        {tab === "activity" ? (
          <section className="guard-section" aria-label="Activity log">
            <p className="micro">Activity log</p>
            {!snapshot || snapshot.activity.length === 0 ? (
              <p className="guard-hint">No guarded actions yet. Approved runs and their changes appear here.</p>
            ) : (
              <ol className="guard-activity">
                {snapshot.activity.map((entry) => (
                  <li key={entry.id} className="guard-activity__item" data-outcome={entry.outcome}>
                    <div className="guard-activity__head">
                      <span className="guard-badge guard-badge--kind">{entry.tool}</span>
                      <span className={`guard-badge guard-badge--outcome guard-badge--${entry.outcome}`}>
                        {entry.outcome}
                      </span>
                      <span className="guard-activity__time">
                        <Clock size={12} aria-hidden="true" />
                        {formatTimestamp(entry.atMs)}
                      </span>
                    </div>
                    <p className="guard-activity__summary">{entry.summary}</p>
                    {entry.detail && entry.changes.length === 0 ? (
                      <pre className="guard-pre">{entry.detail}</pre>
                    ) : null}
                    <ChangeList changes={entry.changes} />
                  </li>
                ))}
              </ol>
            )}
          </section>
        ) : null}

        {tab === "reminders" ? (
          <section className="guard-section" aria-label="Reminders">
            <p className="micro">Local reminders</p>
            <div className="guard-reminder-form">
              <label className="guard-field" htmlFor="guard-reminder-title">
                <span className="guard-field__label">Reminder</span>
                <input
                  id="guard-reminder-title"
                  className="guard-input"
                  type="text"
                  value={reminderTitle}
                  placeholder="Stand up and stretch"
                  onChange={(event) => setReminderTitle(event.target.value)}
                />
              </label>
              <label className="guard-field" htmlFor="guard-reminder-due">
                <span className="guard-field__label">Due</span>
                <input
                  id="guard-reminder-due"
                  className="guard-input"
                  type="datetime-local"
                  value={reminderDue}
                  onChange={(event) => setReminderDue(event.target.value)}
                />
              </label>
              <button
                type="button"
                className="guard-button guard-button--primary"
                onClick={handleAddReminder}
                disabled={busy || !online}
              >
                <Bell size={14} aria-hidden="true" />
                Add reminder
              </button>
            </div>
            {!snapshot || snapshot.reminders.length === 0 ? (
              <p className="guard-hint">No reminders stored on this computer yet.</p>
            ) : (
              <ul className="guard-reminders">
                {snapshot.reminders.map((reminder) => (
                  <li key={reminder.id} className="guard-reminder" data-done={reminder.done}>
                    <div className="guard-reminder__copy">
                      <p className="guard-reminder__title">{reminder.title}</p>
                      <p className="guard-reminder__meta">
                        {reminder.done ? "Done" : "Due"} · {formatTimestamp(reminder.dueAtMs)}
                      </p>
                    </div>
                    {!reminder.done ? (
                      <button
                        type="button"
                        className="icon-button icon-button--ghost"
                        aria-label={`Complete reminder ${reminder.title}`}
                        title="Mark done"
                        onClick={() => handleCompleteReminder(reminder)}
                        disabled={busy || !online}
                      >
                        <Check size={16} aria-hidden="true" />
                      </button>
                    ) : null}
                    <button
                      type="button"
                      className="icon-button icon-button--ghost"
                      aria-label={`Delete reminder ${reminder.title}`}
                      title="Delete reminder"
                      onClick={() => handleDeleteReminder(reminder.id)}
                      disabled={busy || !online}
                    >
                      <Trash2 size={16} aria-hidden="true" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        ) : null}

        {tab === "routines" ? (
          <section className="guard-section" aria-label="Routines">
            <p className="micro">Routine runner</p>
            <div className="guard-reminder-form">
              <label className="guard-field" htmlFor="guard-routine-name">
                <span className="guard-field__label">Save the steps above as a routine</span>
                <input
                  id="guard-routine-name"
                  className="guard-input"
                  type="text"
                  value={routineName}
                  placeholder="Daily note"
                  onChange={(event) => setRoutineName(event.target.value)}
                />
              </label>
              <button
                type="button"
                className="guard-button"
                onClick={handleSaveRoutine}
                disabled={busy || !online}
              >
                <Plus size={14} aria-hidden="true" />
                Save routine
              </button>
            </div>
            {!snapshot || snapshot.routines.length === 0 ? (
              <p className="guard-hint">
                Routines are stored locally. Build steps on the Action tab, name them here, and run them
                with the same preview and approval.
              </p>
            ) : (
              <ul className="guard-routines">
                {snapshot.routines.map((routine) => (
                  <li key={routine.id} className="guard-routine">
                    <div className="guard-routine__copy">
                      <p className="guard-routine__name">{routine.name}</p>
                      <p className="guard-routine__meta">
                        {routine.steps.length} step{routine.steps.length === 1 ? "" : "s"} ·{" "}
                        {routine.steps.map((step) => step.tool).join(" → ")}
                      </p>
                    </div>
                    <button
                      type="button"
                      className="guard-button guard-button--primary"
                      onClick={() => handleRunRoutine(routine)}
                      disabled={busy || !online}
                    >
                      <Play size={13} aria-hidden="true" />
                      Preview
                    </button>
                    <button
                      type="button"
                      className="icon-button icon-button--ghost"
                      aria-label={`Delete routine ${routine.name}`}
                      title="Delete routine"
                      onClick={() => handleDeleteRoutine(routine.id)}
                      disabled={busy || !online}
                    >
                      <Trash2 size={16} aria-hidden="true" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        ) : null}

        {tab === "folders" ? (
          <section className="guard-section" aria-label="Allowed roots">
            <p className="micro">Allowed roots</p>
            <p className="guard-hint">
              Allowlist: file and search tools only touch files inside these folders. Relative
              paths resolve against the first folder.
            </p>
            <div className="guard-row">
              <button
                type="button"
                className="guard-button"
                onClick={handleAddRoot}
                disabled={busy || !online}
              >
                <FolderOpen size={15} aria-hidden="true" />
                Add folder…
              </button>
            </div>
            {!online ? (
              <p className="guard-hint">
                Allowed roots are managed inside the desktop app. This browser preview has no local
                bridge.
              </p>
            ) : !snapshot ? (
              <p className="guard-hint">Loading allowed folders…</p>
            ) : (
              <ul className="guard-roots">
                {snapshot.config.allowedRoots.map((root) => (
                  <li key={root} className="guard-root">
                    <code className="guard-path">{root}</code>
                    <button
                      type="button"
                      className="icon-button icon-button--ghost"
                      aria-label={`Remove allowed folder ${root}`}
                      title={
                        snapshot.config.allowedRoots.length <= 1
                          ? "Keep at least one allowed folder"
                          : "Remove from allowlist"
                      }
                      onClick={() => handleRemoveRoot(root)}
                      disabled={busy || !online || snapshot.config.allowedRoots.length <= 1}
                    >
                      <Trash2 size={15} aria-hidden="true" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <p className="guard-hint">
              <History size={12} aria-hidden="true" /> Activity and runs stay in this computer&apos;s
              app data folder.
            </p>
          </section>
        ) : null}
      </div>
    </dialog>
  );
}
