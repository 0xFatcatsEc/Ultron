use std::{fs, path::PathBuf, sync::Arc, time::SystemTime};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindowBuilder,
};
use ultron_desktop::{
    providers::MemorySecretStore,
    shell::{handler, ShellResponse},
    state::AppState,
    voice::VoiceState,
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
        "ultron-phase3-{name}-{}-{stamp}",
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

fn minimal_wav() -> Vec<u8> {
    let mut wav = Vec::with_capacity(48);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&40u32.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&32_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&4u32.to_le_bytes());
    wav.extend_from_slice(&[0, 0, 0, 0]);
    wav
}

#[test]
fn voice_capabilities_and_state_round_trip() {
    let env = setup("capabilities");

    let capabilities = invoke(&env, json!({ "kind": "getVoiceCapabilities" }))
        .expect("getVoiceCapabilities succeeds");
    match decode(capabilities) {
        ShellResponse::VoiceCapabilities { capabilities } => {
            assert!(!capabilities.detail.is_empty());
            assert_eq!(capabilities.model_path, None);
            assert!(!capabilities.stt_available);
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let set = invoke(
        &env,
        json!({ "kind": "setVoiceState", "state": "listening" }),
    )
    .expect("setVoiceState succeeds");
    match decode(set) {
        ShellResponse::VoiceStateSet { state } => assert_eq!(state, VoiceState::Listening),
        other => panic!("unexpected response: {other:?}"),
    }

    let invalid = invoke(
        &env,
        json!({ "kind": "setVoiceState", "state": "dancing" }),
    )
    .expect_err("unknown voice states are rejected");
    assert!(invalid.to_string().contains("dancing") || invalid.is_object());
}

#[test]
fn transcribe_rejects_bad_audio_before_looking_for_whisper() {
    let env = setup("audio-validation");

    let bad_base64 = invoke(
        &env,
        json!({ "kind": "transcribe", "audioBase64": "%%%", "sampleRate": 16000 }),
    )
    .expect_err("invalid base64 is rejected");
    assert_eq!(error_code(bad_base64), "invalid-audio");

    let bad_rate = invoke(
        &env,
        json!({
            "kind": "transcribe",
            "audioBase64": STANDARD.encode(minimal_wav()),
            "sampleRate": 1000
        }),
    )
    .expect_err("unsupported sample rate is rejected");
    assert_eq!(error_code(bad_rate), "invalid-audio");

    let not_wav = invoke(
        &env,
        json!({
            "kind": "transcribe",
            "audioBase64": STANDARD.encode(b"hello world"),
            "sampleRate": 16000
        }),
    )
    .expect_err("non-WAV payload is rejected");
    assert_eq!(error_code(not_wav), "invalid-audio");

    let valid_without_model = invoke(
        &env,
        json!({
            "kind": "transcribe",
            "audioBase64": STANDARD.encode(minimal_wav()),
            "sampleRate": 16000
        }),
    )
    .expect_err("transcription without local whisper fails honestly");
    let code = error_code(valid_without_model);
    assert!(
        code == "stt-model-missing" || code == "stt-unavailable",
        "unexpected error code: {code}"
    );
}

#[test]
fn quick_panel_and_main_window_commands_answer_without_a_real_display() {
    let env = setup("windows");

    let toggled = invoke(&env, json!({ "kind": "toggleQuickPanel" }))
        .expect("toggleQuickPanel succeeds without an orb window");
    match decode(toggled) {
        ShellResponse::QuickPanelToggled { visible } => assert!(!visible),
        other => panic!("unexpected response: {other:?}"),
    }

    let shown = invoke(&env, json!({ "kind": "showMainWindow" }))
        .expect("showMainWindow succeeds");
    assert!(matches!(decode(shown), ShellResponse::MainWindowShown));
}
