use std::{fs, path::PathBuf, sync::Arc, time::SystemTime};

use serde_json::{json, Value};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindowBuilder,
};
use ultron_desktop::{
    crash::{self, MAX_MESSAGE_CHARS, MAX_STACK_CHARS, MAX_STORED_CRASHES},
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
        "ultron-phase5-{name}-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("temp data dir");
    let state = AppState::with_data_dir(dir.clone(), Arc::new(MemorySecretStore::new()));
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins = serde_json::from_value(json!({
        "updater": { "pubkey": "", "endpoints": [] }
    }))
    .expect("updater plugin config");
    let app = mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(state)
        .invoke_handler(handler())
        .build(context)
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
fn update_check_and_install_report_a_missing_channel() {
    let env = setup("update");
    let check = invoke(&env, json!({ "kind": "checkUpdate" }))
        .expect_err("no endpoint configured means check fails cleanly");
    assert_eq!(error_code(check), "update-not-configured");
    let install = invoke(&env, json!({ "kind": "installUpdate" }))
        .expect_err("no endpoint configured means install fails cleanly");
    assert_eq!(error_code(install), "update-not-configured");
}

#[test]
fn crash_reports_are_off_by_default_and_only_stored_when_enabled() {
    let env = setup("privacy");
    let initial = invoke(&env, json!({ "kind": "getPrivacySettings" }))
        .expect("privacy settings load");
    let ShellResponse::PrivacySettings { settings } = decode(initial) else {
        panic!("expected privacy settings");
    };
    assert!(!settings.crash_reports);
    assert_eq!(settings.crash_count, 0);
    assert!(settings.crashes.is_empty());
    assert_eq!(settings.data_dir, env.dir.display().to_string());

    let ignored = invoke(
        &env,
        json!({
            "kind": "reportCrash",
            "reportKind": "error",
            "message": "ignored while off",
            "stack": "at app.tsx:1"
        }),
    )
    .expect("reporting while off succeeds");
    let ShellResponse::CrashReported { recorded } = decode(ignored) else {
        panic!("expected crash reported");
    };
    assert!(!recorded);
    assert!(!env.dir.join("crashes").exists());

    let enabled = invoke(&env, json!({ "kind": "setCrashReports", "enabled": true }))
        .expect("enabling crash reports succeeds");
    let ShellResponse::CrashReportsSet { settings } = decode(enabled) else {
        panic!("expected crash settings");
    };
    assert!(settings.crash_reports);
    assert!(crash::load_enabled(&env.dir));
    let saved = fs::read_to_string(env.dir.join("privacy.json")).expect("preference file");
    assert!(saved.contains("\"crashReports\": true"));

    let long_message = format!("  {}  ", "m".repeat(MAX_MESSAGE_CHARS + 40));
    let long_stack = "s".repeat(MAX_STACK_CHARS + 80);
    let reported = invoke(
        &env,
        json!({
            "kind": "reportCrash",
            "reportKind": "unhandledrejection",
            "message": long_message,
            "stack": long_stack
        }),
    )
    .expect("reporting while on succeeds");
    let ShellResponse::CrashReported { recorded } = decode(reported) else {
        panic!("expected crash reported");
    };
    assert!(recorded);

    let after = invoke(&env, json!({ "kind": "getPrivacySettings" }))
        .expect("privacy settings reload");
    let ShellResponse::PrivacySettings { settings } = decode(after) else {
        panic!("expected privacy settings");
    };
    assert_eq!(settings.crash_count, 1);
    assert_eq!(settings.crashes[0].report_kind, "unhandledrejection");
    assert_eq!(settings.crashes[0].message.chars().count(), MAX_MESSAGE_CHARS);
    assert!(settings.crashes[0].at_ms > 0);

    let stored: Value = serde_json::from_str(
        &fs::read_to_string(env.dir.join("crashes").join(format!("{}.json", settings.crashes[0].id)))
            .expect("crash file"),
    )
    .expect("crash file is JSON");
    assert_eq!(
        stored["stack"].as_str().expect("stack string").chars().count(),
        MAX_STACK_CHARS
    );

    let cleared = invoke(&env, json!({ "kind": "clearCrashReports" }))
        .expect("clearing crash reports succeeds");
    let ShellResponse::CrashReportsCleared { removed } = decode(cleared) else {
        panic!("expected cleared response");
    };
    assert_eq!(removed, 1);
    let final_settings = invoke(&env, json!({ "kind": "getPrivacySettings" }))
        .expect("privacy settings reload");
    let ShellResponse::PrivacySettings { settings } = decode(final_settings) else {
        panic!("expected privacy settings");
    };
    assert_eq!(settings.crash_count, 0);

    let disabled = invoke(&env, json!({ "kind": "setCrashReports", "enabled": false }))
        .expect("disabling crash reports succeeds");
    let ShellResponse::CrashReportsSet { settings } = decode(disabled) else {
        panic!("expected crash settings");
    };
    assert!(!settings.crash_reports);
    assert!(!crash::load_enabled(&env.dir));
}

#[test]
fn crash_reports_cap_stored_entries_and_ignore_empty_messages() {
    let env = setup("cap");
    invoke(&env, json!({ "kind": "setCrashReports", "enabled": true }))
        .expect("enabling crash reports succeeds");

    let empty = invoke(
        &env,
        json!({
            "kind": "reportCrash",
            "reportKind": "error",
            "message": "   ",
            "stack": "at app.tsx:1"
        }),
    )
    .expect("empty report succeeds");
    let ShellResponse::CrashReported { recorded } = decode(empty) else {
        panic!("expected crash reported");
    };
    assert!(!recorded);

    for index in 0..(MAX_STORED_CRASHES + 5) {
        let response = invoke(
            &env,
            json!({
                "kind": "reportCrash",
                "reportKind": "error",
                "message": format!("failure {index}"),
                "stack": "at app.tsx:1"
            }),
        )
        .expect("report succeeds");
        let ShellResponse::CrashReported { recorded } = decode(response) else {
            panic!("expected crash reported");
        };
        assert!(recorded);
    }

    let settings = invoke(&env, json!({ "kind": "getPrivacySettings" }))
        .expect("privacy settings load");
    let ShellResponse::PrivacySettings { settings } = decode(settings) else {
        panic!("expected privacy settings");
    };
    assert_eq!(settings.crash_count, MAX_STORED_CRASHES);
    let files = fs::read_dir(env.dir.join("crashes"))
        .expect("crashes dir")
        .filter_map(|entry| entry.ok())
        .count();
    assert_eq!(files, MAX_STORED_CRASHES);
}
