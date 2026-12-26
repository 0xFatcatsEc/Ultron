use std::{
    collections::HashMap,
    fs,
    io::Write as _,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::sync::watch;

use crate::{
    approval::{
        ApprovalError, ApprovalLedger, ApprovalOutcome, ApprovalPolicy, ApprovalTicket, ToolCall,
        ToolRisk, ToolSpec, ToolRegistry,
    },
    shell::ShellError,
    state::AppState,
};

pub const MAX_STEPS: usize = 12;
pub const MAX_FILE_BYTES: usize = 200 * 1024;
pub const MAX_CLIPBOARD_CHARS: usize = 64 * 1024;
pub const MAX_TEXT_CHARS: usize = 4000;
pub const MAX_ACTIVITY: usize = 200;
pub const MAX_RUNS: usize = 30;
pub const MAX_ROUTINES: usize = 50;
pub const MAX_REMINDERS: usize = 100;
pub const MAX_SEARCH_HITS: usize = 20;
pub const APPROVAL_TTL_MS: u64 = 5 * 60 * 1000;

pub const CANCEL_NONE: u8 = 0;
pub const CANCEL_USER: u8 = 1;
pub const CANCEL_EMERGENCY: u8 = 2;

const SEARCH_EXTENSIONS: [&str; 15] = [
    "txt", "md", "markdown", "json", "log", "csv", "yaml", "yml", "toml", "rs", "ts", "tsx", "js",
    "jsx", "html",
];

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static STORE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn store_lock() -> &'static Mutex<()> {
    STORE_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn next_id(prefix: &str) -> String {
    format!("{prefix}-{}-{}", now_ms(), NEXT_ID.fetch_add(1, Ordering::SeqCst))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GuardConfig {
    pub allowed_roots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineStep {
    pub tool: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeRecord {
    pub kind: String,
    pub summary: String,
    pub path: Option<String>,
    pub before_bytes: Option<u64>,
    pub after_bytes: Option<u64>,
    pub diff: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    pub run_id: String,
    pub step_id: String,
    pub at_ms: u64,
    pub tool: String,
    pub summary: String,
    pub outcome: String,
    pub detail: Option<String>,
    pub changes: Vec<ChangeRecord>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RunStatus {
    Preview,
    Running,
    Completed,
    Cancelled,
    Failed,
    EmergencyStopped,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StepStatus {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StepApproval {
    pub required: bool,
    pub decision: String,
    pub ticket: Option<ApprovalTicket>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    pub id: String,
    pub tool: String,
    pub arguments: Value,
    pub risk: ToolRisk,
    pub requires_approval: bool,
    pub preview: String,
    pub approval: StepApproval,
    pub status: StepStatus,
    pub summary: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
    pub changes: Vec<ChangeRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActionRun {
    pub id: String,
    pub title: String,
    pub source: String,
    pub status: RunStatus,
    pub created_at_ms: u64,
    pub started_at_ms: Option<u64>,
    pub finished_at_ms: Option<u64>,
    pub note: Option<String>,
    pub steps: Vec<StepView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub due_at_ms: u64,
    pub created_at_ms: u64,
    pub done: bool,
    pub notified: bool,
    pub completed_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub steps: Vec<RoutineStep>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GuardSnapshot {
    pub config: GuardConfig,
    pub workspace_root: String,
    pub tools: Vec<ToolSpec>,
    pub runs: Vec<ActionRun>,
    pub activity: Vec<ActivityEntry>,
    pub reminders: Vec<Reminder>,
    pub routines: Vec<Routine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GuardEvent {
    RunUpdated { run: ActionRun },
    Activity { entry: ActivityEntry },
    ReminderAdded { reminder: Reminder },
    ReminderDue { reminder: Reminder },
}

pub struct GuardRuntime {
    pub actions: ActionRegistry,
    pub approvals: Mutex<ApprovalLedger>,
    pub runs: Mutex<HashMap<String, ActionRun>>,
}

impl GuardRuntime {
    pub fn new() -> Self {
        Self {
            actions: ActionRegistry::default(),
            approvals: Mutex::new(ApprovalLedger::new(policy())),
            runs: Mutex::new(HashMap::new()),
        }
    }
}

impl Default for GuardRuntime {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub struct ActionRegistry {
    active: Mutex<HashMap<String, watch::Sender<u8>>>,
}

impl ActionRegistry {
    pub fn register(&self, run_id: &str) -> Result<watch::Receiver<u8>, ShellError> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| ShellError::new("guard-locked", "The action runner is unavailable."))?;
        if active.contains_key(run_id) {
            return Err(ShellError::new("run-active", "That action is already running."));
        }
        let (tx, rx) = watch::channel(CANCEL_NONE);
        active.insert(run_id.to_owned(), tx);
        Ok(rx)
    }

    pub fn cancel(&self, run_id: &str) -> bool {
        let Ok(active) = self.active.lock() else {
            return false;
        };
        let Some(tx) = active.get(run_id) else {
            return false;
        };
        let _ = tx.send(CANCEL_USER);
        true
    }

    pub fn emergency(&self) -> usize {
        let Ok(active) = self.active.lock() else {
            return 0;
        };
        for tx in active.values() {
            let _ = tx.send(CANCEL_EMERGENCY);
        }
        active.len()
    }

    pub fn finish(&self, run_id: &str) {
        if let Ok(mut active) = self.active.lock() {
            active.remove(run_id);
        }
    }

    pub fn active_count(&self) -> usize {
        self.active.lock().map(|active| active.len()).unwrap_or(0)
    }
}

pub fn tool_catalog() -> Vec<ToolSpec> {
    let mut tools = Vec::new();
    tools.push(ToolSpec {
        name: "file.search".into(),
        description: "Search allowlisted text files for a phrase.".into(),
        risk: ToolRisk::ReadOnly,
    });
    tools.push(ToolSpec {
        name: "file.read".into(),
        description: "Read a file inside an allowlisted folder.".into(),
        risk: ToolRisk::ReadOnly,
    });
    tools.push(ToolSpec {
        name: "file.write".into(),
        description: "Write or append a text file inside an allowlisted folder.".into(),
        risk: ToolRisk::LocalWrite,
    });
    tools.push(ToolSpec {
        name: "clipboard.read".into(),
        description: "Read the current clipboard text.".into(),
        risk: ToolRisk::ReadOnly,
    });
    tools.push(ToolSpec {
        name: "clipboard.write".into(),
        description: "Replace the clipboard with text.".into(),
        risk: ToolRisk::LocalWrite,
    });
    tools.push(ToolSpec {
        name: "reminder.add".into(),
        description: "Add a reminder stored on this computer.".into(),
        risk: ToolRisk::LocalWrite,
    });
    tools.push(ToolSpec {
        name: "ui.open".into(),
        description: "Open a link or allowlisted file in its default app.".into(),
        risk: ToolRisk::LocalWrite,
    });
    tools.push(ToolSpec {
        name: "ui.type".into(),
        description: "Type text into the focused window.".into(),
        risk: ToolRisk::LocalWrite,
    });
    tools.push(ToolSpec {
        name: "ui.send".into(),
        description: "Type text and press Enter to send a message.".into(),
        risk: ToolRisk::ExternalSend,
    });
    tools.push(ToolSpec {
        name: "ui.post".into(),
        description: "Type text and press Enter to publish a post.".into(),
        risk: ToolRisk::ExternalSend,
    });
    tools.push(ToolSpec {
        name: "ui.buy".into(),
        description: "Type confirmation text and press Enter to confirm a purchase.".into(),
        risk: ToolRisk::ExternalSend,
    });
    tools.push(ToolSpec {
        name: "ui.delete".into(),
        description: "Type optional text and press Delete in the focused window.".into(),
        risk: ToolRisk::Destructive,
    });
    tools
}

pub fn registry() -> ToolRegistry {
    let mut registry = ToolRegistry::new();
    for spec in tool_catalog() {
        registry
            .register(spec)
            .expect("guard tool names are valid and unique");
    }
    registry
}

pub fn policy() -> ApprovalPolicy {
    ApprovalPolicy::new(registry(), APPROVAL_TTL_MS)
}

pub fn default_workspace(data_dir: &Path) -> PathBuf {
    data_dir.join("workspace")
}

fn store_path(data_dir: &Path, name: &str) -> PathBuf {
    data_dir.join(name)
}

fn read_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T, ShellError> {
    if !path.exists() {
        return Ok(T::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|error| ShellError::new("guard-store", format!("Could not read {}: {error}", path.display())))?;
    if text.trim().is_empty() {
        return Ok(T::default());
    }
    serde_json::from_str(&text)
        .map_err(|error| ShellError::new("guard-store", format!("Could not parse {}: {error}", path.display())))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), ShellError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            ShellError::new("guard-store", format!("Could not create {}: {error}", parent.display()))
        })?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|error| ShellError::new("guard-store", format!("Could not encode data: {error}")))?;
    let temp = path.with_extension("tmp");
    fs::write(&temp, text)
        .map_err(|error| ShellError::new("guard-store", format!("Could not write {}: {error}", temp.display())))?;
    fs::rename(&temp, path)
        .map_err(|error| ShellError::new("guard-store", format!("Could not save {}: {error}", path.display())))
}

pub fn load_config(data_dir: &Path) -> Result<GuardConfig, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let workspace = default_workspace(data_dir);
    fs::create_dir_all(&workspace).map_err(|error| {
        ShellError::new("guard-store", format!("Could not create the workspace folder: {error}"))
    })?;
    let path = store_path(data_dir, "guard.json");
    let mut config: GuardConfig = read_json(&path)?;
    if config.allowed_roots.is_empty() {
        config.allowed_roots.push(workspace.to_string_lossy().into_owned());
        write_json(&path, &config)?;
    }
    Ok(config)
}

pub fn add_allowed_root(data_dir: &Path, raw: &str) -> Result<GuardConfig, ShellError> {
    let canonical = fs::canonicalize(raw.trim()).map_err(|_| {
        ShellError::new("folder-not-found", "That folder does not exist on this computer.")
    })?;
    if !canonical.is_dir() {
        return Err(ShellError::new("folder-not-found", "Only folders can be allowed."));
    }
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let path = store_path(data_dir, "guard.json");
    let mut config: GuardConfig = read_json(&path)?;
    let text = canonical.to_string_lossy().into_owned();
    if !config.allowed_roots.iter().any(|root| root == &text) {
        config.allowed_roots.push(text);
        write_json(&path, &config)?;
    }
    Ok(config)
}

pub fn remove_allowed_root(data_dir: &Path, raw: &str) -> Result<GuardConfig, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let path = store_path(data_dir, "guard.json");
    let mut config: GuardConfig = read_json(&path)?;
    let canonical = fs::canonicalize(raw.trim())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| raw.trim().to_owned());
    if config.allowed_roots.len() <= 1 {
        return Err(ShellError::new(
            "last-allowed-folder",
            "Keep at least one allowed folder so actions have a place to work.",
        ));
    }
    let before = config.allowed_roots.len();
    config
        .allowed_roots
        .retain(|root| root != raw.trim() && root != &canonical);
    if config.allowed_roots.len() == before {
        return Err(ShellError::new("folder-not-found", "That folder is not on the allowlist."));
    }
    write_json(&path, &config)?;
    Ok(config)
}

fn allowed_roots(config: &GuardConfig) -> Result<Vec<PathBuf>, ShellError> {
    let mut roots = Vec::new();
    for raw in &config.allowed_roots {
        if let Ok(canonical) = fs::canonicalize(raw) {
            if canonical.is_dir() {
                roots.push(canonical);
            }
        }
    }
    if roots.is_empty() {
        return Err(ShellError::new(
            "no-allowed-roots",
            "No allowed folders exist. Add a folder in Guard settings.",
        ));
    }
    Ok(roots)
}

fn inside_any(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

fn resolve_allowed_path(
    config: &GuardConfig,
    raw: &str,
    must_exist: bool,
) -> Result<PathBuf, ShellError> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 4096 || raw.contains('\0') {
        return Err(ShellError::new("invalid-arguments", "A valid file path is required."));
    }
    let input = Path::new(raw);
    if input
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(ShellError::new(
            "path-not-allowed",
            "Paths may not contain '..'. Use a path inside an allowed folder.",
        ));
    }
    let roots = allowed_roots(config)?;
    let candidate = if input.is_absolute() {
        input.to_path_buf()
    } else {
        roots[0].join(input)
    };
    if must_exist {
        let canonical = fs::canonicalize(&candidate).map_err(|_| {
            ShellError::new(
                "file-not-found",
                format!("{} does not exist inside an allowed folder.", candidate.display()),
            )
        })?;
        if !inside_any(&canonical, &roots) {
            return Err(ShellError::new(
                "path-not-allowed",
                "That file is outside the allowed folders.",
            ));
        }
        return Ok(canonical);
    }
    if candidate.exists() {
        let canonical = fs::canonicalize(&candidate).map_err(|error| {
            ShellError::new("path-not-allowed", format!("Could not resolve {}: {error}", candidate.display()))
        })?;
        if !inside_any(&canonical, &roots) {
            return Err(ShellError::new(
                "path-not-allowed",
                "That file is outside the allowed folders.",
            ));
        }
        if canonical.is_dir() {
            return Err(ShellError::new("invalid-arguments", "That path is a folder, not a file."));
        }
        return Ok(canonical);
    }
    let mut ancestor = candidate.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !ancestor.exists() {
        let Some(name) = ancestor.file_name() else {
            return Err(ShellError::new("path-not-allowed", "That path is not valid."));
        };
        tail.push(name.to_os_string());
        let Some(parent) = ancestor.parent() else {
            return Err(ShellError::new("path-not-allowed", "That path is not valid."));
        };
        ancestor = parent;
    }
    let canonical_ancestor = fs::canonicalize(ancestor).map_err(|error| {
        ShellError::new("path-not-allowed", format!("Could not resolve {}: {error}", ancestor.display()))
    })?;
    if !inside_any(&canonical_ancestor, &roots) {
        return Err(ShellError::new(
            "path-not-allowed",
            "That file is outside the allowed folders.",
        ));
    }
    let mut result = canonical_ancestor;
    for part in tail.into_iter().rev() {
        result.push(part);
    }
    Ok(result)
}

fn required_string(args: &Value, key: &str, label: &str, max_chars: usize) -> Result<String, ShellError> {
    let value = args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if value.is_empty() {
        return Err(ShellError::new("invalid-arguments", format!("{label} is required.")));
    }
    if value.chars().count() > max_chars {
        return Err(ShellError::new(
            "invalid-arguments",
            format!("{label} must be at most {max_chars} characters."),
        ));
    }
    Ok(value.to_owned())
}

fn optional_string(args: &Value, key: &str, label: &str, max_chars: usize) -> Result<String, ShellError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => {
            if value.chars().count() > max_chars {
                return Err(ShellError::new(
                    "invalid-arguments",
                    format!("{label} must be at most {max_chars} characters."),
                ));
            }
            Ok(value.clone())
        }
        _ => Err(ShellError::new("invalid-arguments", format!("{label} must be text."))),
    }
}

