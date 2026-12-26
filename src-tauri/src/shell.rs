use std::{fs, path::Path, time::UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;

use crate::{
    chat::{self, ChatEvent, ChatMessage, ChatSink},
    conversations::{self, Conversation, ConversationSummary},
    crash::{self, PrivacySettings},
    guard::{
        self, ActionRun, GuardConfig, GuardSnapshot, Reminder, Routine, RoutineStep,
    },
    providers::{self, ProviderSettings, SaveProviderInput},
    state::AppState,
    update::{self, UpdateInfo},
    voice::{self, VoiceCapabilities, VoiceState, VoiceStateEvent},
    show_main_window, toggle_quick_panel,
};

pub const MAX_NOTE_BYTES: u64 = 200 * 1024;
pub const MAX_TRANSCRIPT_BYTES: usize = 2 * 1024 * 1024;
pub const NOTE_EXTENSIONS: [&str; 8] = ["txt", "md", "markdown", "json", "log", "csv", "yaml", "yml"];
const DEFAULT_TRANSCRIPT_NAME: &str = "ultron-session.md";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ShellRequest {
    Status,
    OpenNote,
    SaveTranscript {
        contents: String,
        suggested_name: String,
    },
    GetProviderSettings,
    SaveProvider {
        provider: SaveProviderInput,
    },
    DeleteProvider {
        id: String,
    },
    SetActiveProvider {
        id: String,
    },
    StartChat {
        request_id: String,
        provider_id: Option<String>,
        messages: Vec<ChatMessage>,
    },
    CancelChat {
        request_id: String,
    },
    SaveConversation {
        conversation: Conversation,
    },
    LoadConversation {
        id: String,
    },
    ListConversations,
    DeleteConversation {
        id: String,
    },
    GetVoiceCapabilities,
    Transcribe {
        audio_base64: String,
        sample_rate: u32,
    },
    SetVoiceState {
        state: VoiceState,
    },
    ToggleQuickPanel,
    ShowMainWindow,
    GetGuardSnapshot,
    PreviewAction {
        title: Option<String>,
        source: Option<String>,
        steps: Vec<RoutineStep>,
    },
    DecideAction {
        run_id: String,
        approve: bool,
    },
    CancelAction {
        run_id: String,
    },
    EmergencyStop,
    AddAllowedRoot,
    RemoveAllowedRoot {
        path: String,
    },
    SaveRoutine {
        id: Option<String>,
        name: String,
        steps: Vec<RoutineStep>,
    },
    DeleteRoutine {
        id: String,
    },
    AddReminder {
        title: String,
        due_at_ms: u64,
    },
    CompleteReminder {
        id: String,
    },
    DeleteReminder {
        id: String,
    },
    CheckUpdate,
    InstallUpdate,
    RestartApp,
    GetPrivacySettings,
    SetCrashReports {
        enabled: bool,
    },
    ReportCrash {
        report_kind: String,
        message: String,
        stack: String,
    },
    ClearCrashReports,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShellStatus {
    pub app_name: String,
    pub app_version: String,
    pub tauri_version: String,
    pub os: String,
    pub os_name: String,
    pub arch: String,
    pub hostname: String,
    pub logical_cpus: usize,
    pub pid: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenedNote {
    pub name: String,
    pub path: String,
    pub extension: String,
    pub size_bytes: u64,
    pub modified_ms: Option<u64>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ShellResponse {
    Status { status: ShellStatus },
    NoteOpened { note: OpenedNote },
    TranscriptSaved { path: String },
    Cancelled,
    ProviderSettings { settings: ProviderSettings },
    ProviderSaved { settings: ProviderSettings },
    ProviderDeleted { settings: ProviderSettings },
    ActiveProviderSet { settings: ProviderSettings },
    ChatStarted {
        request_id: String,
        provider: String,
        model: String,
    },
    ChatCancelRequested {
        request_id: String,
        was_active: bool,
    },
    ConversationSaved { summary: ConversationSummary },
    ConversationLoaded { conversation: Conversation },
    ConversationsListed { conversations: Vec<ConversationSummary> },
    ConversationDeleted { id: String, removed: bool },
    VoiceCapabilities { capabilities: VoiceCapabilities },
    Transcribed { text: String, engine: String },
    VoiceStateSet { state: VoiceState },
    QuickPanelToggled { visible: bool },
    MainWindowShown,
    GuardSnapshot { snapshot: GuardSnapshot },
    ActionPreviewed { run: ActionRun },
    ActionDecided { run: ActionRun },
    ActionCancelRequested { run_id: String, cancelled: bool },
    EmergencyStopped { cancelled_runs: usize },
    AllowedRootAdded { config: GuardConfig },
    AllowedRootRemoved { config: GuardConfig },
    RoutineSaved { routine: Routine },
    RoutineDeleted { removed: bool },
    ReminderAdded { reminder: Reminder },
    ReminderCompleted { reminder: Reminder },
    ReminderDeleted { removed: bool },
    UpdateInfo { update: UpdateInfo },
    PrivacySettings { settings: PrivacySettings },
    CrashReportsSet { settings: PrivacySettings },
    CrashReported { recorded: bool },
    CrashReportsCleared { removed: usize },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShellError {
    pub code: String,
    pub message: String,
}

impl ShellError {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
        }
    }
}

pub fn handler<R: Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![shell]
}

struct TauriChatSink<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> ChatSink for TauriChatSink<R> {
    fn emit(&self, event: ChatEvent) {
        if let Err(error) = self.app.emit("chat-event", event) {
            eprintln!("Ultron: could not emit a chat event ({error})");
        }
    }
}

#[tauri::command]
pub async fn shell<R: Runtime>(
    app: AppHandle<R>,
    request: ShellRequest,
) -> Result<ShellResponse, ShellError> {
    match request {
        ShellRequest::Status => Ok(ShellResponse::Status {
            status: collect_status(&app),
        }),
        ShellRequest::OpenNote => open_note(&app).await,
        ShellRequest::SaveTranscript {
            contents,
            suggested_name,
        } => save_transcript(&app, contents, suggested_name).await,
        ShellRequest::GetProviderSettings => {
            let state = app.state::<AppState>();
            let path = state.settings_path(&app)?;
            let settings = providers::load_settings(&path, state.secrets.as_ref())?;
            Ok(ShellResponse::ProviderSettings { settings })
        }
        ShellRequest::SaveProvider { provider } => {
            let state = app.state::<AppState>();
            let path = state.settings_path(&app)?;
            let settings = providers::save_provider(&path, state.secrets.as_ref(), provider)?;
            Ok(ShellResponse::ProviderSaved { settings })
        }
        ShellRequest::DeleteProvider { id } => {
            let state = app.state::<AppState>();
            let path = state.settings_path(&app)?;
            let settings = providers::delete_provider(&path, state.secrets.as_ref(), &id)?;
            Ok(ShellResponse::ProviderDeleted { settings })
        }
        ShellRequest::SetActiveProvider { id } => {
            let state = app.state::<AppState>();
            let path = state.settings_path(&app)?;
            let settings = providers::set_active_provider(&path, state.secrets.as_ref(), &id)?;
            Ok(ShellResponse::ActiveProviderSet { settings })
        }
        ShellRequest::StartChat {
            request_id,
            provider_id,
            messages,
        } => {
            chat::validate_request_id(&request_id)?;
            chat::validate_messages(&messages)?;
            let state = app.state::<AppState>();
            let path = state.settings_path(&app)?;
            let resolved = providers::resolve_provider(&path, state.secrets.as_ref(), provider_id.as_deref())?;
            let cancel = state.chats.register(&request_id)?;
            let provider = resolved.config;
            let api_key = resolved.api_key;
            let client = state.client.clone();
            let provider_label = provider.name.clone();
            let model_label = provider.model.clone();
            let task_app = app.clone();
            let task_request_id = request_id.clone();
            tauri::async_runtime::spawn(async move {
                let sink = TauriChatSink {
                    app: task_app.clone(),
                };
                chat::run_chat(
                    &client,
                    &provider,
                    api_key.as_deref(),
                    messages,
                    &task_request_id,
                    cancel,
                    &sink,
                )
                .await;
                task_app.state::<AppState>().chats.finish(&task_request_id);
            });
            Ok(ShellResponse::ChatStarted {
                request_id,
                provider: provider_label,
                model: model_label,
            })
        }
        ShellRequest::CancelChat { request_id } => {
            chat::validate_request_id(&request_id)?;
            let was_active = app.state::<AppState>().chats.cancel(&request_id);
            Ok(ShellResponse::ChatCancelRequested {
                request_id,
                was_active,
            })
        }
        ShellRequest::SaveConversation { conversation } => {
            let state = app.state::<AppState>();
            let path = state.conversations_path(&app)?;
            let summary = conversations::save_conversation(&path, conversation)?;
            Ok(ShellResponse::ConversationSaved { summary })
        }
        ShellRequest::LoadConversation { id } => {
            let state = app.state::<AppState>();
            let path = state.conversations_path(&app)?;
            let conversation = conversations::load_conversation(&path, &id)?;
            Ok(ShellResponse::ConversationLoaded { conversation })
        }
        ShellRequest::ListConversations => {
            let state = app.state::<AppState>();
            let path = state.conversations_path(&app)?;
            let conversations = conversations::list_conversations(&path)?;
            Ok(ShellResponse::ConversationsListed { conversations })
        }
        ShellRequest::DeleteConversation { id } => {
            let state = app.state::<AppState>();
            let path = state.conversations_path(&app)?;
            let removed = conversations::delete_conversation(&path, &id)?;
            Ok(ShellResponse::ConversationDeleted { id, removed })
        }
        ShellRequest::GetVoiceCapabilities => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let capabilities = voice::capabilities(&data_dir);
            Ok(ShellResponse::VoiceCapabilities { capabilities })
        }
        ShellRequest::Transcribe {
            audio_base64,
            sample_rate,
        } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let transcription = tauri::async_runtime::spawn_blocking(move || {
                voice::transcribe(&data_dir, &audio_base64, sample_rate)
            })
            .await
            .map_err(|error| {
                ShellError::new(
                    "stt-failed",
                    format!("Local transcription stopped unexpectedly: {error}"),
                )
            })??;
            Ok(ShellResponse::Transcribed {
                text: transcription.text,
                engine: transcription.engine,
            })
        }
        ShellRequest::SetVoiceState { state } => {
            app.emit("voice-state", VoiceStateEvent { state })
                .map_err(|error| {
                    ShellError::new(
                        "voice-event",
                        format!("Ultron could not broadcast the voice state: {error}"),
                    )
                })?;
            Ok(ShellResponse::VoiceStateSet { state })
        }
        ShellRequest::ToggleQuickPanel => Ok(ShellResponse::QuickPanelToggled {
            visible: toggle_quick_panel(&app),
        }),
        ShellRequest::ShowMainWindow => {
            show_main_window(&app);
            Ok(ShellResponse::MainWindowShown)
        }
        ShellRequest::GetGuardSnapshot => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let snapshot = guard::snapshot(&data_dir, &state.guard)?;
            Ok(ShellResponse::GuardSnapshot { snapshot })
        }
        ShellRequest::PreviewAction {
            title,
            source,
            steps,
        } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let run = guard::preview_run(
                &state.guard,
                &data_dir,
                title,
                source,
                steps,
                guard::now_ms(),
            )?;
            Ok(ShellResponse::ActionPreviewed { run })
        }
        ShellRequest::DecideAction { run_id, approve } => {
            let run = guard::decide_run(&app, &run_id, approve, guard::now_ms())?;
            Ok(ShellResponse::ActionDecided { run })
        }
        ShellRequest::CancelAction { run_id } => {
            let cancelled = guard::cancel_run(&app, &run_id)?;
            Ok(ShellResponse::ActionCancelRequested { run_id, cancelled })
        }
        ShellRequest::EmergencyStop => {
            let cancelled_runs = guard::emergency_stop(&app);
            Ok(ShellResponse::EmergencyStopped { cancelled_runs })
        }
        ShellRequest::AddAllowedRoot => {
            let Some(folder) = choose_allowed_folder(&app).await? else {
                return Ok(ShellResponse::Cancelled);
            };
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let config = guard::add_allowed_root(&data_dir, &folder.to_string_lossy())?;
            Ok(ShellResponse::AllowedRootAdded { config })
        }
        ShellRequest::RemoveAllowedRoot { path } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let config = guard::remove_allowed_root(&data_dir, &path)?;
            Ok(ShellResponse::AllowedRootRemoved { config })
        }
        ShellRequest::SaveRoutine { id, name, steps } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let routine = guard::save_routine(&data_dir, id, name, steps, guard::now_ms())?;
            Ok(ShellResponse::RoutineSaved { routine })
        }
        ShellRequest::DeleteRoutine { id } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let removed = guard::delete_routine(&data_dir, &id)?;
            Ok(ShellResponse::RoutineDeleted { removed })
        }
        ShellRequest::AddReminder { title, due_at_ms } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let reminder = guard::add_reminder(&data_dir, &title, due_at_ms, guard::now_ms())?;
            guard::emit_guard(
                &app,
                guard::GuardEvent::ReminderAdded {
                    reminder: reminder.clone(),
                },
            );
            Ok(ShellResponse::ReminderAdded { reminder })
        }
        ShellRequest::CompleteReminder { id } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let reminder = guard::complete_reminder(&data_dir, &id, guard::now_ms())?;
            Ok(ShellResponse::ReminderCompleted { reminder })
        }
        ShellRequest::DeleteReminder { id } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let removed = guard::delete_reminder(&data_dir, &id)?;
            Ok(ShellResponse::ReminderDeleted { removed })
        }
        ShellRequest::CheckUpdate => {
            let update = update::check(&app).await?;
            Ok(ShellResponse::UpdateInfo { update })
        }
        ShellRequest::InstallUpdate => {
            let update = update::install(&app).await?;
            Ok(ShellResponse::UpdateInfo { update })
        }
        ShellRequest::RestartApp => update::restart(&app),
        ShellRequest::GetPrivacySettings => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            Ok(ShellResponse::PrivacySettings {
                settings: crash::settings(&data_dir),
            })
        }
        ShellRequest::SetCrashReports { enabled } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            crash::set_enabled(&data_dir, enabled)?;
            Ok(ShellResponse::CrashReportsSet {
                settings: crash::settings(&data_dir),
            })
        }
        ShellRequest::ReportCrash {
            report_kind,
            message,
            stack,
        } => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let recorded = crash::report(&data_dir, &report_kind, &message, &stack)?.is_some();
            Ok(ShellResponse::CrashReported { recorded })
        }
        ShellRequest::ClearCrashReports => {
            let state = app.state::<AppState>();
            let data_dir = state.data_dir(&app)?;
            let removed = crash::clear(&data_dir)?;
            Ok(ShellResponse::CrashReportsCleared { removed })
        }
    }
}

