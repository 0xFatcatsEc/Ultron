use std::{
    collections::HashMap,
    path::Path,
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use crate::{
    shell::ShellError,
    store::{read_json, write_json},
};

pub const KEYCHAIN_SERVICE: &str = "ai.ultron.desktop.providers";
pub const MAX_PROVIDERS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    Ollama,
    OpenAiCompatible,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettings {
    pub providers: Vec<ProviderConfig>,
    pub active_provider_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProviderInput {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedProvider {
    pub config: ProviderConfig,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredProvider {
    id: String,
    name: String,
    kind: ProviderKind,
    base_url: String,
    model: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSettings {
    #[serde(default)]
    providers: Vec<StoredProvider>,
    #[serde(default)]
    active_provider_id: Option<String>,
}

pub trait SecretStore: Send + Sync {
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

pub struct KeychainStore;

impl SecretStore for KeychainStore {
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account).map_err(|error| error.to_string())?;
        entry.set_password(secret).map_err(|error| error.to_string())
    }

    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account).map_err(|error| error.to_string())?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, account).map_err(|error| error.to_string())?;
        match entry.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<String, String>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.lock().map(|entries| entries.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl SecretStore for MemorySecretStore {
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        self.entries
            .lock()
            .map_err(|_| "secret store lock poisoned".to_owned())?
            .insert(account.to_owned(), secret.to_owned());
        Ok(())
    }

    fn get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self
            .entries
            .lock()
            .map_err(|_| "secret store lock poisoned".to_owned())?
            .get(account)
            .cloned())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        self.entries
            .lock()
            .map_err(|_| "secret store lock poisoned".to_owned())?
            .remove(account);
        Ok(())
    }
}

fn invalid_provider(message: impl Into<String>) -> ShellError {
    ShellError::new("invalid-provider", message)
}

pub fn validate_provider_id(id: &str) -> Result<(), ShellError> {
    let trimmed = id.trim();
    let valid = !trimmed.is_empty()
        && trimmed.len() <= 48
        && trimmed
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_');
    if !valid || trimmed != id {
        return Err(invalid_provider(
            "Provider id must be 1–48 letters, digits, dashes or underscores.",
        ));
    }
    Ok(())
}

fn clean_field(raw: &str, max_chars: usize, label: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(char::is_control)
    {
        return Err(invalid_provider(format!(
            "{label} must be 1–{max_chars} characters without control characters."
        )));
    }
    Ok(trimmed.to_owned())
}

pub fn normalize_base_url(raw: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 300 {
        return Err(invalid_provider("Base URL must be 1–300 characters."));
    }
    if trimmed.chars().any(char::is_whitespace) || trimmed.chars().any(char::is_control) {
        return Err(invalid_provider("Base URL cannot contain spaces or control characters."));
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| invalid_provider("Base URL is not a valid address."))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(invalid_provider("Base URL must start with http:// or https://."));
    }
    if parsed.host_str().is_none() {
        return Err(invalid_provider("Base URL needs a host name."));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(invalid_provider(
            "Keep credentials out of the base URL and use the API key field instead.",
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(invalid_provider(
            "Base URL cannot include a query string or fragment.",
        ));
    }
    let normalized = parsed.to_string();
    Ok(normalized.trim_end_matches('/').to_owned())
}

pub fn load_settings(path: &Path, secrets: &dyn SecretStore) -> Result<ProviderSettings, ShellError> {
    let stored: StoredSettings = read_json(path)?.unwrap_or_default();
    let providers = stored
        .providers
        .into_iter()
        .map(|provider| {
            let has_key = if provider.kind == ProviderKind::OpenAiCompatible {
                matches!(secrets.get(&provider.id), Ok(Some(_)))
            } else {
                false
            };
            ProviderConfig {
                id: provider.id,
                name: provider.name,
                kind: provider.kind,
                base_url: provider.base_url,
                model: provider.model,
                has_key,
            }
        })
        .collect();
    Ok(ProviderSettings {
        providers,
        active_provider_id: stored.active_provider_id,
    })
}

pub fn save_provider(
    path: &Path,
    secrets: &dyn SecretStore,
    input: SaveProviderInput,
) -> Result<ProviderSettings, ShellError> {
    validate_provider_id(&input.id)?;
    let name = clean_field(&input.name, 64, "Provider name")?;
    let model = clean_field(&input.model, 128, "Model name")?;
    let base_url = normalize_base_url(&input.base_url)?;

    let mut stored: StoredSettings = read_json(path)?.unwrap_or_default();
    if let Some(api_key) = input.api_key.as_deref() {
        let key = api_key.trim();
        if key.is_empty() {
            return Err(ShellError::new(
                "invalid-api-key",
                "API key cannot be empty. Leave it blank to keep the stored key.",
            ));
        }
        if key.len() > 512 || key.chars().any(|character| character.is_whitespace() || character.is_control()) {
            return Err(ShellError::new(
                "invalid-api-key",
                "API key must be 1–512 characters without spaces.",
            ));
        }
        secrets.set(&input.id, key).map_err(|error| {
            ShellError::new(
                "keychain-unavailable",
                format!("Ultron could not save the API key in the OS keychain: {error}"),
            )
        })?;
    }

    let next = StoredProvider {
        id: input.id.clone(),
        name,
        kind: input.kind,
        base_url,
        model,
    };
    if let Some(existing) = stored.providers.iter_mut().find(|provider| provider.id == input.id) {
        *existing = next;
    } else {
        if stored.providers.len() >= MAX_PROVIDERS {
            return Err(invalid_provider(format!(
                "Ultron stores up to {MAX_PROVIDERS} providers."
            )));
        }
        stored.providers.push(next);
    }
    let active_is_valid = stored
        .active_provider_id
        .as_deref()
        .is_some_and(|active| stored.providers.iter().any(|provider| provider.id == active));
    if !active_is_valid {
        stored.active_provider_id = Some(input.id);
    }
    write_json(path, &stored)?;
    load_settings(path, secrets)
}

pub fn set_active_provider(
    path: &Path,
    secrets: &dyn SecretStore,
    id: &str,
) -> Result<ProviderSettings, ShellError> {
    validate_provider_id(id)?;
    let mut stored: StoredSettings = read_json(path)?.unwrap_or_default();
    if !stored.providers.iter().any(|provider| provider.id == id) {
        return Err(ShellError::new(
            "provider-not-found",
            "That provider is no longer configured.",
        ));
    }
    stored.active_provider_id = Some(id.to_owned());
    write_json(path, &stored)?;
    load_settings(path, secrets)
}

pub fn delete_provider(
    path: &Path,
    secrets: &dyn SecretStore,
    id: &str,
) -> Result<ProviderSettings, ShellError> {
    validate_provider_id(id)?;
    let mut stored: StoredSettings = read_json(path)?.unwrap_or_default();
    let before = stored.providers.len();
    stored.providers.retain(|provider| provider.id != id);
    if stored.providers.len() == before {
        return Err(ShellError::new(
            "provider-not-found",
            "That provider is no longer configured.",
        ));
    }
    if stored.active_provider_id.as_deref() == Some(id) {
        stored.active_provider_id = stored.providers.first().map(|provider| provider.id.clone());
    }
    write_json(path, &stored)?;
    let _ = secrets.delete(id);
    load_settings(path, secrets)
}

pub fn resolve_provider(
    path: &Path,
    secrets: &dyn SecretStore,
    requested_id: Option<&str>,
) -> Result<ResolvedProvider, ShellError> {
    let stored: StoredSettings = read_json(path)?.unwrap_or_default();
    let selected = requested_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| stored.active_provider_id.clone())
        .ok_or_else(|| {
            ShellError::new(
                "no-provider",
                "No model provider is configured. Open Providers and add Ollama or an OpenAI-compatible endpoint.",
            )
        })?;
    validate_provider_id(&selected)?;
    let provider = stored
        .providers
        .iter()
        .find(|provider| provider.id == selected)
        .cloned()
        .ok_or_else(|| {
            ShellError::new(
                "provider-not-found",
                "The selected provider is no longer configured.",
            )
        })?;
    let api_key = match provider.kind {
        ProviderKind::Ollama => None,
        ProviderKind::OpenAiCompatible => secrets.get(&provider.id).ok().flatten(),
    };
    Ok(ResolvedProvider {
        config: ProviderConfig {
            id: provider.id,
            name: provider.name,
            kind: provider.kind,
            base_url: provider.base_url,
            model: provider.model,
            has_key: api_key.is_some(),
        },
        api_key,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    fn temp_settings_path(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "ultron-providers-{tag}-{}-{nanos}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir.join("providers.json")
    }

    fn input(id: &str, kind: ProviderKind, api_key: Option<&str>) -> SaveProviderInput {
        SaveProviderInput {
            id: id.to_owned(),
            name: format!("Provider {id}"),
            kind,
            base_url: "http://127.0.0.1:11434/".to_owned(),
            model: "llama3.2".to_owned(),
            api_key: api_key.map(str::to_owned),
        }
    }

    #[test]
    fn normalizes_and_rejects_base_urls() {
        assert_eq!(
            normalize_base_url("  http://127.0.0.1:11434/ ").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            normalize_base_url("https://api.openai.com/v1/").unwrap(),
            "https://api.openai.com/v1"
        );
        assert!(normalize_base_url("ftp://example.com").is_err());
        assert!(normalize_base_url("http://user:pass@example.com").is_err());
        assert!(normalize_base_url("https://example.com/v1?key=1").is_err());
        assert!(normalize_base_url("http://example.com/#frag").is_err());
        assert!(normalize_base_url("not a url").is_err());
        assert!(normalize_base_url("").is_err());
    }

    #[test]
    fn saves_provider_with_key_in_secret_store_not_on_disk() {
        let path = temp_settings_path("save");
        let secrets = MemorySecretStore::new();
        let settings = save_provider(
            &path,
            &secrets,
            input("hosted", ProviderKind::OpenAiCompatible, Some("sk-secret")),
        )
        .unwrap();
        assert_eq!(settings.providers.len(), 1);
        assert!(settings.providers[0].has_key);
        assert_eq!(settings.active_provider_id.as_deref(), Some("hosted"));
        assert_eq!(secrets.get("hosted").unwrap().as_deref(), Some("sk-secret"));
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("sk-secret"));
        assert!(!raw.contains("api_key"));
        assert!(!raw.contains("apiKey"));
    }

    #[test]
    fn updating_without_key_keeps_existing_key() {
        let path = temp_settings_path("update");
        let secrets = MemorySecretStore::new();
        save_provider(
            &path,
            &secrets,
            input("hosted", ProviderKind::OpenAiCompatible, Some("sk-one")),
        )
        .unwrap();
        let mut update = input("hosted", ProviderKind::OpenAiCompatible, None);
        update.model = "gpt-next".to_owned();
        let settings = save_provider(&path, &secrets, update).unwrap();
        assert_eq!(settings.providers[0].model, "gpt-next");
        assert!(settings.providers[0].has_key);
        assert_eq!(secrets.get("hosted").unwrap().as_deref(), Some("sk-one"));
    }

    #[test]
    fn rejects_blank_or_spaced_api_keys() {
        let path = temp_settings_path("badkey");
        let secrets = MemorySecretStore::new();
        let blank = save_provider(
            &path,
            &secrets,
            input("hosted", ProviderKind::OpenAiCompatible, Some("   ")),
        )
        .unwrap_err();
        assert_eq!(blank.code, "invalid-api-key");
        let spaced = save_provider(
            &path,
            &secrets,
            input("hosted", ProviderKind::OpenAiCompatible, Some("sk two")),
        )
        .unwrap_err();
        assert_eq!(spaced.code, "invalid-api-key");
        assert!(secrets.is_empty());
    }

    #[test]
    fn switching_active_and_deleting_provider_promotes_next() {
        let path = temp_settings_path("switch");
        let secrets = MemorySecretStore::new();
        save_provider(&path, &secrets, input("local", ProviderKind::Ollama, None)).unwrap();
        let settings = save_provider(
            &path,
            &secrets,
            input("hosted", ProviderKind::OpenAiCompatible, Some("sk-two")),
        )
        .unwrap();
        assert_eq!(settings.active_provider_id.as_deref(), Some("local"));
        let settings = set_active_provider(&path, &secrets, "hosted").unwrap();
        assert_eq!(settings.active_provider_id.as_deref(), Some("hosted"));
        let settings = delete_provider(&path, &secrets, "hosted").unwrap();
        assert_eq!(settings.providers.len(), 1);
        assert_eq!(settings.active_provider_id.as_deref(), Some("local"));
        assert_eq!(secrets.len(), 0);
        assert_eq!(
            delete_provider(&path, &secrets, "hosted").unwrap_err().code,
            "provider-not-found"
        );
    }

    #[test]
    fn resolves_active_provider_and_only_reads_key_for_openai_kind() {
        let path = temp_settings_path("resolve");
        let secrets = MemorySecretStore::new();
        save_provider(&path, &secrets, input("local", ProviderKind::Ollama, None)).unwrap();
        let resolved = resolve_provider(&path, &secrets, None).unwrap();
        assert_eq!(resolved.config.id, "local");
        assert!(resolved.api_key.is_none());

        save_provider(
            &path,
            &secrets,
            input("hosted", ProviderKind::OpenAiCompatible, Some("sk-resolve")),
        )
        .unwrap();
        let resolved = resolve_provider(&path, &secrets, Some("hosted")).unwrap();
        assert_eq!(resolved.api_key.as_deref(), Some("sk-resolve"));
        assert!(resolved.config.has_key);

        let missing = resolve_provider(&path, &secrets, Some("missing")).unwrap_err();
        assert_eq!(missing.code, "provider-not-found");
    }

    #[test]
    fn reports_no_provider_when_none_configured() {
        let path = temp_settings_path("empty");
        let secrets = MemorySecretStore::new();
        let error = resolve_provider(&path, &secrets, None).unwrap_err();
        assert_eq!(error.code, "no-provider");
    }
}