fn preview_text(text: &str, max: usize) -> String {
    let single: String = text.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    if single.chars().count() <= max {
        single
    } else {
        let mut cut: String = single.chars().take(max).collect();
        cut.push('…');
        cut
    }
}

fn validate_ui_open(config: &GuardConfig, target: &str) -> Result<String, ShellError> {
    if target.starts_with("https://") || target.starts_with("http://") {
        return Ok(target.to_owned());
    }
    let path = resolve_allowed_path(config, target, true)?;
    Ok(path.to_string_lossy().into_owned())
}

pub fn describe_step(config: &GuardConfig, tool: &str, args: &Value) -> Result<String, ShellError> {
    match tool {
        "file.search" => {
            let query = required_string(args, "query", "Search query", 200)?;
            let root = optional_string(args, "root", "Folder", 4096)?;
            if root.is_empty() {
                let roots = allowed_roots(config)?;
                Ok(format!(
                    "Search {} for \"{}\"",
                    roots[0].display(),
                    preview_text(&query, 80)
                ))
            } else {
                let path = resolve_allowed_path(config, &root, true)?;
                if !path.is_dir() {
                    return Err(ShellError::new("invalid-arguments", "Search root must be a folder."));
                }
                Ok(format!("Search {} for \"{}\"", path.display(), preview_text(&query, 80)))
            }
        }
        "file.read" => {
            let raw = required_string(args, "path", "File path", 4096)?;
            let path = resolve_allowed_path(config, &raw, true)?;
            if !path.is_file() {
                return Err(ShellError::new("invalid-arguments", "That path is not a file."));
            }
            Ok(format!("Read {}", path.display()))
        }
        "file.write" => {
            let raw = required_string(args, "path", "File path", 4096)?;
            let content = args
                .get("content")
                .and_then(Value::as_str)
                .ok_or_else(|| ShellError::new("invalid-arguments", "File content is required."))?;
            if content.len() > MAX_FILE_BYTES {
                return Err(ShellError::new(
                    "file-too-large",
                    format!("File content must be at most {} KB.", MAX_FILE_BYTES / 1024),
                ));
            }
            let mode = match args.get("mode").and_then(Value::as_str).unwrap_or("overwrite") {
                "overwrite" => "overwrite",
                "append" => "append",
                other => {
                    return Err(ShellError::new(
                        "invalid-arguments",
                        format!("Unknown write mode '{other}'. Use overwrite or append."),
                    ))
                }
            };
            let path = resolve_allowed_path(config, &raw, false)?;
            let existing = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
            let verb = if mode == "append" { "Append" } else { "Write" };
            let tail = if mode == "overwrite" && existing > 0 {
                format!(" (replaces {existing} bytes)")
            } else {
                String::new()
            };
            Ok(format!("{verb} {} bytes to {}{tail}", content.len(), path.display()))
        }
        "clipboard.read" => Ok("Read the clipboard".to_owned()),
        "clipboard.write" => {
            let text = args
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| ShellError::new("invalid-arguments", "Clipboard text is required."))?;
            if text.chars().count() > MAX_CLIPBOARD_CHARS {
                return Err(ShellError::new(
                    "invalid-arguments",
                    format!("Clipboard text must be at most {MAX_CLIPBOARD_CHARS} characters."),
                ));
            }
            Ok(format!(
                "Put {} characters on the clipboard: \"{}\"",
                text.chars().count(),
                preview_text(text, 100)
            ))
        }
        "reminder.add" => {
            let title = required_string(args, "title", "Reminder title", 120)?;
            let due = args
                .get("dueAtMs")
                .and_then(Value::as_u64)
                .ok_or_else(|| ShellError::new("invalid-arguments", "Reminder due time is required."))?;
            if due == 0 {
                return Err(ShellError::new("invalid-arguments", "Reminder due time must be after 1970."));
            }
            Ok(format!("Add reminder \"{}\" (due at {due})", preview_text(&title, 100)))
        }
        "ui.open" => {
            let target = required_string(args, "target", "Target", 2048)?;
            let resolved = validate_ui_open(config, &target)?;
            Ok(format!("Open {resolved} in the default app"))
        }
        "ui.type" => {
            let text = required_string(args, "text", "Text to type", MAX_TEXT_CHARS)?;
            Ok(format!("Type \"{}\" into the focused window", preview_text(&text, 100)))
        }
        "ui.send" => {
            let text = required_string(args, "text", "Message text", MAX_TEXT_CHARS)?;
            Ok(format!(
                "Type \"{}\" and press Enter to send",
                preview_text(&text, 100)
            ))
        }
        "ui.post" => {
            let text = required_string(args, "text", "Post text", MAX_TEXT_CHARS)?;
            Ok(format!(
                "Type \"{}\" and press Enter to post",
                preview_text(&text, 100)
            ))
        }
        "ui.buy" => {
            let text = required_string(args, "text", "Confirmation text", MAX_TEXT_CHARS)?;
            Ok(format!(
                "Type \"{}\" and press Enter to confirm the purchase",
                preview_text(&text, 100)
            ))
        }
        "ui.delete" => {
            let text = optional_string(args, "text", "Text to type", MAX_TEXT_CHARS)?;
            if text.is_empty() {
                Ok("Press Delete in the focused window".to_owned())
            } else {
                Ok(format!(
                    "Type \"{}\" and press Delete",
                    preview_text(&text, 100)
                ))
            }
        }
        other => Err(ShellError::new(
            "tool-denied",
            format!("Tool '{other}' is not on the allowlist."),
        )),
    }
}