async fn choose_allowed_folder<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Option<std::path::PathBuf>, ShellError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |folder| {
        let _ = tx.send(folder);
    });
    let Some(folder) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    folder
        .into_path()
        .map(Some)
        .map_err(|_| ShellError::new("dialog-path", "That selection is not a local folder."))
}

pub fn collect_status<R: Runtime>(app: &AppHandle<R>) -> ShellStatus {
    let package = app.package_info();
    ShellStatus {
        app_name: package.name.clone(),
        app_version: package.version.to_string(),
        tauri_version: tauri::VERSION.to_owned(),
        os: std::env::consts::OS.to_owned(),
        os_name: os_display_name(),
        arch: std::env::consts::ARCH.to_owned(),
        hostname: hostname::get()
            .ok()
            .and_then(|name| name.into_string().ok())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "unknown-host".to_owned()),
        logical_cpus: std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(0),
        pid: std::process::id(),
    }
}

async fn open_note<R: Runtime>(app: &AppHandle<R>) -> Result<ShellResponse, ShellError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Notes and text", &NOTE_EXTENSIONS)
        .pick_file(move |file| {
            let _ = tx.send(file);
        });

    let Some(file) = rx.await.ok().flatten() else {
        return Ok(ShellResponse::Cancelled);
    };
    let path = file
        .into_path()
        .map_err(|_| ShellError::new("dialog-path", "That selection is not a local file."))?;
    Ok(ShellResponse::NoteOpened {
        note: read_note(&path)?,
    })
}

