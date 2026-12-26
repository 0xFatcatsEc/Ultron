use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        OnceLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::shell::ShellError;

pub const MAX_MESSAGE_CHARS: usize = 500;
pub const MAX_STACK_CHARS: usize = 4000;
pub const MAX_STORED_CRASHES: usize = 20;

static PANIC_STATE: OnceLock<PanicState> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct PanicState {
    data_dir: PathBuf,
    enabled: AtomicBool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Preference {
    crash_reports: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CrashSummary {
    pub id: String,
    pub report_kind: String,
    pub message: String,
    pub at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct CrashRecord {
    id: String,
    report_kind: String,
    message: String,
    stack: String,
    at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PrivacySettings {
    pub crash_reports: bool,
    pub crash_count: usize,
    pub data_dir: String,
    pub crashes: Vec<CrashSummary>,
}

fn preference_path(data_dir: &Path) -> PathBuf {
    data_dir.join("privacy.json")
}

fn crashes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("crashes")
}

pub fn load_enabled(data_dir: &Path) -> bool {
    let Ok(text) = fs::read_to_string(preference_path(data_dir)) else {
        return false;
    };
    serde_json::from_str::<Preference>(&text)
        .map(|preference| preference.crash_reports)
        .unwrap_or(false)
}

pub fn set_enabled(data_dir: &Path, enabled: bool) -> Result<(), ShellError> {
    fs::create_dir_all(data_dir).map_err(|error| {
        ShellError::new(
            "privacy-save-failed",
            format!("Ultron could not save the privacy setting: {error}"),
        )
    })?;
    let text = serde_json::to_string_pretty(&Preference {
        crash_reports: enabled,
    })
    .map_err(|error| ShellError::new("privacy-save-failed", error.to_string()))?;
    fs::write(preference_path(data_dir), text).map_err(|error| {
        ShellError::new(
            "privacy-save-failed",
            format!("Ultron could not save the privacy setting: {error}"),
        )
    })?;
    if let Some(state) = PANIC_STATE.get() {
        if state.data_dir == data_dir {
            state.enabled.store(enabled, Ordering::SeqCst);
        }
    }
    Ok(())
}

fn sanitize(text: &str, max_chars: usize) -> String {
    text.trim()
        .chars()
        .take(max_chars)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn read_record(path: &Path) -> Option<CrashRecord> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<CrashRecord>(&text).ok()
}

fn prune(data_dir: &Path) {
    let Ok(entries) = fs::read_dir(crashes_dir(data_dir)) else {
        return;
    };
    let mut records: Vec<(u64, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("json"))
        .filter_map(|entry| {
            let path = entry.path();
            let record = read_record(&path)?;
            Some((record.at_ms, path))
        })
        .collect();
    if records.len() <= MAX_STORED_CRASHES {
        return;
    }
    records.sort_by(|left, right| right.0.cmp(&left.0));
    for (_, path) in records.into_iter().skip(MAX_STORED_CRASHES) {
        let _ = fs::remove_file(path);
    }
}

pub fn report(
    data_dir: &Path,
    report_kind: &str,
    message: &str,
    stack: &str,
) -> Result<Option<CrashSummary>, ShellError> {
    if !load_enabled(data_dir) {
        return Ok(None);
    }
    let message = sanitize(message, MAX_MESSAGE_CHARS);
    if message.is_empty() {
        return Ok(None);
    }
    let kind = sanitize(report_kind, 40);
    let report_kind = if kind.is_empty() {
        "error".to_owned()
    } else {
        kind
    };
    let stack = sanitize(stack, MAX_STACK_CHARS);
    let dir = crashes_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|error| {
        ShellError::new(
            "crash-save-failed",
            format!("Ultron could not save the crash report: {error}"),
        )
    })?;
    let at_ms = now_ms();
    let sequence = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let id = format!("{at_ms}-{sequence}");
    let record = CrashRecord {
        id: id.clone(),
        report_kind: report_kind.clone(),
        message: message.clone(),
        stack,
        at_ms,
    };
    let text = serde_json::to_string_pretty(&record)
        .map_err(|error| ShellError::new("crash-save-failed", error.to_string()))?;
    fs::write(dir.join(format!("{id}.json")), text).map_err(|error| {
        ShellError::new(
            "crash-save-failed",
            format!("Ultron could not save the crash report: {error}"),
        )
    })?;
    prune(data_dir);
    Ok(Some(CrashSummary {
        id,
        report_kind,
        message,
        at_ms,
    }))
}

pub fn list(data_dir: &Path) -> Vec<CrashSummary> {
    let Ok(entries) = fs::read_dir(crashes_dir(data_dir)) else {
        return Vec::new();
    };
    let mut summaries: Vec<CrashSummary> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("json"))
        .filter_map(|entry| read_record(&entry.path()))
        .map(|record| CrashSummary {
            id: record.id,
            report_kind: record.report_kind,
            message: record.message,
            at_ms: record.at_ms,
        })
        .collect();
    summaries.sort_by(|left, right| right.at_ms.cmp(&left.at_ms));
    summaries
}

pub fn clear(data_dir: &Path) -> Result<usize, ShellError> {
    let dir = crashes_dir(data_dir);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(0);
    };
    let mut removed = 0;
    for entry in entries.filter_map(|entry| entry.ok()) {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("json")
            && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn settings(data_dir: &Path) -> PrivacySettings {
    let crashes = list(data_dir);
    PrivacySettings {
        crash_reports: load_enabled(data_dir),
        crash_count: crashes.len(),
        data_dir: data_dir.display().to_string(),
        crashes,
    }
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    if let Some(message) = info.payload().downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = info.payload().downcast_ref::<String>() {
        message.clone()
    } else {
        "Ultron panicked".to_owned()
    }
}

pub fn install_panic_hook(data_dir: PathBuf) {
    let enabled = load_enabled(&data_dir);
    let state = PANIC_STATE.get_or_init(|| PanicState {
        data_dir: data_dir.clone(),
        enabled: AtomicBool::new(enabled),
    });
    state.enabled.store(enabled, Ordering::SeqCst);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(state) = PANIC_STATE.get() {
            if state.enabled.load(Ordering::SeqCst) {
                let message = panic_message(info);
                let location = info
                    .location()
                    .map(|location| {
                        format!(
                            "{}:{}:{}",
                            location.file(),
                            location.line(),
                            location.column()
                        )
                    })
                    .unwrap_or_default();
                let _ = report(&state.data_dir, "panic", &message, &location);
            }
        }
        previous(info);
    }));
}