pub trait SystemRunner: Send + Sync {
    fn open_target(&self, target: &str) -> Result<(), String>;
    fn send_input(&self, text: Option<&str>, key: Option<&str>) -> Result<(), String>;
    fn clipboard_read(&self) -> Result<String, String>;
    fn clipboard_write(&self, text: &str) -> Result<(), String>;
}

pub struct SystemDriver;

fn missing_tool(name: &str, hint: &str) -> String {
    format!("{name} is not available on this computer. {hint}")
}

#[cfg(target_os = "windows")]
fn run_quiet_env(program: &str, args: &[&str], envs: &[(&str, &str)]) -> Result<String, std::io::Error> {
    let mut command = Command::new(program);
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output()?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            if message.is_empty() {
                format!("{program} exited with {}", output.status)
            } else {
                message
            },
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn run_quiet(program: &str, args: &[&str], stdin_text: Option<&str>) -> Result<String, std::io::Error> {
    let mut command = Command::new(program);
    command.args(args);
    if stdin_text.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    if let Some(text) = stdin_text {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            if message.is_empty() {
                format!("{program} exited with {}", output.status)
            } else {
                message
            },
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn linux_clipboard_read() -> Result<String, String> {
    match run_quiet("wl-paste", &["--no-newline"], None) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match run_quiet("xclip", &["-selection", "clipboard", "-o"], None) {
                Ok(text) => Ok(text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(missing_tool(
                    "Clipboard access",
                    "Install wl-clipboard or xclip.",
                )),
                Err(error) => Err(error.to_string()),
            }
        }
        Err(error) => Err(error.to_string()),
    }
}

fn linux_clipboard_write(text: &str) -> Result<(), String> {
    match run_quiet("wl-copy", &[], Some(text)) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match run_quiet("xclip", &["-selection", "clipboard"], Some(text)) {
                Ok(_) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(missing_tool(
                    "Clipboard access",
                    "Install wl-clipboard or xclip.",
                )),
                Err(error) => Err(error.to_string()),
            }
        }
        Err(error) => Err(error.to_string()),
    }
}

impl SystemRunner for SystemDriver {
    fn open_target(&self, target: &str) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        let child = Command::new("xdg-open").arg(target).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        #[cfg(target_os = "macos")]
        let child = Command::new("open").arg(target).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        #[cfg(target_os = "windows")]
        let child = Command::new("cmd")
            .args(["/C", "start", "", target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(missing_tool(
                "Opening a link",
                "Install xdg-open on Linux.",
            )),
            Err(error) => Err(error.to_string()),
        }
    }

    fn send_input(&self, text: Option<&str>, key: Option<&str>) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            if let Some(value) = text.filter(|value| !value.is_empty()) {
                run_quiet(
                    "xdotool",
                    &["type", "--clearmodifiers", "--delay", "8", "--", value],
                    None,
                )
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        missing_tool("UI automation", "Install xdotool on Linux.")
                    } else {
                        error.to_string()
                    }
                })?;
            }
            if let Some(name) = key {
                run_quiet("xdotool", &["key", "--clearmodifiers", name], None).map_err(|error| {
                    if error.kind() == std::io::ErrorKind::NotFound {
                        missing_tool("UI automation", "Install xdotool on Linux.")
                    } else {
                        error.to_string()
                    }
                })?;
            }
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(value) = text.filter(|value| !value.is_empty()) {
                run_quiet(
                    "osascript",
                    &[
                        "-e",
                        "on run argv",
                        "-e",
                        "tell application \"System Events\" to keystroke (item 1 of argv)",
                        "-e",
                        "end run",
                        value,
                    ],
                    None,
                )
                .map_err(|error| error.to_string())?;
            }
            if let Some(name) = key {
                let code = match name {
                    "Return" => "36",
                    "Delete" => "51",
                    _ => "36",
                };
                run_quiet(
                    "osascript",
                    &[
                        "-e",
                        format!("tell application \"System Events\" to key code {code}").as_str(),
                    ],
                    None,
                )
                .map_err(|error| error.to_string())?;
            }
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            if let Some(value) = text.filter(|value| !value.is_empty()) {
                run_quiet_env(
                    "powershell",
                    &[
                        "-NoProfile",
                        "-Command",
                        "$ws = New-Object -ComObject WScript.Shell; $ws.SendKeys($env:ULTRON_TEXT)",
                    ],
                    &[("ULTRON_TEXT", value)],
                )
                .map_err(|error| error.to_string())?;
            }
            if let Some(name) = key {
                let keys = match name {
                    "Return" => "{ENTER}",
                    "Delete" => "{DELETE}",
                    _ => "{ENTER}",
                };
                run_quiet_env(
                    "powershell",
                    &[
                        "-NoProfile",
                        "-Command",
                        "$ws = New-Object -ComObject WScript.Shell; $ws.SendKeys($env:ULTRON_KEYS)",
                    ],
                    &[("ULTRON_KEYS", keys)],
                )
                .map_err(|error| error.to_string())?;
            }
            Ok(())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = (text, key);
            Err("UI automation is not supported on this platform.".to_owned())
        }
    }

    fn clipboard_read(&self) -> Result<String, String> {
        #[cfg(target_os = "linux")]
        {
            linux_clipboard_read()
        }
        #[cfg(target_os = "macos")]
        {
            run_quiet("pbpaste", &[], None).map_err(|error| error.to_string())
        }
        #[cfg(target_os = "windows")]
        {
            run_quiet("powershell", &["-NoProfile", "-Command", "Get-Clipboard -Raw"], None)
                .map_err(|error| error.to_string())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Err("Clipboard access is not supported on this platform.".to_owned())
        }
    }

    fn clipboard_write(&self, text: &str) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            linux_clipboard_write(text)
        }
        #[cfg(target_os = "macos")]
        {
            run_quiet("pbcopy", &[], Some(text)).map(|_| ()).map_err(|error| error.to_string())
        }
        #[cfg(target_os = "windows")]
        {
            run_quiet_env(
                "powershell",
                &["-NoProfile", "-Command", "Set-Clipboard -Value $env:ULTRON_TEXT"],
                &[("ULTRON_TEXT", text)],
            )
            .map(|_| ())
            .map_err(|error| error.to_string())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = text;
            Err("Clipboard access is not supported on this platform.".to_owned())
        }
    }
}

pub struct RunContext<'a> {
    pub data_dir: &'a Path,
    pub config: &'a GuardConfig,
    pub runner: &'a dyn SystemRunner,
    pub now_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StepOutcome {
    Done {
        summary: String,
        detail: Option<String>,
        changes: Vec<ChangeRecord>,
        reminders: Vec<Reminder>,
    },
    Cancelled {
        reason: u8,
    },
    Failed {
        code: String,
        message: String,
    },
}

fn fail(error: ShellError) -> StepOutcome {
    StepOutcome::Failed {
        code: error.code,
        message: error.message,
    }
}

fn trim_detail(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT_CHARS {
        text.to_owned()
    } else {
        let mut cut: String = text.chars().take(MAX_TEXT_CHARS).collect();
        cut.push_str("\n… (truncated)");
        cut
    }
}

