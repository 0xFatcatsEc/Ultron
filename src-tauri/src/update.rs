use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_updater::{Error as UpdaterError, UpdaterExt};

use crate::{shell::ShellError, state::AppState};

#[derive(Default)]
pub struct UpdateRuntime {
    pub installing: AtomicBool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub available: bool,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub date_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "phase", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum UpdateEvent {
    Downloading { downloaded: u64, total: Option<u64> },
    Installed { version: String },
    Failed { message: String },
}

fn map_check_error(error: UpdaterError) -> ShellError {
    match error {
        UpdaterError::EmptyEndpoints => ShellError::new(
            "update-not-configured",
            "This build has no update channel configured. Release builds point at a signed manifest.",
        ),
        other => ShellError::new(
            "update-check-failed",
            format!("Ultron could not check for updates: {other}"),
        ),
    }
}

fn current_version<R: Runtime>(app: &AppHandle<R>) -> String {
    app.package_info().version.to_string()
}

fn no_update<R: Runtime>(app: &AppHandle<R>) -> UpdateInfo {
    UpdateInfo {
        available: false,
        current_version: current_version(app),
        version: None,
        notes: None,
        date_ms: None,
    }
}

pub async fn check<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateInfo, ShellError> {
    let updater = app.updater().map_err(map_check_error)?;
    match updater.check().await {
        Ok(Some(update)) => Ok(UpdateInfo {
            available: true,
            current_version: update.current_version.clone(),
            version: Some(update.version.clone()),
            notes: update.body.clone(),
            date_ms: update.date.map(|date| date.unix_timestamp() * 1000),
        }),
        Ok(None) => Ok(no_update(app)),
        Err(error) => Err(map_check_error(error)),
    }
}

pub async fn install<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateInfo, ShellError> {
    let runtime = &app.state::<AppState>().update;
    if runtime.installing.swap(true, Ordering::SeqCst) {
        return Err(ShellError::new(
            "update-busy",
            "An update is already downloading.",
        ));
    }
    let result = install_inner(app).await;
    runtime.installing.store(false, Ordering::SeqCst);
    result
}

async fn install_inner<R: Runtime>(app: &AppHandle<R>) -> Result<UpdateInfo, ShellError> {
    let updater = app.updater().map_err(map_check_error)?;
    let update = match updater.check().await {
        Ok(Some(update)) => update,
        Ok(None) => return Ok(no_update(app)),
        Err(error) => return Err(map_check_error(error)),
    };
    let version = update.version.clone();
    let progress_app = app.clone();
    let result = update
        .download_and_install(
            move |downloaded, total| {
                let _ = progress_app.emit(
                    "update-event",
                    UpdateEvent::Downloading {
                        downloaded: downloaded as u64,
                        total,
                    },
                );
            },
            || {},
        )
        .await;
    match result {
        Ok(()) => {
            let _ = app.emit(
                "update-event",
                UpdateEvent::Installed {
                    version: version.clone(),
                },
            );
            Ok(UpdateInfo {
                available: false,
                current_version: current_version(app),
                version: Some(version),
                notes: None,
                date_ms: None,
            })
        }
        Err(error) => {
            let message = format!("The update could not be installed: {error}");
            let _ = app.emit(
                "update-event",
                UpdateEvent::Failed {
                    message: message.clone(),
                },
            );
            Err(ShellError::new(
                "update-install-failed",
                format!("{message}. The current version is unchanged."),
            ))
        }
    }
}

pub fn restart<R: Runtime>(app: &AppHandle<R>) -> ! {
    app.restart()
}
