use serde_json::{json, Value};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindowBuilder,
};
use ultron_desktop::shell::{handler, ShellResponse};

fn test_app() -> tauri::App<MockRuntime> {
    mock_builder()
        .invoke_handler(handler())
        .build(mock_context(noop_assets()))
        .expect("mock app builds")
}

fn invoke_request(cmd: &str, body: Value) -> InvokeRequest {
    InvokeRequest {
        cmd: cmd.to_owned(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    }
}

#[test]
fn status_request_round_trips_through_the_real_ipc_handler() {
    let app = test_app();
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview builds");

    let response = get_ipc_response(
        &webview,
        invoke_request("shell", json!({ "request": { "kind": "status" } })),
    )
    .expect("status IPC call succeeds");

    let parsed: ShellResponse = serde_json::from_value(response.deserialize().unwrap()).unwrap();
    match parsed {
        ShellResponse::Status { status } => {
            assert_eq!(status.app_version, env!("CARGO_PKG_VERSION"));
            assert_eq!(status.tauri_version, tauri::VERSION);
            assert_eq!(status.os, std::env::consts::OS);
            assert_eq!(status.arch, std::env::consts::ARCH);
            assert!(!status.hostname.is_empty());
            assert!(status.logical_cpus >= 1);
            assert_eq!(status.pid, std::process::id());
        }
        other => panic!("unexpected response: {other:?}"),
    }
}

#[test]
fn unknown_request_kinds_are_rejected() {
    let app = test_app();
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview builds");

    let error = get_ipc_response(
        &webview,
        invoke_request("shell", json!({ "request": { "kind": "deleteEverything" } })),
    )
    .expect_err("unknown request must fail");

    assert!(error.to_string().contains("unknown variant") || error.is_object());
}

#[test]
fn no_other_commands_are_exposed() {
    let app = test_app();
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview builds");

    let error = get_ipc_response(
        &webview,
        invoke_request("read_file", json!({ "path": "/etc/passwd" })),
    )
    .expect_err("unregistered command must fail");

    assert!(error.to_string().contains("not found") || error.is_object());
}