pub fn line_diff(before: &str, after: &str) -> String {
    if before == after {
        return "No content change.".to_owned();
    }
    let before_lines: Vec<&str> = before.lines().collect();
    let after_lines: Vec<&str> = after.lines().collect();
    let mut prefix = 0;
    while prefix < before_lines.len()
        && prefix < after_lines.len()
        && before_lines[prefix] == after_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < before_lines.len().saturating_sub(prefix)
        && suffix < after_lines.len().saturating_sub(prefix)
        && before_lines[before_lines.len() - 1 - suffix] == after_lines[after_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let removed = &before_lines[prefix..before_lines.len().saturating_sub(suffix)];
    let added = &after_lines[prefix..after_lines.len().saturating_sub(suffix)];
    let mut out = String::new();
    out.push_str(&format!("@@ line {} @@\n", prefix + 1));
    for line in removed {
        out.push_str(&format!("- {line}\n"));
    }
    for line in added {
        out.push_str(&format!("+ {line}\n"));
    }
    if out.chars().count() > MAX_TEXT_CHARS {
        let mut cut: String = out.chars().take(MAX_TEXT_CHARS).collect();
        cut.push_str("\n… (diff truncated)");
        cut
    } else {
        out.trim_end().to_owned()
    }
}

fn search_files(
    root: &Path,
    dir: &Path,
    query_lower: &str,
    hits: &mut Vec<String>,
    files_seen: &mut usize,
    files_with_hits: &mut usize,
    cancel: &dyn Fn() -> u8,
    depth: usize,
) -> Result<Option<u8>, ShellError> {
    if hits.len() >= MAX_SEARCH_HITS || depth > 5 || *files_seen > 800 {
        return Ok(None);
    }
    let cancel_value = cancel();
    if cancel_value != CANCEL_NONE {
        return Ok(Some(cancel_value));
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|error| ShellError::new("search-failed", format!("Could not read {}: {error}", dir.display())))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if hits.len() >= MAX_SEARCH_HITS || *files_seen > 800 {
            break;
        }
        let cancel_value = cancel();
        if cancel_value != CANCEL_NONE {
            return Ok(Some(cancel_value));
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if let Some(reason) = search_files(
                root,
                &path,
                query_lower,
                hits,
                files_seen,
                files_with_hits,
                cancel,
                depth + 1,
            )? {
                return Ok(Some(reason));
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !SEARCH_EXTENSIONS.contains(&extension.as_str()) {
            continue;
        }
        if entry.metadata().map(|meta| meta.len() > MAX_FILE_BYTES as u64).unwrap_or(true) {
            continue;
        }
        *files_seen += 1;
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let relative = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        let mut matched_here = false;
        for (index, line) in content.lines().enumerate() {
            if line.to_lowercase().contains(query_lower) {
                matched_here = true;
                let excerpt: String = line.trim().chars().take(160).collect();
                hits.push(format!("{relative}:{}: {excerpt}", index + 1));
                if hits.len() >= MAX_SEARCH_HITS {
                    break;
                }
            }
        }
        if matched_here {
            *files_with_hits += 1;
        }
    }
    Ok(None)
}

fn execute_search(
    ctx: &RunContext,
    args: &Value,
    cancel: &dyn Fn() -> u8,
) -> StepOutcome {
    let query = match required_string(args, "query", "Search query", 200) {
        Ok(query) => query,
        Err(error) => return fail(error),
    };
    let root_raw = match optional_string(args, "root", "Folder", 4096) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let root = if root_raw.is_empty() {
        match allowed_roots(ctx.config) {
            Ok(roots) => roots[0].clone(),
            Err(error) => return fail(error),
        }
    } else {
        match resolve_allowed_path(ctx.config, &root_raw, true) {
            Ok(path) if path.is_dir() => path,
            Ok(_) => return fail(ShellError::new("invalid-arguments", "Search root must be a folder.")),
            Err(error) => return fail(error),
        }
    };
    let mut hits = Vec::new();
    let mut files_seen = 0usize;
    let mut files_with_hits = 0usize;
    match search_files(
        &root,
        &root,
        &query.to_lowercase(),
        &mut hits,
        &mut files_seen,
        &mut files_with_hits,
        cancel,
        0,
    ) {
        Ok(Some(reason)) => StepOutcome::Cancelled { reason },
        Ok(None) => StepOutcome::Done {
            summary: format!(
                "Found {} matches in {} files ({} files searched)",
                hits.len(),
                files_with_hits,
                files_seen
            ),
            detail: if hits.is_empty() {
                None
            } else {
                Some(hits.join("\n"))
            },
            changes: Vec::new(),
            reminders: Vec::new(),
        },
        Err(error) => fail(error),
    }
}

fn execute_file_read(ctx: &RunContext, args: &Value) -> StepOutcome {
    let raw = match required_string(args, "path", "File path", 4096) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let path = match resolve_allowed_path(ctx.config, &raw, true) {
        Ok(path) => path,
        Err(error) => return fail(error),
    };
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) => return fail(ShellError::new("file-read-failed", error.to_string())),
    };
    if !metadata.is_file() {
        return fail(ShellError::new("invalid-arguments", "That path is not a file."));
    }
    if metadata.len() > MAX_FILE_BYTES as u64 {
        return fail(ShellError::new("file-too-large", "That file is larger than 200 KB."));
    }
    let content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) => return fail(ShellError::new("file-read-failed", format!("Could not read {}: {error}", path.display()))),
    };
    StepOutcome::Done {
        summary: format!("Read {} bytes from {}", content.len(), path.display()),
        detail: Some(trim_detail(&content)),
        changes: Vec::new(),
        reminders: Vec::new(),
    }
}

fn execute_file_write(ctx: &RunContext, args: &Value) -> StepOutcome {
    let raw = match required_string(args, "path", "File path", 4096) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let content = match args.get("content").and_then(Value::as_str) {
        Some(content) => content,
        None => return fail(ShellError::new("invalid-arguments", "File content is required.")),
    };
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("overwrite");
    if mode != "overwrite" && mode != "append" {
        return fail(ShellError::new("invalid-arguments", "Write mode must be overwrite or append."));
    }
    let path = match resolve_allowed_path(ctx.config, &raw, false) {
        Ok(path) => path,
        Err(error) => return fail(error),
    };
    let existed = path.exists();
    let before = if existed {
        match fs::metadata(&path) {
            Ok(meta) if meta.len() > MAX_FILE_BYTES as u64 => {
                return fail(ShellError::new("file-too-large", "That file is larger than 200 KB."))
            }
            Ok(_) => match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    return fail(ShellError::new(
                        "file-read-failed",
                        format!("Could not read {}: {error}", path.display()),
                    ))
                }
            },
            Err(error) => return fail(ShellError::new("file-read-failed", error.to_string())),
        }
    } else {
        String::new()
    };
    let after = if mode == "append" {
        let mut combined = before.clone();
        combined.push_str(content);
        combined
    } else {
        content.to_owned()
    };
    if after.len() > MAX_FILE_BYTES {
        return fail(ShellError::new(
            "file-too-large",
            format!("The resulting file would exceed {} KB.", MAX_FILE_BYTES / 1024),
        ));
    }
    if existed && before == after {
        let change = ChangeRecord {
            kind: "file".into(),
            summary: format!("{} is already up to date", path.display()),
            path: Some(path.to_string_lossy().into_owned()),
            before_bytes: Some(before.len() as u64),
            after_bytes: Some(after.len() as u64),
            diff: Some("No content change.".into()),
            detail: None,
        };
        return StepOutcome::Done {
            summary: format!("No change needed — {} already matches", path.display()),
            detail: None,
            changes: vec![change],
            reminders: Vec::new(),
        };
    }
    if let Some(parent) = path.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            return fail(ShellError::new(
                "file-write-failed",
                format!("Could not create {}: {error}", parent.display()),
            ));
        }
    }
    if let Err(error) = fs::write(&path, after.as_bytes()) {
        return fail(ShellError::new(
            "file-write-failed",
            format!("Could not write {}: {error}", path.display()),
        ));
    }
    let diff = line_diff(&before, &after);
    let change = ChangeRecord {
        kind: "file".into(),
        summary: format!(
            "{} {} bytes to {} ({} → {} bytes)",
            if existed { "Updated" } else { "Created" },
            after.len().saturating_sub(before.len().min(after.len())),
            path.display(),
            before.len(),
            after.len()
        ),
        path: Some(path.to_string_lossy().into_owned()),
        before_bytes: Some(before.len() as u64),
        after_bytes: Some(after.len() as u64),
        diff: Some(diff.clone()),
        detail: None,
    };
    let summary = if mode == "append" {
        format!("Appended {} bytes to {}", content.len(), path.display())
    } else if existed {
        format!("Wrote {} bytes to {}", after.len(), path.display())
    } else {
        format!("Created {} with {} bytes", path.display(), after.len())
    };
    StepOutcome::Done {
        summary,
        detail: Some(diff),
        changes: vec![change],
        reminders: Vec::new(),
    }
}

fn execute_ui(
    ctx: &RunContext,
    tool: &str,
    args: &Value,
    cancel: &dyn Fn() -> u8,
) -> StepOutcome {
    if cancel() != CANCEL_NONE {
        return StepOutcome::Cancelled { reason: cancel() };
    }
    let target_or_text = match describe_step(ctx.config, tool, args) {
        Ok(_) => (),
        Err(error) => return fail(error),
    };
    let _ = target_or_text;
    match tool {
        "ui.open" => {
            let target = match required_string(args, "target", "Target", 2048) {
                Ok(value) => value,
                Err(error) => return fail(error),
            };
            let resolved = match validate_ui_open(ctx.config, &target) {
                Ok(value) => value,
                Err(error) => return fail(error),
            };
            if let Err(message) = ctx.runner.open_target(&resolved) {
                return fail(ShellError::new("pilot-unavailable", message));
            }
            let change = ChangeRecord {
                kind: "ui".into(),
                summary: format!("Opened {resolved}"),
                path: None,
                before_bytes: None,
                after_bytes: None,
                diff: None,
                detail: Some(resolved.clone()),
            };
            StepOutcome::Done {
                summary: format!("Opened {resolved}"),
                detail: None,
                changes: vec![change],
                reminders: Vec::new(),
            }
        }
        "ui.type" | "ui.send" | "ui.post" | "ui.buy" | "ui.delete" => {
            let text = if tool == "ui.delete" {
                match optional_string(args, "text", "Text to type", MAX_TEXT_CHARS) {
                    Ok(value) => value,
                    Err(error) => return fail(error),
                }
            } else {
                match required_string(args, "text", "Text to type", MAX_TEXT_CHARS) {
                    Ok(value) => value,
                    Err(error) => return fail(error),
                }
            };
            let key = match tool {
                "ui.send" | "ui.post" | "ui.buy" => Some("Return"),
                "ui.delete" => Some("Delete"),
                _ => None,
            };
            if cancel() != CANCEL_NONE {
                return StepOutcome::Cancelled { reason: cancel() };
            }
            if let Err(message) = ctx.runner.send_input(
                if text.is_empty() { None } else { Some(text.as_str()) },
                key,
            ) {
                return fail(ShellError::new("pilot-unavailable", message));
            }
            let action = match tool {
                "ui.send" => "Typed text and pressed Enter to send",
                "ui.post" => "Typed text and pressed Enter to post",
                "ui.buy" => "Typed confirmation text and pressed Enter",
                "ui.delete" => "Pressed Delete in the focused window",
                _ => "Typed text into the focused window",
            };
            let change = ChangeRecord {
                kind: "ui".into(),
                summary: action.to_owned(),
                path: None,
                before_bytes: None,
                after_bytes: None,
                diff: None,
                detail: if text.is_empty() { None } else { Some(trim_detail(&text)) },
            };
            StepOutcome::Done {
                summary: action.to_owned(),
                detail: if text.is_empty() { None } else { Some(trim_detail(&text)) },
                changes: vec![change],
                reminders: Vec::new(),
            }
        }
        other => fail(ShellError::new("tool-denied", format!("Unknown UI tool '{other}'."))),
    }
}