async fn save_transcript<R: Runtime>(
    app: &AppHandle<R>,
    contents: String,
    suggested_name: String,
) -> Result<ShellResponse, ShellError> {
    ensure_transcript_size(&contents)?;
    let file_name = sanitize_file_name(&suggested_name);

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Markdown", &["md"])
        .set_file_name(&file_name)
        .save_file(move |file| {
            let _ = tx.send(file);
        });

    let Some(file) = rx.await.ok().flatten() else {
        return Ok(ShellResponse::Cancelled);
    };
    let mut path = file
        .into_path()
        .map_err(|_| ShellError::new("dialog-path", "That destination is not a local file."))?;
    if path.extension().is_none() {
        path.set_extension("md");
    }
    write_transcript(&path, &contents)?;
    Ok(ShellResponse::TranscriptSaved {
        path: path.display().to_string(),
    })
}

pub fn read_note(path: &Path) -> Result<OpenedNote, ShellError> {
    let metadata = fs::metadata(path).map_err(|_| {
        ShellError::new(
            "note-unreadable",
            "Ultron could not read that note. Check that it still exists and is readable.",
        )
    })?;
    if !metadata.is_file() {
        return Err(ShellError::new(
            "note-not-file",
            "Ultron can only open a single text file as a note.",
        ));
    }

    let extension = extension_of(path).ok_or_else(unsupported_note)?;
    if !NOTE_EXTENSIONS.contains(&extension.as_str()) {
        return Err(unsupported_note());
    }

    if metadata.len() > MAX_NOTE_BYTES {
        let kilobytes = metadata.len().div_ceil(1024);
        return Err(ShellError::new(
            "note-too-large",
            format!("That note is {kilobytes} KB. The Phase 1 limit is 200 KB."),
        ));
    }

    let bytes = fs::read(path).map_err(|_| {
        ShellError::new(
            "note-unreadable",
            "Ultron could not read that note. Check that it still exists and is readable.",
        )
    })?;
    if bytes.iter().take(8192).any(|byte| *byte == 0) {
        return Err(ShellError::new(
            "note-binary",
            "That file looks binary. Ultron opens plain-text notes in Phase 1.",
        ));
    }
    let content = String::from_utf8(bytes).map_err(|_| {
        ShellError::new(
            "note-encoding",
            "That note is not valid UTF-8 text, so Ultron left it untouched.",
        )
    })?;

    let modified_ms = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64);

    Ok(OpenedNote {
        name: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("note")
            .to_owned(),
        path: path.display().to_string(),
        extension,
        size_bytes: metadata.len(),
        modified_ms,
        content: content.trim_start_matches('\u{feff}').to_owned(),
    })
}

