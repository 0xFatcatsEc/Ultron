use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{
    shell::ShellError,
    store::{read_json, write_json},
};

pub const MAX_CONVERSATIONS: usize = 100;
pub const MAX_TURNS: usize = 500;
pub const MAX_TURN_CHARS: usize = 100_000;
pub const MAX_TOTAL_CHARS: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurn {
    pub id: String,
    pub role: ChatRole,
    pub content: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub stopped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub turns: Vec<ChatTurn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub turn_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConversationFile {
    #[serde(default)]
    conversations: Vec<Conversation>,
}

fn validate_identifier(value: &str, label: &str) -> Result<(), ShellError> {
    let valid = !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_');
    if !valid {
        return Err(ShellError::new(
            "invalid-conversation",
            format!("{label} must be 1–64 letters, digits, dashes or underscores."),
        ));
    }
    Ok(())
}

fn validate_timestamp(value: &str, label: &str) -> Result<(), ShellError> {
    if value.trim().is_empty() || value.len() > 64 || value.chars().any(char::is_control) {
        return Err(ShellError::new(
            "invalid-conversation",
            format!("{label} must be a short timestamp."),
        ));
    }
    Ok(())
}

fn validate_conversation(conversation: &Conversation) -> Result<(), ShellError> {
    validate_identifier(&conversation.id, "Conversation id")?;
    validate_timestamp(&conversation.created_at, "Created time")?;
    validate_timestamp(&conversation.updated_at, "Updated time")?;
    if conversation.title.chars().count() > 120
        || conversation.title.chars().any(char::is_control)
    {
        return Err(ShellError::new(
            "invalid-conversation",
            "Conversation title must be at most 120 characters without control characters.",
        ));
    }
    if conversation.turns.len() > MAX_TURNS {
        return Err(ShellError::new(
            "conversation-too-large",
            format!("A conversation can hold up to {MAX_TURNS} turns."),
        ));
    }
    if let Some(provider_id) = conversation.provider_id.as_deref() {
        validate_identifier(provider_id, "Provider id")?;
    }
    if let Some(model) = conversation.model.as_deref() {
        if model.len() > 128 || model.chars().any(char::is_control) {
            return Err(ShellError::new(
                "invalid-conversation",
                "Model name must be at most 128 characters without control characters.",
            ));
        }
    }
    let mut total_chars = 0usize;
    for turn in &conversation.turns {
        validate_identifier(&turn.id, "Turn id")?;
        validate_timestamp(&turn.at, "Turn time")?;
        let chars = turn.content.chars().count();
        if chars > MAX_TURN_CHARS {
            return Err(ShellError::new(
                "conversation-too-large",
                format!("A single turn can hold up to {MAX_TURN_CHARS} characters."),
            ));
        }
        total_chars += chars;
        if let Some(error) = turn.error.as_deref() {
            if error.chars().count() > 500 || error.chars().any(char::is_control) {
                return Err(ShellError::new(
                    "invalid-conversation",
                    "Turn error must be at most 500 characters without control characters.",
                ));
            }
        }
    }
    if total_chars > MAX_TOTAL_CHARS {
        return Err(ShellError::new(
            "conversation-too-large",
            "A conversation can hold up to 1,000,000 characters.",
        ));
    }
    Ok(())
}

fn summary(conversation: &Conversation) -> ConversationSummary {
    ConversationSummary {
        id: conversation.id.clone(),
        title: if conversation.title.trim().is_empty() {
            "Untitled session".to_owned()
        } else {
            conversation.title.trim().to_owned()
        },
        updated_at: conversation.updated_at.clone(),
        turn_count: conversation.turns.len(),
    }
}

pub fn list_conversations(path: &Path) -> Result<Vec<ConversationSummary>, ShellError> {
    let file: ConversationFile = read_json(path)?.unwrap_or_default();
    let mut summaries: Vec<ConversationSummary> = file.conversations.iter().map(summary).collect();
    summaries.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(summaries)
}

pub fn load_conversation(path: &Path, id: &str) -> Result<Conversation, ShellError> {
    validate_identifier(id, "Conversation id")?;
    let file: ConversationFile = read_json(path)?.unwrap_or_default();
    file.conversations
        .into_iter()
        .find(|conversation| conversation.id == id)
        .ok_or_else(|| {
            ShellError::new(
                "conversation-not-found",
                "That conversation is no longer stored on this machine.",
            )
        })
}

pub fn save_conversation(path: &Path, conversation: Conversation) -> Result<ConversationSummary, ShellError> {
    validate_conversation(&conversation)?;
    let mut file: ConversationFile = read_json(path)?.unwrap_or_default();
    let existing = file
        .conversations
        .iter()
        .position(|stored| stored.id == conversation.id);
    let mut next = conversation;
    if next.title.trim().is_empty() {
        next.title = "Untitled session".to_owned();
    } else {
        next.title = next.title.trim().to_owned();
    }
    match existing {
        Some(index) => file.conversations[index] = next.clone(),
        None => {
            if file.conversations.len() >= MAX_CONVERSATIONS {
                return Err(ShellError::new(
                    "conversation-limit",
                    format!("Ultron stores up to {MAX_CONVERSATIONS} conversations. Delete an old one first."),
                ));
            }
            file.conversations.push(next.clone());
        }
    }
    let result = summary(&next);
    write_json(path, &file)?;
    Ok(result)
}

pub fn delete_conversation(path: &Path, id: &str) -> Result<bool, ShellError> {
    validate_identifier(id, "Conversation id")?;
    let mut file: ConversationFile = read_json(path)?.unwrap_or_default();
    let before = file.conversations.len();
    file.conversations.retain(|conversation| conversation.id != id);
    let removed = file.conversations.len() != before;
    if removed {
        write_json(path, &file)?;
    }
    Ok(removed)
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

    fn temp_store_path(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "ultron-conversations-{tag}-{}-{nanos}-{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir.join("conversations.json")
    }

    fn sample(id: &str, updated_at: &str) -> Conversation {
        Conversation {
            id: id.to_owned(),
            title: "  Hello there  ".to_owned(),
            created_at: "2026-01-01T10:00:00.000Z".to_owned(),
            updated_at: updated_at.to_owned(),
            provider_id: Some("local".to_owned()),
            model: Some("llama3.2".to_owned()),
            turns: vec![
                ChatTurn {
                    id: "turn-1".to_owned(),
                    role: ChatRole::User,
                    content: "Hello".to_owned(),
                    at: "2026-01-01T10:00:00.000Z".to_owned(),
                    model: None,
                    stopped: false,
                    error: None,
                },
                ChatTurn {
                    id: "turn-2".to_owned(),
                    role: ChatRole::Assistant,
                    content: "Hi — how can I help?".to_owned(),
                    at: "2026-01-01T10:00:01.000Z".to_owned(),
                    model: Some("llama3.2".to_owned()),
                    stopped: false,
                    error: None,
                },
            ],
        }
    }

    #[test]
    fn round_trips_conversations_across_fresh_reads() {
        let path = temp_store_path("roundtrip");
        let saved = save_conversation(&path, sample("chat-1", "2026-01-01T10:00:01.000Z")).unwrap();
        assert_eq!(saved.title, "Hello there");
        assert_eq!(saved.turn_count, 2);

        let loaded = load_conversation(&path, "chat-1").unwrap();
        assert_eq!(loaded.turns.len(), 2);
        assert_eq!(loaded.turns[1].role, ChatRole::Assistant);
        assert_eq!(loaded.turns[1].content, "Hi — how can I help?");

        let listed = list_conversations(&path).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, "Hello there");
        assert_eq!(listed[0].turn_count, 2);
    }

    #[test]
    fn updates_in_place_and_sorts_by_updated_time() {
        let path = temp_store_path("sort");
        save_conversation(&path, sample("chat-a", "2026-01-01T10:00:00.000Z")).unwrap();
        save_conversation(&path, sample("chat-b", "2026-01-02T10:00:00.000Z")).unwrap();
        let mut edited = sample("chat-a", "2026-01-03T10:00:00.000Z");
        edited.title = "Newer".to_owned();
        save_conversation(&path, edited).unwrap();
        let listed = list_conversations(&path).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, "chat-a");
        assert_eq!(listed[0].title, "Newer");
        assert_eq!(listed[1].id, "chat-b");
    }

    #[test]
    fn deletes_idempotently() {
        let path = temp_store_path("delete");
        save_conversation(&path, sample("chat-del", "2026-01-01T10:00:00.000Z")).unwrap();
        assert!(delete_conversation(&path, "chat-del").unwrap());
        assert!(!delete_conversation(&path, "chat-del").unwrap());
        assert_eq!(load_conversation(&path, "chat-del").unwrap_err().code, "conversation-not-found");
    }

    #[test]
    fn rejects_unsafe_ids_and_oversized_conversations() {
        let path = temp_store_path("validate");
        let mut bad = sample("../../etc/passwd", "2026-01-01T10:00:00.000Z");
        assert_eq!(save_conversation(&path, bad.clone()).unwrap_err().code, "invalid-conversation");
        bad.id = "ok".to_owned();
        bad.turns = (0..=MAX_TURNS)
            .map(|index| ChatTurn {
                id: format!("turn-{index}"),
                role: ChatRole::User,
                content: "hi".to_owned(),
                at: "2026-01-01T10:00:00.000Z".to_owned(),
                model: None,
                stopped: false,
                error: None,
            })
            .collect();
        assert_eq!(save_conversation(&path, bad).unwrap_err().code, "conversation-too-large");
    }

    #[test]
    fn defaults_empty_title() {
        let path = temp_store_path("title");
        let mut conversation = sample("chat-title", "2026-01-01T10:00:00.000Z");
        conversation.title = "   ".to_owned();
        let saved = save_conversation(&path, conversation).unwrap();
        assert_eq!(saved.title, "Untitled session");
    }
}
