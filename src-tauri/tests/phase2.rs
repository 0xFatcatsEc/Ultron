use std::{fs, path::PathBuf, sync::Arc, time::SystemTime};

use serde_json::{json, Value};
use tauri::{
    ipc::{CallbackFn, InvokeBody},
    test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY},
    webview::InvokeRequest,
    WebviewWindowBuilder,
};
use ultron_desktop::{
    providers::{MemorySecretStore, SecretStore},
    shell::{handler, ShellResponse},
    state::AppState,
};

struct TestEnv {
    webview: tauri::WebviewWindow<MockRuntime>,
    secrets: Arc<MemorySecretStore>,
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
        "ultron-phase2-{name}-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("temp data dir");
    let secrets = Arc::new(MemorySecretStore::new());
    let state = AppState::with_data_dir(dir.clone(), secrets.clone());
    let app = mock_builder()
        .manage(state)
        .invoke_handler(handler())
        .build(mock_context(noop_assets()))
        .expect("mock app builds");
    let webview = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("mock webview builds");
    TestEnv {
        webview,
        secrets,
        dir,
    }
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
fn provider_settings_round_trip_keeps_api_key_out_of_disk() {
    let env = setup("providers");
    let secret = "test-key-value-for-memory-store";

    let saved = invoke(
        &env,
        json!({
            "kind": "saveProvider",
            "provider": {
                "id": "prov-openai",
                "name": "OpenAI",
                "kind": "openAiCompatible",
                "baseUrl": "https://api.openai.com/v1/",
                "model": "gpt-4o-mini",
                "apiKey": secret
            }
        }),
    )
    .expect("saveProvider succeeds");
    match decode(saved) {
        ShellResponse::ProviderSaved { settings } => {
            assert_eq!(settings.providers.len(), 1);
            assert_eq!(settings.providers[0].base_url, "https://api.openai.com/v1");
            assert!(settings.providers[0].has_key);
            assert_eq!(settings.active_provider_id.as_deref(), Some("prov-openai"));
        }
        other => panic!("unexpected response: {other:?}"),
    }
    assert_eq!(
        env.secrets.get("prov-openai").unwrap().as_deref(),
        Some(secret)
    );

    let on_disk = fs::read_to_string(env.dir.join("providers.json")).expect("settings file");
    assert!(!on_disk.contains(secret));
    assert!(on_disk.contains("prov-openai"));

    let fetched = invoke(&env, json!({ "kind": "getProviderSettings" }))
        .expect("getProviderSettings succeeds");
    match decode(fetched) {
        ShellResponse::ProviderSettings { settings } => {
            assert_eq!(settings.providers.len(), 1);
            assert!(settings.providers[0].has_key);
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let updated = invoke(
        &env,
        json!({
            "kind": "saveProvider",
            "provider": {
                "id": "prov-openai",
                "name": "OpenAI renamed",
                "kind": "openAiCompatible",
                "baseUrl": "https://api.openai.com/v1",
                "model": "gpt-4o",
                "apiKey": null
            }
        }),
    )
    .expect("update without a key keeps the stored key");
    match decode(updated) {
        ShellResponse::ProviderSaved { settings } => {
            assert_eq!(settings.providers[0].name, "OpenAI renamed");
            assert!(settings.providers[0].has_key);
        }
        other => panic!("unexpected response: {other:?}"),
    }
    assert_eq!(
        env.secrets.get("prov-openai").unwrap().as_deref(),
        Some(secret)
    );

    let second = invoke(
        &env,
        json!({
            "kind": "saveProvider",
            "provider": {
                "id": "prov-ollama",
                "name": "Local Ollama",
                "kind": "ollama",
                "baseUrl": "http://127.0.0.1:11434",
                "model": "llama3.2",
                "apiKey": null
            }
        }),
    )
    .expect("local provider saves");
    match decode(second) {
        ShellResponse::ProviderSaved { settings } => {
            assert_eq!(settings.providers.len(), 2);
            assert_eq!(settings.active_provider_id.as_deref(), Some("prov-openai"));
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let activated = invoke(
        &env,
        json!({ "kind": "setActiveProvider", "id": "prov-ollama" }),
    )
    .expect("setActiveProvider succeeds");
    match decode(activated) {
        ShellResponse::ActiveProviderSet { settings } => {
            assert_eq!(settings.active_provider_id.as_deref(), Some("prov-ollama"));
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let deleted = invoke(
        &env,
        json!({ "kind": "deleteProvider", "id": "prov-openai" }),
    )
    .expect("deleteProvider succeeds");
    match decode(deleted) {
        ShellResponse::ProviderDeleted { settings } => {
            assert_eq!(settings.providers.len(), 1);
            assert_eq!(settings.providers[0].id, "prov-ollama");
        }
        other => panic!("unexpected response: {other:?}"),
    }
    assert!(env.secrets.is_empty());
}

#[test]
fn provider_validation_errors_surface_with_codes() {
    let env = setup("provider-errors");

    let missing_key = invoke(
        &env,
        json!({
            "kind": "saveProvider",
            "provider": {
                "id": "prov-openai",
                "name": "OpenAI",
                "kind": "openAiCompatible",
                "baseUrl": "https://api.openai.com/v1",
                "model": "gpt-4o-mini",
                "apiKey": ""
            }
        }),
    )
    .expect_err("an explicit empty key is rejected");
    assert_eq!(error_code(missing_key), "invalid-api-key");

    let bad_url = invoke(
        &env,
        json!({
            "kind": "saveProvider",
            "provider": {
                "id": "prov-bad",
                "name": "Bad",
                "kind": "ollama",
                "baseUrl": "file:///etc/passwd",
                "model": "llama3.2",
                "apiKey": null
            }
        }),
    )
    .expect_err("non-http base URL is rejected");
    assert_eq!(error_code(bad_url), "invalid-provider");

    let unknown_active = invoke(
        &env,
        json!({ "kind": "setActiveProvider", "id": "prov-missing" }),
    )
    .expect_err("unknown provider cannot be activated");
    assert_eq!(error_code(unknown_active), "provider-not-found");
}

#[test]
fn chat_commands_validate_before_touching_the_network() {
    let env = setup("chat-validation");

    let empty = invoke(
        &env,
        json!({
            "kind": "startChat",
            "requestId": "req-1",
            "providerId": null,
            "messages": []
        }),
    )
    .expect_err("empty messages are rejected");
    assert_eq!(error_code(empty), "invalid-messages");

    let no_provider = invoke(
        &env,
        json!({
            "kind": "startChat",
            "requestId": "req-2",
            "providerId": null,
            "messages": [{ "role": "user", "content": "Hello" }]
        }),
    )
    .expect_err("no configured provider is rejected");
    assert_eq!(error_code(no_provider), "no-provider");

    let bad_id = invoke(&env, json!({ "kind": "cancelChat", "requestId": "bad id" }))
        .expect_err("invalid request id is rejected");
    assert_eq!(error_code(bad_id), "invalid-request");

    let cancel_idle = invoke(&env, json!({ "kind": "cancelChat", "requestId": "req-idle" }))
        .expect("cancelling an inactive request is a no-op");
    match decode(cancel_idle) {
        ShellResponse::ChatCancelRequested {
            request_id,
            was_active,
        } => {
            assert_eq!(request_id, "req-idle");
            assert!(!was_active);
        }
        other => panic!("unexpected response: {other:?}"),
    }
}

#[test]
fn conversations_round_trip_through_ipc() {
    let env = setup("conversations");
    let conversation = json!({
        "id": "conv-test-1",
        "title": "Hello there",
        "createdAt": "2026-12-26T10:00:00.000Z",
        "updatedAt": "2026-12-26T10:00:04.000Z",
        "providerId": "prov-ollama",
        "model": "llama3.2",
        "turns": [
            { "id": "turn-1", "role": "user", "content": "Hello there", "at": "2026-12-26T10:00:00.000Z" },
            {
                "id": "turn-2",
                "role": "assistant",
                "content": "General Kenobi.",
                "at": "2026-12-26T10:00:04.000Z",
                "model": "llama3.2",
                "stopped": true
            }
        ]
    });

    let saved = invoke(
        &env,
        json!({ "kind": "saveConversation", "conversation": conversation }),
    )
    .expect("saveConversation succeeds");
    match decode(saved) {
        ShellResponse::ConversationSaved { summary } => {
            assert_eq!(summary.id, "conv-test-1");
            assert_eq!(summary.title, "Hello there");
            assert_eq!(summary.turn_count, 2);
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let listed =
        invoke(&env, json!({ "kind": "listConversations" })).expect("listConversations succeeds");
    match decode(listed) {
        ShellResponse::ConversationsListed { conversations } => {
            assert_eq!(conversations.len(), 1);
            assert_eq!(conversations[0].id, "conv-test-1");
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let loaded = invoke(
        &env,
        json!({ "kind": "loadConversation", "id": "conv-test-1" }),
    )
    .expect("loadConversation succeeds");
    match decode(loaded) {
        ShellResponse::ConversationLoaded { conversation } => {
            assert_eq!(conversation.turns.len(), 2);
            assert_eq!(conversation.turns[1].content, "General Kenobi.");
            assert!(conversation.turns[1].stopped);
            assert_eq!(conversation.provider_id.as_deref(), Some("prov-ollama"));
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let invalid = invoke(
        &env,
        json!({
            "kind": "saveConversation",
            "conversation": {
                "id": "bad id",
                "title": "Broken",
                "createdAt": "now",
                "updatedAt": "now",
                "turns": []
            }
        }),
    )
    .expect_err("invalid conversation ids are rejected");
    assert_eq!(error_code(invalid), "invalid-conversation");

    let deleted = invoke(
        &env,
        json!({ "kind": "deleteConversation", "id": "conv-test-1" }),
    )
    .expect("deleteConversation succeeds");
    match decode(deleted) {
        ShellResponse::ConversationDeleted { id, removed } => {
            assert_eq!(id, "conv-test-1");
            assert!(removed);
        }
        other => panic!("unexpected response: {other:?}"),
    }

    let deleted_again = invoke(
        &env,
        json!({ "kind": "deleteConversation", "id": "conv-test-1" }),
    )
    .expect("deleting twice is idempotent");
    match decode(deleted_again) {
        ShellResponse::ConversationDeleted { removed, .. } => assert!(!removed),
        other => panic!("unexpected response: {other:?}"),
    }
}