pub fn write_transcript(path: &Path, contents: &str) -> Result<(), ShellError> {
    ensure_transcript_size(contents)?;
    fs::write(path, contents.as_bytes()).map_err(|error| {
        ShellError::new(
            "transcript-write",
            format!("Ultron could not write the transcript: {error}"),
        )
    })
}

pub fn sanitize_file_name(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .filter(|character| {
            !character.is_control()
                && !matches!(character, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .take(80)
        .collect();
    let mut cleaned = cleaned.trim().trim_matches('.').trim().to_owned();
    if cleaned.is_empty() {
        return DEFAULT_TRANSCRIPT_NAME.to_owned();
    }
    if !cleaned.to_ascii_lowercase().ends_with(".md") {
        cleaned.push_str(".md");
    }
    cleaned
}

pub fn parse_os_pretty_name(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.strip_prefix("PRETTY_NAME=")?.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|inner| inner.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|inner| inner.strip_suffix('\'')))
            .unwrap_or(value)
            .trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

pub fn os_display_name() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = fs::read_to_string("/etc/os-release") {
            if let Some(name) = parse_os_pretty_name(&text) {
                return name;
            }
        }
        return "Linux".to_owned();
    }
    #[cfg(target_os = "macos")]
    {
        return "macOS".to_owned();
    }
    #[cfg(target_os = "windows")]
    {
        return "Windows".to_owned();
    }
    #[allow(unreachable_code)]
    std::env::consts::OS.to_owned()
}

fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
}

fn unsupported_note() -> ShellError {
    ShellError::new(
        "unsupported-note",
        "Ultron opens txt, md, markdown, json, log, csv, yaml and yml notes in Phase 1.",
    )
}

fn ensure_transcript_size(contents: &str) -> Result<(), ShellError> {
    if contents.len() > MAX_TRANSCRIPT_BYTES {
        return Err(ShellError::new(
            "transcript-too-large",
            "This session is larger than 2 MB. Clear the stream and try saving again.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "ultron-shell-tests-{}-{id}-{label}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn requests_serialize_with_the_frontend_contract() {
        let save = ShellRequest::SaveTranscript {
            contents: "# Session".to_owned(),
            suggested_name: "ultron-session.md".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(&save).unwrap(),
            json!({
                "kind": "saveTranscript",
                "contents": "# Session",
                "suggestedName": "ultron-session.md"
            })
        );
        assert_eq!(
            serde_json::from_value::<ShellRequest>(json!({ "kind": "status" })).unwrap(),
            ShellRequest::Status
        );
        assert_eq!(
            serde_json::from_value::<ShellRequest>(json!({ "kind": "openNote" })).unwrap(),
            ShellRequest::OpenNote
        );
    }

    #[test]
    fn responses_serialize_with_the_frontend_contract() {
        let response = ShellResponse::TranscriptSaved {
            path: "/tmp/session.md".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(&response).unwrap(),
            json!({ "kind": "transcriptSaved", "path": "/tmp/session.md" })
        );
        assert_eq!(
            serde_json::to_value(ShellResponse::Cancelled).unwrap(),
            json!({ "kind": "cancelled" })
        );
    }

    #[test]
    fn parses_pretty_name_from_os_release() {
        let text = "NAME=\"Debian GNU/Linux\"\nPRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nID=debian\n";
        assert_eq!(
            parse_os_pretty_name(text).as_deref(),
            Some("Debian GNU/Linux 12 (bookworm)")
        );
        assert_eq!(parse_os_pretty_name("PRETTY_NAME=\n"), None);
        assert_eq!(parse_os_pretty_name("ID=debian\n"), None);
    }

    #[test]
    fn sanitizes_transcript_names() {
        assert_eq!(sanitize_file_name("session.md"), "session.md");
        assert_eq!(sanitize_file_name("  ../../etc/passwd  "), "etcpasswd.md");
        assert_eq!(sanitize_file_name("notes/2026:wrap"), "notes2026wrap.md");
        assert_eq!(sanitize_file_name("..."), "ultron-session.md");
        assert_eq!(sanitize_file_name(""), "ultron-session.md");
        assert_eq!(sanitize_file_name("report.txt"), "report.txt.md");
        assert!(sanitize_file_name(&"a".repeat(200)).chars().count() <= 83);
    }

    #[test]
    fn reads_allowed_notes_and_reports_real_metadata() {
        let dir = temp_dir("read-ok");
        let path = dir.join("planning.MD");
        fs::write(&path, "\u{feff}# Launch\nShip the shell.\n").unwrap();

        let note = read_note(&path).unwrap();
        assert_eq!(note.name, "planning.MD");
        assert_eq!(note.extension, "md");
        assert_eq!(note.content, "# Launch\nShip the shell.\n");
        assert_eq!(note.size_bytes, "# Launch\nShip the shell.\n".len() as u64 + 3);
        assert!(note.modified_ms.is_some());
        assert!(note.path.ends_with("planning.MD"));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn note_size_limit_is_enforced_at_the_exact_boundary() {
        let dir = temp_dir("size");
        let at_limit = dir.join("at-limit.txt");
        let over_limit = dir.join("over-limit.txt");
        fs::write(&at_limit, vec![b'a'; MAX_NOTE_BYTES as usize]).unwrap();
        fs::write(&over_limit, vec![b'a'; MAX_NOTE_BYTES as usize + 1]).unwrap();

        let note = read_note(&at_limit).unwrap();
        assert_eq!(note.size_bytes, MAX_NOTE_BYTES);

        let error = read_note(&over_limit).unwrap_err();
        assert_eq!(error.code, "note-too-large");
        assert!(error.message.contains("201 KB"));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_unsupported_binary_and_non_utf8_notes() {
        let dir = temp_dir("reject");
        let unsupported = dir.join("script.rs");
        let binary = dir.join("binary.txt");
        let invalid_utf8 = dir.join("invalid.txt");
        fs::write(&unsupported, "fn main() {}").unwrap();
        fs::write(&binary, b"hello\0world").unwrap();
        fs::write(&invalid_utf8, [0xff, 0xfe, 0xfd]).unwrap();

        assert_eq!(read_note(&unsupported).unwrap_err().code, "unsupported-note");
        assert_eq!(read_note(&binary).unwrap_err().code, "note-binary");
        assert_eq!(read_note(&invalid_utf8).unwrap_err().code, "note-encoding");
        assert_eq!(
            read_note(&dir.join("missing.md")).unwrap_err().code,
            "note-unreadable"
        );

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writes_transcripts_and_enforces_the_size_limit() {
        let dir = temp_dir("transcript");
        let path = dir.join("session.md");
        let contents = "# Ultron session\n\n/status\n";
        write_transcript(&path, contents).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), contents);

        let too_large = "x".repeat(MAX_TRANSCRIPT_BYTES + 1);
        let error = write_transcript(&path, &too_large).unwrap_err();
        assert_eq!(error.code, "transcript-too-large");
        assert_eq!(fs::read_to_string(&path).unwrap(), contents);

        fs::remove_dir_all(dir).unwrap();
    }
}