pub fn execute_tool(step: &StepView, ctx: &RunContext, cancel: &dyn Fn() -> u8) -> StepOutcome {
    let before = cancel();
    if before != CANCEL_NONE {
        return StepOutcome::Cancelled { reason: before };
    }
    let args = &step.arguments;
    match step.tool.as_str() {
        "file.search" => execute_search(ctx, args, cancel),
        "file.read" => execute_file_read(ctx, args),
        "file.write" => execute_file_write(ctx, args),
        "clipboard.read" => {
            if cancel() != CANCEL_NONE {
                return StepOutcome::Cancelled { reason: cancel() };
            }
            match ctx.runner.clipboard_read() {
                Ok(text) => StepOutcome::Done {
                    summary: format!("Read {} characters from the clipboard", text.chars().count()),
                    detail: Some(trim_detail(&text)),
                    changes: Vec::new(),
                    reminders: Vec::new(),
                },
                Err(message) => fail(ShellError::new("clipboard-unavailable", message)),
            }
        }
        "clipboard.write" => {
            let text = match args.get("text").and_then(Value::as_str) {
                Some(text) => text,
                None => return fail(ShellError::new("invalid-arguments", "Clipboard text is required.")),
            };
            if text.chars().count() > MAX_CLIPBOARD_CHARS {
                return fail(ShellError::new("invalid-arguments", "Clipboard text is too long."));
            }
            if cancel() != CANCEL_NONE {
                return StepOutcome::Cancelled { reason: cancel() };
            }
            if let Err(message) = ctx.runner.clipboard_write(text) {
                return fail(ShellError::new("clipboard-unavailable", message));
            }
            let change = ChangeRecord {
                kind: "clipboard".into(),
                summary: format!("Clipboard set to {} characters", text.chars().count()),
                path: None,
                before_bytes: None,
                after_bytes: None,
                diff: None,
                detail: Some(trim_detail(text)),
            };
            StepOutcome::Done {
                summary: format!("Copied {} characters to the clipboard", text.chars().count()),
                detail: Some(trim_detail(text)),
                changes: vec![change],
                reminders: Vec::new(),
            }
        }
        "reminder.add" => {
            let title = match required_string(args, "title", "Reminder title", 120) {
                Ok(value) => value,
                Err(error) => return fail(error),
            };
            let due = match args.get("dueAtMs").and_then(Value::as_u64) {
                Some(due) if due > 0 => due,
                _ => return fail(ShellError::new("invalid-arguments", "Reminder due time is required.")),
            };
            match add_reminder(ctx.data_dir, &title, due, ctx.now_ms) {
                Ok(reminder) => {
                    let change = ChangeRecord {
                        kind: "reminder".into(),
                        summary: format!("Added reminder \"{}\"", reminder.title),
                        path: None,
                        before_bytes: None,
                        after_bytes: None,
                        diff: None,
                        detail: Some(format!("Due at {} ms · id {}", reminder.due_at_ms, reminder.id)),
                    };
                    StepOutcome::Done {
                        summary: format!("Reminder \"{}\" scheduled", reminder.title),
                        detail: None,
                        changes: vec![change],
                        reminders: vec![reminder],
                    }
                }
                Err(error) => fail(error),
            }
        }
        tool if tool.starts_with("ui.") => execute_ui(ctx, tool, args, cancel),
        other => fail(ShellError::new(
            "tool-denied",
            format!("Tool '{other}' is not on the allowlist."),
        )),
    }
}

fn approval_error_text(error: &ApprovalError) -> String {
    match error {
        ApprovalError::Expired => "The approval expired.".into(),
        ApprovalError::UnknownTicket => "The approval ticket is unknown.".into(),
        ApprovalError::AlreadyUsed => "The approval was already used.".into(),
        ApprovalError::CallMismatch => "The action changed after it was previewed.".into(),
    }
}

fn approval_error(error: ApprovalError) -> ShellError {
    match error {
        ApprovalError::Expired | ApprovalError::UnknownTicket => ShellError::new(
            "approval-expired",
            "That approval expired. Preview the action again.",
        ),
        ApprovalError::AlreadyUsed => {
            ShellError::new("approval-used", "That approval was already used.")
        }
        ApprovalError::CallMismatch => ShellError::new(
            "approval-mismatch",
            "The action changed after it was previewed.",
        ),
    }
}

pub fn preview_run(
    runtime: &GuardRuntime,
    data_dir: &Path,
    title: Option<String>,
    source: Option<String>,
    steps: Vec<RoutineStep>,
    now_ms: u64,
) -> Result<ActionRun, ShellError> {
    if steps.is_empty() {
        return Err(ShellError::new("empty-plan", "Add at least one step to preview."));
    }
    if steps.len() > MAX_STEPS {
        return Err(ShellError::new(
            "too-many-steps",
            format!("An action can have at most {MAX_STEPS} steps."),
        ));
    }
    let config = load_config(data_dir)?;
    let title = title
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Guarded action".to_owned());
    if title.chars().count() > 120 {
        return Err(ShellError::new("invalid-arguments", "Title must be at most 120 characters."));
    }
    let source = match source.as_deref() {
        Some("routine") => "routine",
        _ => "pilot",
    };
    let catalog = registry();
    let mut ledger = runtime
        .approvals
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The approval ledger is unavailable."))?;
    let mut views = Vec::with_capacity(steps.len());
    for (index, step) in steps.into_iter().enumerate() {
        let tool = step.tool.trim().to_owned();
        let call_id = format!("step-{}", index + 1);
        let Some(spec) = catalog.get(&tool) else {
            return Err(ShellError::new(
                "tool-denied",
                format!("Tool '{tool}' is not on the allowlist."),
            ));
        };
        let preview = describe_step(&config, &tool, &step.arguments)
            .map_err(|error| ShellError::new(error.code.as_str(), format!("Step {}: {}", index + 1, error.message)))?;
        let call = ToolCall {
            id: call_id.clone(),
            tool: tool.clone(),
            arguments: step.arguments.clone(),
        };
        let (decision, ticket) = ledger
            .request(&call, now_ms)
            .map_err(|error| ShellError::new("approval-failed", approval_error_text(&error)))?;
        let (approval_decision, required) = match decision {
            crate::approval::PolicyDecision::AutoApproved => ("auto".to_owned(), false),
            crate::approval::PolicyDecision::NeedsApproval => ("pending".to_owned(), true),
            crate::approval::PolicyDecision::Denied { reason } => {
                return Err(ShellError::new("tool-denied", reason))
            }
        };
        views.push(StepView {
            id: call_id,
            tool,
            arguments: step.arguments,
            risk: spec.risk,
            requires_approval: required,
            preview,
            approval: StepApproval {
                required,
                decision: approval_decision,
                ticket,
            },
            status: StepStatus::Pending,
            summary: None,
            detail: None,
            error: None,
            changes: Vec::new(),
        });
    }
    drop(ledger);
    let run = ActionRun {
        id: next_id("run"),
        title,
        source: source.to_owned(),
        status: RunStatus::Preview,
        created_at_ms: now_ms,
        started_at_ms: None,
        finished_at_ms: None,
        note: None,
        steps: views,
    };
    let mut runs = runtime
        .runs
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The action list is unavailable."))?;
    runs.insert(run.id.clone(), run.clone());
    Ok(run)
}

pub fn emit_guard<R: Runtime>(app: &AppHandle<R>, event: GuardEvent) {
    if let Err(error) = app.emit("guard-event", event) {
        eprintln!("Ultron: could not emit guard event ({error})");
    }
}

fn update_run<R: Runtime>(app: &AppHandle<R>, run: &ActionRun) {
    let state = app.state::<AppState>();
    if let Ok(mut runs) = state.guard.runs.lock() {
        runs.insert(run.id.clone(), run.clone());
    }
    emit_guard(app, GuardEvent::RunUpdated { run: run.clone() });
}

