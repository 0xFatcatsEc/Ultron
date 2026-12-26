use std::{fs, path::PathBuf, sync::Arc, thread, time::{Duration, SystemTime}};

use serde_json::{json, Value};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindowBuilder,
};
use ultron_desktop::{
    guard::{RunStatus, StepStatus},
    providers::MemorySecretStore,
    shell::{handler, ShellResponse},
    state::AppState,
};

struct TestEnv {
    webview: tauri::WebviewWindow<MockRuntime>,
    dir: PathBuf,
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn setup(name: &str) -> TestEnv {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("clock is after the epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ultron-phase4-{name}-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("temp data dir");
    let state = AppState::with_data_dir(dir.clone(), Arc::new(MemorySecretStore::new()));
    let app = mock_builder()
        .manage(state)
        .invoke_handler(handler())
        .build(mock_context(noop_assets()))
        .expect("mock app builds");
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview builds");
    TestEnv { webview, dir }
}

fn invoke(env: &TestEnv, request: Value) -> Result<Value, Value> {
    get_ipc_response(
        &env.webview,
        InvokeRequest {
            cmd: "shell".to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(json!({ "request": request })),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        },
    )
    .map(|body| body.deserialize().expect("IPC response body is JSON"))
}

fn decode(response: Value) -> ShellResponse {
    serde_json::from_value(response).expect("response matches ShellResponse")
}

fn error_code(error: Value) -> String {
    if let Some(code) = error.get("code").and_then(Value::as_str) {
        return code.to_owned();
    }
    if let Some(text) = error.as_str() {
        if let Ok(parsed) = serde_json::from_str::<Value>(text) {
            if let Some(code) = parsed.get("code").and_then(Value::as_str) {
                return code.to_owned();
            }
        }
    }
    error.to_string()
}

#[test]
fn guard_preview_approve_run_and_activity_round_trip() {
    let env = setup("approve");
    let snapshot = invoke(&env, json!({ "kind": "getGuardSnapshot" })).expect("snapshot succeeds");
    let ShellResponse::GuardSnapshot { snapshot } = decode(snapshot) else {
        panic!("expected snapshot");
    };
    assert_eq!(snapshot.tools.len(), 12);
    assert_eq!(snapshot.config.allowed_roots.len(), 1);
    assert!(snapshot.runs.is_empty());
    assert!(snapshot.activity.is_empty());

    let preview = invoke(
        &env,
        json!({
            "kind": "previewAction",
            "title": "Write hello",
            "steps": [{
                "tool": "file.write",
                "arguments": { "path": "hello.md", "content": "first\nsecond\n" }
            }]
        }),
    )
    .expect("preview succeeds");
    let ShellResponse::ActionPreviewed { run } = decode(preview) else {
        panic!("expected preview");
    };
    assert_eq!(run.status, RunStatus::Preview);
    assert_eq!(run.steps[0].approval.decision, "pending");
    assert!(run.steps[0].approval.ticket.is_some());
    assert!(run.steps[0].preview.contains("hello.md"));

    let decided = invoke(
        &env,
        json!({ "kind": "decideAction", "runId": run.id, "approve": true }),
    )
    .expect("approval starts the run");
    let ShellResponse::ActionDecided { run: started } = decode(decided) else {
        panic!("expected decided run");
    };
    assert_eq!(started.status, RunStatus::Running);

    let mut finished = None;
    for _ in 0..150 {
        let snapshot = invoke(&env, json!({ "kind": "getGuardSnapshot" })).expect("snapshot succeeds");
        let ShellResponse::GuardSnapshot { snapshot } = decode(snapshot) else {
            panic!("expected snapshot");
        };
        if let Some(found) = snapshot.runs.iter().find(|candidate| candidate.id == run.id) {
            if found.status != RunStatus::Running && found.status != RunStatus::Preview {
                finished = Some((found.clone(), snapshot.activity.clone()));
                break;
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    let (finished_run, activity) = finished.expect("run should finish");
    assert_eq!(finished_run.status, RunStatus::Completed);
    assert_eq!(finished_run.steps[0].status, StepStatus::Done);
    assert_eq!(finished_run.steps[0].changes[0].kind, "file");
    let diff = finished_run.steps[0].changes[0].diff.clone().unwrap();
    assert!(diff.contains("+ first"));
    let written = env.dir.join("workspace").join("hello.md");
    assert_eq!(fs::read_to_string(written).unwrap(), "first\nsecond\n");
    assert!(activity.iter().any(|entry| {
        entry.run_id == run.id
            && entry.outcome == "done"
            && entry.changes.iter().any(|change| change.kind == "file")
    }));

    let again = invoke(
        &env,
        json!({ "kind": "decideAction", "runId": run.id, "approve": true }),
    )
    .expect_err("a finished run cannot be approved again");
    assert_eq!(error_code(again), "run-not-preview");
}

#[test]
fn guard_decline_cancel_and_emergency_stop() {
    let env = setup("cancel");
    let preview = invoke(
        &env,
        json!({
            "kind": "previewAction",
            "steps": [{
                "tool": "file.write",
                "arguments": { "path": "declined.md", "content": "no" }
            }]
        }),
    )
    .expect("preview succeeds");
    let ShellResponse::ActionPreviewed { run } = decode(preview) else {
        panic!("expected preview");
    };
    let declined = invoke(
        &env,
        json!({ "kind": "decideAction", "runId": run.id, "approve": false }),
    )
    .expect("decline succeeds");
    let ShellResponse::ActionDecided { run: declined_run } = decode(declined) else {
        panic!("expected declined run");
    };
    assert_eq!(declined_run.status, RunStatus::Cancelled);
    assert!(!env.dir.join("workspace").join("declined.md").exists());

    let second = invoke(
        &env,
        json!({
            "kind": "previewAction",
            "steps": [{
                "tool": "file.write",
                "arguments": { "path": "cancelled.md", "content": "no" }
            }]
        }),
    )
    .expect("second preview succeeds");
    let ShellResponse::ActionPreviewed { run: second_run } = decode(second) else {
        panic!("expected second preview");
    };
    let cancelled = invoke(
        &env,
        json!({ "kind": "cancelAction", "runId": second_run.id }),
    )
    .expect("cancel succeeds");
    let ShellResponse::ActionCancelRequested {
        run_id,
        cancelled,
    } = decode(cancelled)
    else {
        panic!("expected cancel response");
    };
    assert_eq!(run_id, second_run.id);
    assert!(cancelled);
    assert!(!env.dir.join("workspace").join("cancelled.md").exists());

    let missing = invoke(
        &env,
        json!({ "kind": "cancelAction", "runId": "run-missing" }),
    )
    .expect("unknown run is harmless");
    let ShellResponse::ActionCancelRequested { cancelled, .. } = decode(missing) else {
        panic!("expected cancel response");
    };
    assert!(!cancelled);

    let stopped = invoke(&env, json!({ "kind": "emergencyStop" })).expect("emergency stop succeeds");
    let ShellResponse::EmergencyStopped { cancelled_runs } = decode(stopped) else {
        panic!("expected emergency response");
    };
    assert_eq!(cancelled_runs, 0);
}

#[test]
fn guard_rejects_outside_paths_and_unknown_tools() {
    let env = setup("reject");
    let outside = invoke(
        &env,
        json!({
            "kind": "previewAction",
            "steps": [{
                "tool": "file.read",
                "arguments": { "path": "../outside.txt" }
            }]
        }),
    )
    .expect_err("parent traversal is rejected");
    assert_eq!(error_code(outside), "path-not-allowed");

    let absolute = invoke(
        &env,
        json!({
            "kind": "previewAction",
            "steps": [{
                "tool": "file.write",
                "arguments": { "path": "/tmp/ultron-outside.txt", "content": "x" }
            }]
        }),
    )
    .expect_err("absolute paths outside the allowlist are rejected");
    assert_eq!(error_code(absolute), "path-not-allowed");

    let unknown = invoke(
        &env,
        json!({
            "kind": "previewAction",
            "steps": [{
                "tool": "terminal.run",
                "arguments": { "command": "rm -rf /" }
            }]
        }),
    )
    .expect_err("unknown tools are rejected");
    assert_eq!(error_code(unknown), "tool-denied");

    let risky = invoke(
        &env,
        json!({
            "kind": "previewAction",
            "steps": [{
                "tool": "ui.send",
                "arguments": { "text": "hello" }
            }]
        }),
    )
    .expect("risky ui step previews");
    let ShellResponse::ActionPreviewed { run } = decode(risky) else {
        panic!("expected preview");
    };
    assert!(run.steps[0].requires_approval);
    assert_eq!(run.steps[0].approval.decision, "pending");
    assert_eq!(run.steps[0].risk, ultron_desktop::approval::ToolRisk::ExternalSend);
}

#[test]
fn reminders_routines_and_allowlist_round_trip() {
    let env = setup("schedules");
    let due = 4_102_444_800_000u64;
    let added = invoke(
        &env,
        json!({ "kind": "addReminder", "title": "Stand up", "dueAtMs": due }),
    )
    .expect("reminder is added");
    let ShellResponse::ReminderAdded { reminder } = decode(added) else {
        panic!("expected reminder");
    };
    assert_eq!(reminder.title, "Stand up");
    assert_eq!(reminder.due_at_ms, due);

    let completed = invoke(
        &env,
        json!({ "kind": "completeReminder", "id": reminder.id }),
    )
    .expect("reminder completes");
    let ShellResponse::ReminderCompleted { reminder: done } = decode(completed) else {
        panic!("expected completed reminder");
    };
    assert!(done.done);

    let removed = invoke(
        &env,
        json!({ "kind": "deleteReminder", "id": reminder.id }),
    )
    .expect("reminder deletes");
    let ShellResponse::ReminderDeleted { removed } = decode(removed) else {
        panic!("expected delete response");
    };
    assert!(removed);

    let saved = invoke(
        &env,
        json!({
            "kind": "saveRoutine",
            "name": "Daily note",
            "steps": [{
                "tool": "file.write",
                "arguments": { "path": "daily.md", "content": "log", "mode": "append" }
            }]
        }),
    )
    .expect("routine saves");
    let ShellResponse::RoutineSaved { routine } = decode(saved) else {
        panic!("expected routine");
    };
    assert_eq!(routine.name, "Daily note");

    let invalid = invoke(
        &env,
        json!({
            "kind": "saveRoutine",
            "name": "Escape",
            "steps": [{
                "tool": "file.write",
                "arguments": { "path": "../escape.md", "content": "x" }
            }]
        }),
    )
    .expect_err("invalid routine steps are rejected");
    assert_eq!(error_code(invalid), "routine-invalid");

    let snapshot = invoke(&env, json!({ "kind": "getGuardSnapshot" })).expect("snapshot succeeds");
    let ShellResponse::GuardSnapshot { snapshot } = decode(snapshot) else {
        panic!("expected snapshot");
    };
    assert_eq!(snapshot.routines.len(), 1);
    assert!(snapshot.reminders.is_empty());
    let root = snapshot.config.allowed_roots[0].clone();

    let last_root = invoke(
        &env,
        json!({ "kind": "removeAllowedRoot", "path": root }),
    )
    .expect_err("the last allowed folder stays");
    assert_eq!(error_code(last_root), "last-allowed-folder");

    let deleted = invoke(
        &env,
        json!({ "kind": "deleteRoutine", "id": routine.id }),
    )
    .expect("routine deletes");
    let ShellResponse::RoutineDeleted { removed } = decode(deleted) else {
        panic!("expected routine delete");
    };
    assert!(removed);
}
