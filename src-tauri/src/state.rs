use std::{
    path::PathBuf,
    sync::Arc,
};

use tauri::{AppHandle, Manager, Runtime};

use crate::{
    chat::{build_client, ChatRegistry},
    guard::GuardRuntime,
    providers::{KeychainStore, SecretStore},
    shell::ShellError,
    update::UpdateRuntime,
};

pub struct AppState {
    pub data_dir: Option<PathBuf>,
    pub secrets: Arc<dyn SecretStore>,
    pub chats: ChatRegistry,
    pub guard: GuardRuntime,
    pub update: UpdateRuntime,
    pub client: reqwest::Client,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            data_dir: None,
            secrets: Arc::new(KeychainStore),
            chats: ChatRegistry::default(),
            guard: GuardRuntime::new(),
            update: UpdateRuntime::default(),
            client: build_client(),
        }
    }

    pub fn with_data_dir(data_dir: PathBuf, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            data_dir: Some(data_dir),
            secrets,
            chats: ChatRegistry::default(),
            guard: GuardRuntime::new(),
            update: UpdateRuntime::default(),
            client: build_client(),
        }
    }

    pub fn data_dir<R: Runtime>(&self, app: &AppHandle<R>) -> Result<PathBuf, ShellError> {
        if let Some(path) = &self.data_dir {
            return Ok(path.clone());
        }
        app.path().app_data_dir().map_err(|error| {
            ShellError::new(
                "app-data-dir",
                format!("Ultron could not resolve its data folder: {error}"),
            )
        })
    }

    pub fn settings_path<R: Runtime>(&self, app: &AppHandle<R>) -> Result<PathBuf, ShellError> {
        Ok(self.data_dir(app)?.join("providers.json"))
    }

    pub fn conversations_path<R: Runtime>(&self, app: &AppHandle<R>) -> Result<PathBuf, ShellError> {
        Ok(self.data_dir(app)?.join("conversations.json"))
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