pub fn decide_run<R: Runtime>(
    app: &AppHandle<R>,
    run_id: &str,
    approve: bool,
    now_ms: u64,
) -> Result<ActionRun, ShellError> {
    let state = app.state::<AppState>();
    let data_dir = state.data_dir(app)?;
    let mut run = {
        let runs = state
            .guard
            .runs
            .lock()
            .map_err(|_| ShellError::new("guard-locked", "The action list is unavailable."))?;
        runs.get(run_id)
            .cloned()
            .ok_or_else(|| ShellError::new("run-not-found", "That action preview no longer exists."))?
    };
    if run.status != RunStatus::Preview {
        return Err(ShellError::new(
            "run-not-preview",
            "That action has already been decided.",
        ));
    }
    if !approve {
        run.status = RunStatus::Cancelled;
        run.finished_at_ms = Some(now_ms);
        run.note = Some("Declined before running.".into());
        for step in run.steps.iter_mut() {
            if step.status == StepStatus::Pending {
                step.status = StepStatus::Skipped;
            }
            if step.approval.decision == "pending" {
                step.approval.decision = "denied".into();
            }
        }
        {
            let mut runs = state
                .guard
                .runs
                .lock()
                .map_err(|_| ShellError::new("guard-locked", "The action list is unavailable."))?;
            runs.insert(run.id.clone(), run.clone());
        }
        emit_guard(app, GuardEvent::RunUpdated { run: run.clone() });
        let entry = ActivityEntry {
            id: next_id("act"),
            run_id: run.id.clone(),
            step_id: "plan".into(),
            at_ms: now_ms,
            tool: "plan".into(),
            summary: format!("Declined \"{}\"", run.title),
            outcome: "denied".into(),
            detail: None,
            changes: Vec::new(),
        };
        record_activity(app, &data_dir, entry);
        let _ = persist_run(&data_dir, &run);
        return Ok(run);
    }

    let mut failure: Option<ShellError> = None;
    {
        let mut ledger = state
            .guard
            .approvals
            .lock()
            .map_err(|_| ShellError::new("guard-locked", "The approval ledger is unavailable."))?;
        for step in run.steps.iter_mut() {
            if step.approval.decision != "pending" {
                continue;
            }
            let Some(ticket) = step.approval.ticket.clone() else {
                step.error = Some("Missing approval ticket.".into());
                failure = Some(ShellError::new("approval-mismatch", "Missing approval ticket."));
                break;
            };
            let call = ToolCall {
                id: step.id.clone(),
                tool: step.tool.clone(),
                arguments: step.arguments.clone(),
            };
            match ledger.decide(&call, &ticket, true, now_ms) {
                Ok(ApprovalOutcome::Approved) => {
                    step.approval.decision = "approved".into();
                }
                Ok(ApprovalOutcome::Denied) => {
                    step.approval.decision = "denied".into();
                    step.error = Some("Approval was denied.".into());
                    failure = Some(ShellError::new("approval-denied", "Approval was denied."));
                    break;
                }
                Err(error) => {
                    let mapped = approval_error(error);
                    step.approval.decision = "denied".into();
                    step.error = Some(mapped.message.clone());
                    failure = Some(mapped);
                    break;
                }
            }
        }
    }
    if let Some(error) = failure {
        run.status = RunStatus::Failed;
        run.finished_at_ms = Some(now_ms);
        run.note = Some(error.message.clone());
        for step in run.steps.iter_mut() {
            if step.status == StepStatus::Pending {
                step.status = StepStatus::Skipped;
            }
        }
        {
            let mut runs = state
                .guard
                .runs
                .lock()
                .map_err(|_| ShellError::new("guard-locked", "The action list is unavailable."))?;
            runs.insert(run.id.clone(), run.clone());
        }
        emit_guard(app, GuardEvent::RunUpdated { run: run.clone() });
        let _ = persist_run(&data_dir, &run);
        return Err(error);
    }

    let receiver = state.guard.actions.register(run_id)?;
    run.status = RunStatus::Running;
    run.started_at_ms = Some(now_ms);
    run.note = None;
    {
        let mut runs = state
            .guard
            .runs
            .lock()
            .map_err(|_| ShellError::new("guard-locked", "The action list is unavailable."))?;
        runs.insert(run.id.clone(), run.clone());
    }
    emit_guard(app, GuardEvent::RunUpdated { run: run.clone() });
    let config = load_config(&data_dir)?;
    let app_for_task = app.clone();
    let run_for_task = run.clone();
    tauri::async_runtime::spawn(async move {
        run_plan(app_for_task, run_for_task, data_dir, config, receiver).await;
    });
    Ok(run)
}

fn record_activity<R: Runtime>(app: &AppHandle<R>, data_dir: &Path, entry: ActivityEntry) {
    if let Err(error) = append_activity(data_dir, entry.clone()) {
        eprintln!("Ultron: could not save the activity log ({})", error.message);
    }
    emit_guard(app, GuardEvent::Activity { entry });
}

async fn run_plan<R: Runtime>(
    app: AppHandle<R>,
    mut run: ActionRun,
    data_dir: PathBuf,
    config: GuardConfig,
    receiver: watch::Receiver<u8>,
) {
    let total = run.steps.len();
    let mut final_status = RunStatus::Completed;
    for index in 0..total {
        let cancel_value = *receiver.borrow();
        if cancel_value != CANCEL_NONE {
            for step in run.steps.iter_mut().skip(index) {
                if matches!(step.status, StepStatus::Pending | StepStatus::Running) {
                    step.status = StepStatus::Cancelled;
                }
            }
            final_status = if cancel_value == CANCEL_EMERGENCY {
                RunStatus::EmergencyStopped
            } else {
                RunStatus::Cancelled
            };
            run.note = Some(if cancel_value == CANCEL_EMERGENCY {
                "Stopped by emergency stop.".into()
            } else {
                "Cancelled before the next step.".into()
            });
            break;
        }
        {
            let step = &mut run.steps[index];
            step.status = StepStatus::Running;
            step.error = None;
        }
        update_run(&app, &run);
        let step_clone = run.steps[index].clone();
        let data_dir_clone = data_dir.clone();
        let config_clone = config.clone();
        let rx_clone = receiver.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let driver = SystemDriver;
            let ctx = RunContext {
                data_dir: &data_dir_clone,
                config: &config_clone,
                runner: &driver,
                now_ms: now_ms(),
            };
            execute_tool(&step_clone, &ctx, &|| *rx_clone.borrow())
        })
        .await;
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => StepOutcome::Failed {
                code: "step-crashed".into(),
                message: format!("The step could not finish: {error}"),
            },
        };
        let at = now_ms();
        let step_id = run.steps[index].id.clone();
        let tool = run.steps[index].tool.clone();
        match outcome {
            StepOutcome::Done {
                summary,
                detail,
                changes,
                reminders,
            } => {
                {
                    let step = &mut run.steps[index];
                    step.status = StepStatus::Done;
                    step.summary = Some(summary.clone());
                    step.detail = detail.clone();
                    step.changes = changes.clone();
                }
                update_run(&app, &run);
                let entry = ActivityEntry {
                    id: next_id("act"),
                    run_id: run.id.clone(),
                    step_id,
                    at_ms: at,
                    tool,
                    summary: summary.clone(),
                    outcome: "done".into(),
                    detail,
                    changes,
                };
                record_activity(&app, &data_dir, entry);
                for reminder in reminders {
                    emit_guard(&app, GuardEvent::ReminderAdded { reminder });
                }
            }
            StepOutcome::Failed { code, message } => {
                {
                    let step = &mut run.steps[index];
                    step.status = StepStatus::Failed;
                    step.error = Some(message.clone());
                    step.detail = Some(format!("{code}: {message}"));
                }
                final_status = RunStatus::Failed;
                run.note = Some(message.clone());
                update_run(&app, &run);
                let entry = ActivityEntry {
                    id: next_id("act"),
                    run_id: run.id.clone(),
                    step_id,
                    at_ms: at,
                    tool,
                    summary: message.clone(),
                    outcome: "failed".into(),
                    detail: Some(format!("{code}: {message}")),
                    changes: Vec::new(),
                };
                record_activity(&app, &data_dir, entry);
                break;
            }
            StepOutcome::Cancelled { reason } => {
                {
                    let step = &mut run.steps[index];
                    step.status = StepStatus::Cancelled;
                }
                for step in run.steps.iter_mut().skip(index + 1) {
                    step.status = StepStatus::Cancelled;
                }
                final_status = if reason == CANCEL_EMERGENCY {
                    RunStatus::EmergencyStopped
                } else {
                    RunStatus::Cancelled
                };
                run.note = Some(if reason == CANCEL_EMERGENCY {
                    "Stopped by emergency stop.".into()
                } else {
                    "Cancelled during the step.".into()
                });
                update_run(&app, &run);
                let entry = ActivityEntry {
                    id: next_id("act"),
                    run_id: run.id.clone(),
                    step_id,
                    at_ms: at,
                    tool,
                    summary: "Cancelled".into(),
                    outcome: "cancelled".into(),
                    detail: None,
                    changes: Vec::new(),
                };
                record_activity(&app, &data_dir, entry);
                break;
            }
        }
    }
    run.status = final_status;
    run.finished_at_ms = Some(now_ms());
    if run.status == RunStatus::Failed {
        for step in run.steps.iter_mut() {
            if step.status == StepStatus::Pending {
                step.status = StepStatus::Skipped;
            }
        }
    }
    update_run(&app, &run);
    {
        let state = app.state::<AppState>();
        state.guard.actions.finish(&run.id);
    }
    if let Err(error) = persist_run(&data_dir, &run) {
        eprintln!("Ultron: could not save the action run ({})", error.message);
    }
}

pub fn cancel_run<R: Runtime>(app: &AppHandle<R>, run_id: &str) -> Result<bool, ShellError> {
    let state = app.state::<AppState>();
    if state.guard.actions.cancel(run_id) {
        return Ok(true);
    }
    let mut runs = state
        .guard
        .runs
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The action list is unavailable."))?;
    let Some(run) = runs.get_mut(run_id) else {
        return Ok(false);
    };
    if run.status != RunStatus::Preview {
        return Ok(false);
    }
    run.status = RunStatus::Cancelled;
    run.finished_at_ms = Some(now_ms());
    run.note = Some("Preview cancelled.".into());
    for step in run.steps.iter_mut() {
        if step.status == StepStatus::Pending {
            step.status = StepStatus::Skipped;
        }
        if step.approval.decision == "pending" {
            step.approval.decision = "denied".into();
        }
    }
    let snapshot = run.clone();
    drop(runs);
    emit_guard(app, GuardEvent::RunUpdated { run: snapshot });
    Ok(true)
}

pub fn emergency_stop<R: Runtime>(app: &AppHandle<R>) -> usize {
    let state = app.state::<AppState>();
    state.guard.actions.emergency()
}

fn read_activity(data_dir: &Path) -> Result<Vec<ActivityEntry>, ShellError> {
    read_json(&store_path(data_dir, "activity.json"))
}

fn append_activity(data_dir: &Path, entry: ActivityEntry) -> Result<(), ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let path = store_path(data_dir, "activity.json");
    let mut entries: Vec<ActivityEntry> = read_json(&path)?;
    entries.push(entry);
    if entries.len() > MAX_ACTIVITY {
        let excess = entries.len() - MAX_ACTIVITY;
        entries.drain(0..excess);
    }
    write_json(&path, &entries)
}

pub fn load_activity(data_dir: &Path) -> Result<Vec<ActivityEntry>, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut entries = read_activity(data_dir)?;
    entries.reverse();
    Ok(entries)
}

fn read_runs(data_dir: &Path) -> Result<Vec<ActionRun>, ShellError> {
    read_json(&store_path(data_dir, "runs.json"))
}

pub fn load_runs(data_dir: &Path) -> Result<Vec<ActionRun>, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    read_runs(data_dir)
}

fn persist_run(data_dir: &Path, run: &ActionRun) -> Result<(), ShellError> {
    if run.status == RunStatus::Preview {
        return Ok(());
    }
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let path = store_path(data_dir, "runs.json");
    let mut runs: Vec<ActionRun> = read_json(&path)?;
    if let Some(existing) = runs.iter_mut().find(|existing| existing.id == run.id) {
        *existing = run.clone();
    } else {
        runs.push(run.clone());
    }
    runs.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms).then_with(|| b.id.cmp(&a.id)));
    runs.truncate(MAX_RUNS);
    write_json(&path, &runs)
}

pub fn snapshot(
    data_dir: &Path,
    runtime: &GuardRuntime,
) -> Result<GuardSnapshot, ShellError> {
    let config = load_config(data_dir)?;
    let mut runs = load_runs(data_dir)?;
    if let Ok(memory) = runtime.runs.lock() {
        for run in memory.values() {
            if let Some(existing) = runs.iter_mut().find(|existing| existing.id == run.id) {
                *existing = run.clone();
            } else {
                runs.push(run.clone());
            }
        }
    }
    runs.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms).then_with(|| b.id.cmp(&a.id)));
    runs.truncate(MAX_RUNS);
    Ok(GuardSnapshot {
        config,
        workspace_root: default_workspace(data_dir).to_string_lossy().into_owned(),
        tools: tool_catalog(),
        runs,
        activity: load_activity(data_dir)?,
        reminders: list_reminders(data_dir)?,
        routines: list_routines(data_dir)?,
    })
}

fn read_reminders(data_dir: &Path) -> Result<Vec<Reminder>, ShellError> {
    read_json(&store_path(data_dir, "reminders.json"))
}

fn write_reminders(data_dir: &Path, reminders: &[Reminder]) -> Result<(), ShellError> {
    write_json(&store_path(data_dir, "reminders.json"), &reminders)
}

pub fn list_reminders(data_dir: &Path) -> Result<Vec<Reminder>, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut reminders = read_reminders(data_dir)?;
    reminders.sort_by(|a, b| {
        a.done
            .cmp(&b.done)
            .then_with(|| a.due_at_ms.cmp(&b.due_at_ms))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(reminders)
}

pub fn add_reminder(
    data_dir: &Path,
    title: &str,
    due_at_ms: u64,
    now_ms: u64,
) -> Result<Reminder, ShellError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(ShellError::new(
            "reminder-invalid",
            "Reminder titles must be 1–120 characters.",
        ));
    }
    if due_at_ms == 0 {
        return Err(ShellError::new("reminder-invalid", "Reminder due time is invalid."));
    }
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut reminders = read_reminders(data_dir)?;
    if reminders.len() >= MAX_REMINDERS {
        return Err(ShellError::new(
            "reminder-limit",
            format!("You can keep up to {MAX_REMINDERS} reminders."),
        ));
    }
    let reminder = Reminder {
        id: next_id("rem"),
        title: title.to_owned(),
        due_at_ms,
        created_at_ms: now_ms,
        done: false,
        notified: false,
        completed_at_ms: None,
    };
    reminders.push(reminder.clone());
    write_reminders(data_dir, &reminders)?;
    Ok(reminder)
}

pub fn complete_reminder(data_dir: &Path, id: &str, now_ms: u64) -> Result<Reminder, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut reminders = read_reminders(data_dir)?;
    let Some(reminder) = reminders.iter_mut().find(|reminder| reminder.id == id) else {
        return Err(ShellError::new("reminder-not-found", "That reminder no longer exists."));
    };
    reminder.done = true;
    reminder.completed_at_ms = Some(now_ms);
    let result = reminder.clone();
    write_reminders(data_dir, &reminders)?;
    Ok(result)
}

pub fn delete_reminder(data_dir: &Path, id: &str) -> Result<bool, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut reminders = read_reminders(data_dir)?;
    let before = reminders.len();
    reminders.retain(|reminder| reminder.id != id);
    if reminders.len() == before {
        return Ok(false);
    }
    write_reminders(data_dir, &reminders)?;
    Ok(true)
}

pub fn due_reminders(data_dir: &Path, now_ms: u64) -> Result<Vec<Reminder>, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut reminders = read_reminders(data_dir)?;
    let mut due = Vec::new();
    for reminder in reminders.iter_mut() {
        if !reminder.done && !reminder.notified && reminder.due_at_ms <= now_ms {
            reminder.notified = true;
            due.push(reminder.clone());
        }
    }
    if !due.is_empty() {
        write_reminders(data_dir, &reminders)?;
    }
    Ok(due)
}

fn read_routines(data_dir: &Path) -> Result<Vec<Routine>, ShellError> {
    read_json(&store_path(data_dir, "routines.json"))
}

pub fn list_routines(data_dir: &Path) -> Result<Vec<Routine>, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut routines = read_routines(data_dir)?;
    routines.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms).then_with(|| a.id.cmp(&b.id)));
    Ok(routines)
}

pub fn save_routine(
    data_dir: &Path,
    id: Option<String>,
    name: String,
    steps: Vec<RoutineStep>,
    now_ms: u64,
) -> Result<Routine, ShellError> {
    let name = name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ShellError::new(
            "routine-invalid",
            "Routine names must be 1–80 characters.",
        ));
    }
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(ShellError::new(
            "routine-invalid",
            format!("A routine needs 1–{MAX_STEPS} steps."),
        ));
    }
    let config = load_config(data_dir)?;
    for (index, step) in steps.iter().enumerate() {
        let tool = step.tool.trim();
        if registry().get(tool).is_none() {
            return Err(ShellError::new(
                "tool-denied",
                format!("Step {}: Tool '{tool}' is not on the allowlist.", index + 1),
            ));
        }
        describe_step(&config, tool, &step.arguments).map_err(|error| {
            ShellError::new(
                "routine-invalid",
                format!("Step {}: {}", index + 1, error.message),
            )
        })?;
    }
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut routines = read_routines(data_dir)?;
    if let Some(existing_id) = id {
        let Some(routine) = routines.iter_mut().find(|routine| routine.id == existing_id) else {
            return Err(ShellError::new("routine-not-found", "That routine no longer exists."));
        };
        routine.name = name;
        routine.steps = steps;
        routine.updated_at_ms = now_ms;
        let result = routine.clone();
        write_json(&store_path(data_dir, "routines.json"), &routines)?;
        return Ok(result);
    }
    if routines.len() >= MAX_ROUTINES {
        return Err(ShellError::new(
            "routine-limit",
            format!("You can keep up to {MAX_ROUTINES} routines."),
        ));
    }
    let routine = Routine {
        id: next_id("routine"),
        name,
        steps,
        created_at_ms: now_ms,
        updated_at_ms: now_ms,
    };
    routines.push(routine.clone());
    write_json(&store_path(data_dir, "routines.json"), &routines)?;
    Ok(routine)
}

pub fn delete_routine(data_dir: &Path, id: &str) -> Result<bool, ShellError> {
    let _guard = store_lock()
        .lock()
        .map_err(|_| ShellError::new("guard-locked", "The guard store is unavailable."))?;
    let mut routines = read_routines(data_dir)?;
    let before = routines.len();
    routines.retain(|routine| routine.id != id);
    if routines.len() == before {
        return Ok(false);
    }
    write_json(&store_path(data_dir, "routines.json"), &routines)?;
    Ok(true)
}

pub fn spawn_reminder_watcher<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let data_dir = {
                let state = app.state::<AppState>();
                state.data_dir(&app).ok()
            };
            let Some(data_dir) = data_dir else {
                continue;
            };
            if let Ok(due) = due_reminders(&data_dir, now_ms()) {
                for reminder in due {
                    emit_guard(&app, GuardEvent::ReminderDue { reminder });
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ultron-guard-{name}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[derive(Default)]
    struct FakeRunner {
        opened: Mutex<Vec<String>>,
        typed: Mutex<Vec<(Option<String>, Option<String>)>>,
        clipboard: Mutex<String>,
        fail: bool,
    }

    impl SystemRunner for FakeRunner {
        fn open_target(&self, target: &str) -> Result<(), String> {
            if self.fail {
                return Err("UI automation needs xdotool".into());
            }
            self.opened.lock().unwrap().push(target.to_owned());
            Ok(())
        }
        fn send_input(&self, text: Option<&str>, key: Option<&str>) -> Result<(), String> {
            if self.fail {
                return Err("UI automation needs xdotool".into());
            }
            self.typed
                .lock()
                .unwrap()
                .push((text.map(str::to_owned), key.map(str::to_owned)));
            Ok(())
        }
        fn clipboard_read(&self) -> Result<String, String> {
            Ok(self.clipboard.lock().unwrap().clone())
        }
        fn clipboard_write(&self, text: &str) -> Result<(), String> {
            *self.clipboard.lock().unwrap() = text.to_owned();
            Ok(())
        }
    }

    fn step(tool: &str, arguments: Value) -> StepView {
        let risk = registry().get(tool).map(|spec| spec.risk).unwrap_or(ToolRisk::ReadOnly);
        StepView {
            id: "step-1".into(),
            tool: tool.into(),
            arguments,
            risk,
            requires_approval: risk.requires_approval(),
            preview: String::new(),
            approval: StepApproval {
                required: risk.requires_approval(),
                decision: "pending".into(),
                ticket: None,
            },
            status: StepStatus::Pending,
            summary: None,
            detail: None,
            error: None,
            changes: Vec::new(),
        }
    }

    #[test]
    fn preview_auto_approves_reads_and_requires_tickets_for_writes() {
        let dir = temp_dir("preview");
        let config = load_config(&dir).unwrap();
        let workspace = default_workspace(&dir);
        fs::write(workspace.join("note.md"), "hello").unwrap();
        let runtime = GuardRuntime::new();
        let run = preview_run(
            &runtime,
            &dir,
            Some("Demo".into()),
            None,
            vec![
                RoutineStep {
                    tool: "file.read".into(),
                    arguments: json!({ "path": "note.md" }),
                },
                RoutineStep {
                    tool: "file.write".into(),
                    arguments: json!({ "path": "note.md", "content": "new" }),
                },
            ],
            1_000,
        )
        .unwrap();
        assert_eq!(run.status, RunStatus::Preview);
        assert_eq!(run.steps[0].approval.decision, "auto");
        assert!(!run.steps[0].requires_approval);
        assert_eq!(run.steps[1].approval.decision, "pending");
        assert!(run.steps[1].approval.ticket.is_some());
        assert_eq!(run.steps[1].risk, ToolRisk::LocalWrite);
        assert!(run.steps[1].preview.contains("note.md"));

        let outside = preview_run(
            &runtime,
            &dir,
            None,
            None,
            vec![RoutineStep {
                tool: "file.read".into(),
                arguments: json!({ "path": "../outside.txt" }),
            }],
            1_000,
        );
        assert_eq!(outside.unwrap_err().code, "path-not-allowed");

        let unknown = preview_run(
            &runtime,
            &dir,
            None,
            None,
            vec![RoutineStep {
                tool: "shell.exec".into(),
                arguments: json!({}),
            }],
            1_000,
        );
        assert_eq!(unknown.unwrap_err().code, "tool-denied");

        let ui_send = preview_run(
            &runtime,
            &dir,
            None,
            None,
            vec![RoutineStep {
                tool: "ui.send".into(),
                arguments: json!({ "text": "hello" }),
            }],
            1_000,
        )
        .unwrap();
        assert_eq!(ui_send.steps[0].risk, ToolRisk::ExternalSend);
        assert!(ui_send.steps[0].requires_approval);
        assert!(ui_send.steps[0].preview.contains("send"));
        let _ = config;
    }

    #[test]
    fn file_write_records_exact_changes_and_respects_allowlist() {
        let dir = temp_dir("write");
        let config = load_config(&dir).unwrap();
        let runner = FakeRunner::default();
        let ctx = RunContext {
            data_dir: &dir,
            config: &config,
            runner: &runner,
            now_ms: 5_000,
        };
        let create = execute_tool(
            &step(
                "file.write",
                json!({ "path": "notes/plan.md", "content": "line one\nline two\n" }),
            ),
            &ctx,
            &|| CANCEL_NONE,
        );
        let StepOutcome::Done { changes, .. } = create else {
            panic!("create should finish");
        };
        assert_eq!(changes[0].kind, "file");
        assert_eq!(changes[0].before_bytes, Some(0));
        assert_eq!(changes[0].after_bytes, Some(18));
        assert!(changes[0].diff.as_deref().unwrap().contains("+ line one"));
        let path = default_workspace(&dir).join("notes/plan.md");
        assert_eq!(fs::read_to_string(&path).unwrap(), "line one\nline two\n");

        let update = execute_tool(
            &step(
                "file.write",
                json!({ "path": "notes/plan.md", "content": "line one\nline three\n" }),
            ),
            &ctx,
            &|| CANCEL_NONE,
        );
        let StepOutcome::Done { changes, .. } = update else {
            panic!("update should finish");
        };
        let diff = changes[0].diff.as_deref().unwrap();
        assert!(diff.contains("- line two"));
        assert!(diff.contains("+ line three"));

        let append = execute_tool(
            &step(
                "file.write",
                json!({ "path": "notes/plan.md", "content": "line four\n", "mode": "append" }),
            ),
            &ctx,
            &|| CANCEL_NONE,
        );
        assert!(matches!(append, StepOutcome::Done { .. }));
        assert!(fs::read_to_string(&path).unwrap().contains("line four"));

        let blocked = execute_tool(
            &step("file.write", json!({ "path": "/tmp/ultron-blocked.txt", "content": "no" })),
            &ctx,
            &|| CANCEL_NONE,
        );
        assert!(matches!(blocked, StepOutcome::Failed { code, .. } if code == "path-not-allowed"));
    }

    #[test]
    fn search_reads_allowlisted_files_and_honours_cancellation() {
        let dir = temp_dir("search");
        let config = load_config(&dir).unwrap();
        let workspace = default_workspace(&dir);
        fs::create_dir_all(workspace.join("sub")).unwrap();
        fs::write(workspace.join("a.md"), "alpha\nneedle here\n").unwrap();
        fs::write(workspace.join("sub/b.txt"), "another needle\n").unwrap();
        fs::write(workspace.join("ignore.bin"), "needle").unwrap();
        let runner = FakeRunner::default();
        let ctx = RunContext {
            data_dir: &dir,
            config: &config,
            runner: &runner,
            now_ms: 5_000,
        };
        let outcome = execute_tool(
            &step("file.search", json!({ "query": "NEEDLE" })),
            &ctx,
            &|| CANCEL_NONE,
        );
        let StepOutcome::Done { summary, detail, .. } = outcome else {
            panic!("search should finish");
        };
        assert!(summary.contains("2 matches"));
        let detail = detail.unwrap();
        assert!(detail.contains("a.md:2: needle here"));
        assert!(detail.contains("sub/b.txt:1: another needle"));

        let cancelled = execute_tool(
            &step("file.search", json!({ "query": "needle" })),
            &ctx,
            &|| CANCEL_EMERGENCY,
        );
        assert_eq!(cancelled, StepOutcome::Cancelled { reason: CANCEL_EMERGENCY });

        let read = execute_tool(
            &step("file.read", json!({ "path": "a.md" })),
            &ctx,
            &|| CANCEL_NONE,
        );
        let StepOutcome::Done { detail, .. } = read else {
            panic!("read should finish");
        };
        assert!(detail.unwrap().contains("needle here"));
    }

    #[test]
    fn clipboard_reminders_and_ui_actions_are_recorded() {
        let dir = temp_dir("tools");
        let config = load_config(&dir).unwrap();
        let runner = FakeRunner::default();
        let ctx = RunContext {
            data_dir: &dir,
            config: &config,
            runner: &runner,
            now_ms: 9_000,
        };
        let write = execute_tool(
            &step("clipboard.write", json!({ "text": "copied text" })),
            &ctx,
            &|| CANCEL_NONE,
        );
        let StepOutcome::Done { changes, .. } = write else {
            panic!("clipboard write should finish");
        };
        assert_eq!(changes[0].kind, "clipboard");
        assert_eq!(changes[0].detail.as_deref(), Some("copied text"));
        let read = execute_tool(&step("clipboard.read", json!({})), &ctx, &|| CANCEL_NONE);
        assert!(matches!(read, StepOutcome::Done { detail: Some(text), .. } if text == "copied text"));

        let reminder = execute_tool(
            &step("reminder.add", json!({ "title": "Call back", "dueAtMs": 50_000 })),
            &ctx,
            &|| CANCEL_NONE,
        );
        let StepOutcome::Done { changes, reminders, .. } = reminder else {
            panic!("reminder should finish");
        };
        assert_eq!(reminders.len(), 1);
        assert_eq!(changes[0].kind, "reminder");
        assert_eq!(list_reminders(&dir).unwrap().len(), 1);

        let sent = execute_tool(
            &step("ui.send", json!({ "text": "hello there" })),
            &ctx,
            &|| CANCEL_NONE,
        );
        assert!(matches!(sent, StepOutcome::Done { .. }));
        let typed = runner.typed.lock().unwrap().clone();
        assert_eq!(typed[0].0.as_deref(), Some("hello there"));
        assert_eq!(typed[0].1.as_deref(), Some("Return"));
        assert_eq!(runner.clipboard.lock().unwrap().as_str(), "copied text");

        let failing = FakeRunner {
            fail: true,
            ..Default::default()
        };
        let fail_ctx = RunContext {
            data_dir: &dir,
            config: &config,
            runner: &failing,
            now_ms: 9_000,
        };
        let failed = execute_tool(
            &step("ui.buy", json!({ "text": "confirm" })),
            &fail_ctx,
            &|| CANCEL_NONE,
        );
        assert!(matches!(failed, StepOutcome::Failed { code, .. } if code == "pilot-unavailable"));
    }

    #[test]
    fn registry_cancels_one_action_or_all_actions() {
        let registry = ActionRegistry::default();
        let mut first = registry.register("run-1").unwrap();
        let mut second = registry.register("run-2").unwrap();
        assert!(registry.register("run-1").is_err());
        assert_eq!(registry.active_count(), 2);
        assert!(registry.cancel("run-1"));
        assert_eq!(*first.borrow_and_update(), CANCEL_USER);
        assert_eq!(registry.emergency(), 2);
        assert_eq!(*second.borrow_and_update(), CANCEL_EMERGENCY);
        registry.finish("run-1");
        registry.finish("run-2");
        assert_eq!(registry.active_count(), 0);
        assert!(!registry.cancel("run-1"));
    }

    #[test]
    fn reminders_fire_once_and_routines_validate_steps() {
        let dir = temp_dir("schedules");
        let reminder = add_reminder(&dir, "Water plants", 10_000, 1_000).unwrap();
        assert!(due_reminders(&dir, 9_999).unwrap().is_empty());
        let due = due_reminders(&dir, 10_000).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, reminder.id);
        assert!(due_reminders(&dir, 20_000).unwrap().is_empty());
        let done = complete_reminder(&dir, &reminder.id, 11_000).unwrap();
        assert!(done.done);
        assert!(delete_reminder(&dir, &reminder.id).unwrap());

        let steps = vec![RoutineStep {
            tool: "file.write".into(),
            arguments: json!({ "path": "daily.md", "content": "log" }),
        }];
        let saved = save_routine(&dir, None, "Daily note".into(), steps.clone(), 2_000).unwrap();
        assert_eq!(list_routines(&dir).unwrap().len(), 1);
        let updated = save_routine(&dir, Some(saved.id.clone()), "Daily log".into(), steps, 3_000).unwrap();
        assert_eq!(updated.name, "Daily log");
        let invalid = save_routine(
            &dir,
            None,
            "Bad".into(),
            vec![RoutineStep {
                tool: "file.write".into(),
                arguments: json!({ "path": "../escape.md", "content": "x" }),
            }],
            3_000,
        );
        assert_eq!(invalid.unwrap_err().code, "routine-invalid");
        assert!(delete_routine(&dir, &saved.id).unwrap());
        assert!(list_routines(&dir).unwrap().is_empty());
    }
}
