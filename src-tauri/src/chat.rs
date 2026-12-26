use std::{
    collections::HashMap,
    sync::Mutex,
    time::Duration,
};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::{
    conversations::ChatRole,
    providers::{ProviderConfig, ProviderKind},
    shell::ShellError,
};

pub const MAX_CHAT_MESSAGES: usize = 200;
pub const MAX_CHAT_CHARS: usize = 200_000;
pub const MAX_MESSAGE_CHARS: usize = 64_000;
pub const SYSTEM_PROMPT: &str = "You are Ultron, a concise, direct desktop assistant running on the user's computer. Answer clearly and do not invent facts you cannot support.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatPhase {
    Connecting,
    Awaiting,
    Streaming,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ChatEvent {
    Phase {
        request_id: String,
        phase: ChatPhase,
        provider: String,
        model: String,
    },
    Delta {
        request_id: String,
        text: String,
    },
    Done {
        request_id: String,
        stopped: bool,
        finish_reason: Option<String>,
    },
    Error {
        request_id: String,
        code: String,
        message: String,
    },
}

pub trait ChatSink: Send + Sync {
    fn emit(&self, event: ChatEvent);
}

#[derive(Default)]
pub struct ChatRegistry {
    active: Mutex<HashMap<String, watch::Sender<bool>>>,
}

impl ChatRegistry {
    pub fn register(&self, request_id: &str) -> Result<watch::Receiver<bool>, ShellError> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if active.contains_key(request_id) {
            return Err(ShellError::new(
                "request-active",
                "That chat request is already running.",
            ));
        }
        if active.len() >= 8 {
            return Err(ShellError::new(
                "too-many-chats",
                "Too many chat requests are running at once. Stop one and try again.",
            ));
        }
        let (sender, receiver) = watch::channel(false);
        active.insert(request_id.to_owned(), sender);
        Ok(receiver)
    }

    pub fn cancel(&self, request_id: &str) -> bool {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match active.get(request_id) {
            Some(sender) => {
                let _ = sender.send(true);
                true
            }
            None => false,
        }
    }

    pub fn finish(&self, request_id: &str) {
        self.active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(request_id);
    }
}

pub fn validate_request_id(request_id: &str) -> Result<(), ShellError> {
    let valid = !request_id.is_empty()
        && request_id.len() <= 64
        && request_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_');
    if !valid {
        return Err(ShellError::new(
            "invalid-request",
            "Request id must be 1–64 letters, digits, dashes or underscores.",
        ));
    }
    Ok(())
}

pub fn validate_messages(messages: &[ChatMessage]) -> Result<(), ShellError> {
    if messages.is_empty() {
        return Err(ShellError::new(
            "invalid-messages",
            "Type a message before sending.",
        ));
    }
    if messages.len() > MAX_CHAT_MESSAGES {
        return Err(ShellError::new(
            "invalid-messages",
            format!("A chat can send up to {MAX_CHAT_MESSAGES} messages at once."),
        ));
    }
    if messages.last().map(|message| message.role) != Some(ChatRole::User) {
        return Err(ShellError::new(
            "invalid-messages",
            "The last message must be from you.",
        ));
    }
    let mut total_chars = 0usize;
    for message in messages {
        if message.content.chars().any(|character| character == '\0') {
            return Err(ShellError::new(
                "invalid-messages",
                "Messages cannot contain null characters.",
            ));
        }
        let chars = message.content.chars().count();
        if chars == 0 || chars > MAX_MESSAGE_CHARS {
            return Err(ShellError::new(
                "invalid-messages",
                format!("Each message must be 1–{MAX_MESSAGE_CHARS} characters."),
            ));
        }
        total_chars += chars;
    }
    if total_chars > MAX_CHAT_CHARS {
        return Err(ShellError::new(
            "invalid-messages",
            format!("The conversation is too long to send (limit {MAX_CHAT_CHARS} characters)."),
        ));
    }
    Ok(())
}

pub fn endpoint_for(provider: &ProviderConfig) -> String {
    let base = provider.base_url.trim_end_matches('/');
    match provider.kind {
        ProviderKind::Ollama => format!("{base}/api/chat"),
        ProviderKind::OpenAiCompatible => {
            if base.ends_with("/chat/completions") {
                base.to_owned()
            } else {
                format!("{base}/chat/completions")
            }
        }
    }
}

pub fn build_payload(provider: &ProviderConfig, messages: &[ChatMessage]) -> Value {
    let mut serialized = Vec::with_capacity(messages.len() + 1);
    serialized.push(json!({"role": "system", "content": SYSTEM_PROMPT}));
    for message in messages {
        let role = match message.role {
            ChatRole::User => "user",
            ChatRole::Assistant => "assistant",
        };
        serialized.push(json!({"role": role, "content": message.content}));
    }
    json!({
        "model": provider.model,
        "messages": serialized,
        "stream": true,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamChunk {
    Text(String),
    End(Option<String>),
    Error(String),
}

#[derive(Default)]
pub struct LineStream {
    buffer: Vec<u8>,
}

impl LineStream {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut lines = Vec::new();
        while let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = self.buffer.drain(..=position).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            lines.push(String::from_utf8_lossy(&line).into_owned());
        }
        lines
    }

    pub fn finish(&mut self) -> Option<String> {
        if self.buffer.is_empty() {
            return None;
        }
        let mut line = std::mem::take(&mut self.buffer);
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        Some(String::from_utf8_lossy(&line).into_owned())
    }
}

#[derive(Default)]
pub struct SseDecoder {
    lines: LineStream,
    data: Vec<String>,
    saw_data: bool,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    fn process_line(&mut self, line: &str, events: &mut Vec<String>) {
        if line.is_empty() {
            if self.saw_data {
                events.push(self.take_event());
            }
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = match line.find(':') {
            Some(index) => {
                let raw = &line[index + 1..];
                (&line[..index], raw.strip_prefix(' ').unwrap_or(raw))
            }
            None => (line, ""),
        };
        if field == "data" {
            self.data.push(value.to_owned());
            self.saw_data = true;
        }
    }

    fn take_event(&mut self) -> String {
        self.saw_data = false;
        std::mem::take(&mut self.data).join("\n")
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut events = Vec::new();
        let lines = self.lines.push(bytes);
        for line in lines {
            self.process_line(&line, &mut events);
        }
        events
    }

    pub fn finish(&mut self) -> Option<String> {
        let mut events = Vec::new();
        if let Some(line) = self.lines.finish() {
            self.process_line(&line, &mut events);
        }
        if self.saw_data {
            events.push(self.take_event());
        }
        events.into_iter().next()
    }
}

pub fn parse_ollama_line(line: &str) -> Vec<Result<StreamChunk, String>> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let value: Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(error) => return vec![Err(format!("Ollama sent an unreadable stream line: {error}"))],
    };
    let mut chunks = Vec::new();
    if let Some(error) = value.get("error").and_then(|value| value.as_str()) {
        chunks.push(Ok(StreamChunk::Error(error.to_owned())));
        return chunks;
    }
    if let Some(text) = value.pointer("/message/content").and_then(|value| value.as_str()) {
        if !text.is_empty() {
            chunks.push(Ok(StreamChunk::Text(text.to_owned())));
        }
    }
    if value.get("done").and_then(|value| value.as_bool()).unwrap_or(false) {
        let reason = value
            .get("done_reason")
            .and_then(|value| value.as_str())
            .unwrap_or("stop")
            .to_owned();
        chunks.push(Ok(StreamChunk::End(Some(reason))));
    }
    chunks
}

pub fn parse_openai_event(data: &str) -> Vec<Result<StreamChunk, String>> {
    let trimmed = data.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed == "[DONE]" {
        return vec![Ok(StreamChunk::End(None))];
    }
    let value: Value = match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(error) => {
            return vec![Err(format!(
                "The provider sent an unreadable stream event: {error}"
            ))];
        }
    };
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(|value| value.as_str())
            .or_else(|| error.as_str())
            .unwrap_or("The provider reported an error.")
            .to_owned();
        return vec![Ok(StreamChunk::Error(message))];
    }
    let mut chunks = Vec::new();
    let Some(choice) = value.pointer("/choices/0") else {
        return chunks;
    };
    if let Some(text) = choice
        .pointer("/delta/content")
        .and_then(|value| value.as_str())
    {
        if !text.is_empty() {
            chunks.push(Ok(StreamChunk::Text(text.to_owned())));
        }
    }
    if let Some(reason) = choice.get("finish_reason").and_then(|value| value.as_str()) {
        chunks.push(Ok(StreamChunk::End(Some(reason.to_owned()))));
    }
    chunks
}

pub enum StreamDecoder {
    Ollama(LineStream),
    OpenAi(SseDecoder),
}

impl StreamDecoder {
    pub fn for_kind(kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Ollama => StreamDecoder::Ollama(LineStream::new()),
            ProviderKind::OpenAiCompatible => StreamDecoder::OpenAi(SseDecoder::new()),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Result<StreamChunk, String>> {
        match self {
            StreamDecoder::Ollama(lines) => lines
                .push(bytes)
                .iter()
                .flat_map(|line| parse_ollama_line(line))
                .collect(),
            StreamDecoder::OpenAi(events) => events
                .push(bytes)
                .iter()
                .flat_map(|data| parse_openai_event(data))
                .collect(),
        }
    }

    pub fn finish(&mut self) -> Vec<Result<StreamChunk, String>> {
        match self {
            StreamDecoder::Ollama(lines) => lines
                .finish()
                .map(|line| parse_ollama_line(&line))
                .unwrap_or_default(),
            StreamDecoder::OpenAi(events) => events
                .finish()
                .map(|data| parse_openai_event(&data))
                .unwrap_or_default(),
        }
    }
}

pub fn extract_provider_error(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "The provider returned an empty error response.".to_owned();
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if let Some(message) = value
            .pointer("/error/message")
            .and_then(|value| value.as_str())
            .or_else(|| value.get("error").and_then(|value| value.as_str()))
            .or_else(|| value.get("message").and_then(|value| value.as_str()))
        {
            if !message.trim().is_empty() {
                return truncate_chars(message.trim(), 400);
            }
        }
    }
    truncate_chars(trimmed, 400)
}

fn truncate_chars(text: &str, limit: usize) -> String {
    let mut result: String = text.chars().take(limit).collect();
    if text.chars().count() > limit {
        result.push('…');
    }
    result
}

fn sanitize_error(message: &str) -> String {
    let single_line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&single_line, 300)
}

async fn wait_for_cancel(cancel: &mut watch::Receiver<bool>) {
    loop {
        if *cancel.borrow() {
            return;
        }
        if cancel.changed().await.is_err() {
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_chunks(
    chunks: Vec<Result<StreamChunk, String>>,
    sink: &dyn ChatSink,
    request_id: &str,
    provider_name: &str,
    model: &str,
    saw_text: &mut bool,
    finish_reason: &mut Option<String>,
) -> Option<String> {
    for chunk in chunks {
        match chunk {
            Ok(StreamChunk::Text(text)) => {
                if !*saw_text {
                    *saw_text = true;
                    sink.emit(ChatEvent::Phase {
                        request_id: request_id.to_owned(),
                        phase: ChatPhase::Streaming,
                        provider: provider_name.to_owned(),
                        model: model.to_owned(),
                    });
                }
                sink.emit(ChatEvent::Delta {
                    request_id: request_id.to_owned(),
                    text,
                });
            }
            Ok(StreamChunk::End(reason)) => {
                if reason.is_some() {
                    *finish_reason = reason;
                }
            }
            Ok(StreamChunk::Error(message)) => return Some(message),
            Err(message) => return Some(message),
        }
    }
    None
}

pub async fn run_chat(
    client: &reqwest::Client,
    provider: &ProviderConfig,
    api_key: Option<&str>,
    messages: Vec<ChatMessage>,
    request_id: &str,
    mut cancel: watch::Receiver<bool>,
    sink: &dyn ChatSink,
) {
    let provider_name = provider.name.clone();
    let model = provider.model.clone();
    let phase = |phase: ChatPhase| ChatEvent::Phase {
        request_id: request_id.to_owned(),
        phase,
        provider: provider_name.clone(),
        model: model.clone(),
    };

    if *cancel.borrow() {
        sink.emit(ChatEvent::Done {
            request_id: request_id.to_owned(),
            stopped: true,
            finish_reason: None,
        });
        return;
    }
    sink.emit(phase(ChatPhase::Connecting));

    let endpoint = endpoint_for(provider);
    let payload = build_payload(provider, &messages);
    let accept = match provider.kind {
        ProviderKind::Ollama => "application/x-ndjson",
        ProviderKind::OpenAiCompatible => "text/event-stream",
    };
    let builder = client
        .post(&endpoint)
        .header("Accept", accept)
        .json(&payload);
    let builder = match api_key {
        Some(key) => builder.bearer_auth(key),
        None => builder,
    };

    let response = {
        let send = builder.send();
        tokio::pin!(send);
        tokio::select! {
            biased;
            _ = wait_for_cancel(&mut cancel) => {
                sink.emit(ChatEvent::Done {
                    request_id: request_id.to_owned(),
                    stopped: true,
                    finish_reason: None,
                });
                return;
            }
            result = &mut send => result,
        }
    };

    let response = match response {
        Ok(response) => response,
        Err(error) => {
            let message = if error.is_timeout() {
                "The provider did not respond in time.".to_owned()
            } else if error.is_connect() {
                format!(
                    "Could not reach {provider_name} at {}. Check that it is running and the base URL is correct.",
                    provider.base_url
                )
            } else {
                format!("Could not reach {provider_name}: {}", sanitize_error(&error.to_string()))
            };
            sink.emit(ChatEvent::Error {
                request_id: request_id.to_owned(),
                code: "provider-unreachable".to_owned(),
                message,
            });
            return;
        }
    };

    let status = response.status();
    if !status.is_success() {
        let body = tokio::select! {
            biased;
            _ = wait_for_cancel(&mut cancel) => {
                sink.emit(ChatEvent::Done {
                    request_id: request_id.to_owned(),
                    stopped: true,
                    finish_reason: None,
                });
                return;
            }
            result = response.text() => result.unwrap_or_default(),
        };
        let detail = extract_provider_error(&body);
        let code = match status.as_u16() {
            401 | 403 => "provider-auth",
            404 => "provider-not-found",
            429 => "provider-rate-limit",
            _ => "provider-http",
        };
        sink.emit(ChatEvent::Error {
            request_id: request_id.to_owned(),
            code: code.to_owned(),
            message: format!("{provider_name} returned HTTP {}: {detail}", status.as_u16()),
        });
        return;
    }

    sink.emit(phase(ChatPhase::Awaiting));
    let mut stream = response.bytes_stream();
    let mut decoder = StreamDecoder::for_kind(provider.kind);
    let mut saw_text = false;
    let mut finish_reason = None;
    let mut stream_error = None;
    let mut stopped = false;

    loop {
        let next = tokio::select! {
            biased;
            _ = wait_for_cancel(&mut cancel) => {
                stopped = true;
                break;
            }
            item = stream.next() => item,
        };
        let Some(item) = next else {
            let tail = decoder.finish();
            if let Some(message) = handle_chunks(
                tail,
                sink,
                request_id,
                &provider_name,
                &model,
                &mut saw_text,
                &mut finish_reason,
            ) {
                stream_error = Some(message);
            }
            break;
        };
        let bytes = match item {
            Ok(bytes) => bytes,
            Err(error) => {
                stream_error = Some(format!(
                    "The {provider_name} stream was interrupted: {}",
                    sanitize_error(&error.to_string())
                ));
                break;
            }
        };
        let chunks = decoder.push(&bytes);
        if let Some(message) = handle_chunks(
            chunks,
            sink,
            request_id,
            &provider_name,
            &model,
            &mut saw_text,
            &mut finish_reason,
        ) {
            stream_error = Some(message);
            break;
        }
    }

    if let Some(message) = stream_error {
        sink.emit(ChatEvent::Error {
            request_id: request_id.to_owned(),
            code: "provider-stream".to_owned(),
            message,
        });
        return;
    }
    if stopped {
        sink.emit(ChatEvent::Done {
            request_id: request_id.to_owned(),
            stopped: true,
            finish_reason,
        });
        return;
    }
    if !saw_text {
        sink.emit(ChatEvent::Error {
            request_id: request_id.to_owned(),
            code: "empty-response".to_owned(),
            message: format!("{provider_name} returned an empty reply."),
        });
        return;
    }
    sink.emit(ChatEvent::Done {
        request_id: request_id.to_owned(),
        stopped: false,
        finish_reason,
    });
}

pub fn build_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("Ultron/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            mpsc::{self, Receiver, Sender},
            Arc, Mutex,
        },
        thread,
        time::Duration,
    };

    use super::*;

    fn test_provider(kind: ProviderKind, base_url: &str) -> ProviderConfig {
        ProviderConfig {
            id: "test".to_owned(),
            name: "Test Provider".to_owned(),
            kind,
            base_url: base_url.to_owned(),
            model: "test-model".to_owned(),
            has_key: false,
        }
    }

    fn message(role: ChatRole, content: &str) -> ChatMessage {
        ChatMessage {
            role,
            content: content.to_owned(),
        }
    }

    struct CollectingSink {
        events: Arc<Mutex<Vec<ChatEvent>>>,
        delta_sender: Option<Sender<()>>,
    }

    impl ChatSink for CollectingSink {
        fn emit(&self, event: ChatEvent) {
            if let Some(sender) = &self.delta_sender {
                if matches!(event, ChatEvent::Delta { .. }) {
                    let _ = sender.send(());
                }
            }
            self.events.lock().unwrap().push(event);
        }
    }

    fn header_end(buffer: &[u8]) -> Option<usize> {
        buffer.windows(4).position(|window| window == b"\r\n\r\n")
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set timeout");
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 2048];
        loop {
            let read = stream.read(&mut chunk).unwrap_or(0);
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = header_end(&buffer) {
                let header_text = String::from_utf8_lossy(&buffer[..position]).to_ascii_lowercase();
                let content_length = header_text
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if buffer.len() >= position + 4 + content_length {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buffer).into_owned()
    }

    fn spawn_server(
        status_line: &'static str,
        content_type: &'static str,
        body_chunks: Vec<&'static str>,
        hold: Option<Receiver<()>>,
    ) -> (String, Receiver<String>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("mock address");
        let (request_sender, request_receiver) = mpsc::channel();
        let handle = thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let request = read_http_request(&mut stream);
            let _ = request_sender.send(request);
            let response_head = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(response_head.as_bytes());
            let _ = stream.flush();
            for chunk in body_chunks {
                let _ = stream.write_all(chunk.as_bytes());
                let _ = stream.flush();
                thread::sleep(Duration::from_millis(20));
            }
            if let Some(hold) = hold {
                let _ = hold.recv_timeout(Duration::from_secs(3));
            }
        });
        (format!("http://{address}"), request_receiver, handle)
    }

    #[test]
    fn decodes_split_sse_events_with_multibyte_text() {
        let events = [
            "data: {\"choices\":[{\"delta\":{\"content\":\"héllo 👋\"},\"finish_reason\":null}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ];
        let raw = events.join("");
        let mut decoder = StreamDecoder::for_kind(ProviderKind::OpenAiCompatible);
        let mut chunks = Vec::new();
        for byte in raw.as_bytes() {
            chunks.extend(decoder.push(std::slice::from_ref(byte)));
        }
        chunks.extend(decoder.finish());
        let chunks: Vec<StreamChunk> = chunks.into_iter().map(|chunk| chunk.unwrap()).collect();
        assert_eq!(
            chunks,
            vec![
                StreamChunk::Text("héllo 👋".to_owned()),
                StreamChunk::Text(" world".to_owned()),
                StreamChunk::End(Some("stop".to_owned())),
                StreamChunk::End(None),
            ]
        );
    }

    #[test]
    fn decodes_split_ndjson_lines_and_errors() {
        let raw = "{\"message\":{\"content\":\"hi\"},\"done\":false}\n{\"message\":{\"content\":\" there\"},\"done\":false}\n{\"message\":{\"content\":\"\"},\"done\":true,\"done_reason\":\"stop\"}\n";
        let mut decoder = StreamDecoder::for_kind(ProviderKind::Ollama);
        let mut chunks = Vec::new();
        for chunk in raw.as_bytes().chunks(3) {
            chunks.extend(decoder.push(chunk));
        }
        chunks.extend(decoder.finish());
        let collected: Vec<StreamChunk> = chunks.into_iter().map(|chunk| chunk.unwrap()).collect();
        assert_eq!(
            collected,
            vec![
                StreamChunk::Text("hi".to_owned()),
                StreamChunk::Text(" there".to_owned()),
                StreamChunk::End(Some("stop".to_owned())),
            ]
        );

        let error_line = parse_ollama_line("{\"error\":\"model not found\"}");
        assert_eq!(error_line, vec![Ok(StreamChunk::Error("model not found".to_owned()))]);
        let malformed = parse_openai_event("{not json");
        assert!(malformed[0].is_err());
    }

    #[test]
    fn builds_endpoints_and_payloads_for_both_providers() {
        let ollama = test_provider(ProviderKind::Ollama, "http://127.0.0.1:11434");
        assert_eq!(endpoint_for(&ollama), "http://127.0.0.1:11434/api/chat");
        let hosted = test_provider(ProviderKind::OpenAiCompatible, "https://api.example.com/v1/");
        assert_eq!(endpoint_for(&hosted), "https://api.example.com/v1/chat/completions");
        let explicit = test_provider(
            ProviderKind::OpenAiCompatible,
            "https://api.example.com/v1/chat/completions",
        );
        assert_eq!(endpoint_for(&explicit), "https://api.example.com/v1/chat/completions");

        let payload = build_payload(
            &hosted,
            &[message(ChatRole::User, "Hello")],
        );
        assert_eq!(payload["model"], "test-model");
        assert_eq!(payload["stream"], true);
        assert_eq!(payload["messages"].as_array().unwrap().len(), 2);
        assert_eq!(payload["messages"][1]["role"], "user");
        assert_eq!(payload["messages"][1]["content"], "Hello");
    }

    #[test]
    fn validates_chat_requests() {
        assert!(validate_request_id("req-1_ok").is_ok());
        assert!(validate_request_id("../bad").is_err());
        assert!(validate_request_id("").is_err());

        assert!(validate_messages(&[]).is_err());
        assert!(validate_messages(&[message(ChatRole::Assistant, "only assistant")]).is_err());
        assert!(validate_messages(&[message(ChatRole::User, "")]).is_err());
        assert!(validate_messages(&[message(ChatRole::User, "hello")]).is_ok());
        let huge = "a".repeat(MAX_MESSAGE_CHARS + 1);
        assert!(validate_messages(&[message(ChatRole::User, &huge)]).is_err());
    }

    #[test]
    fn extracts_provider_errors() {
        assert_eq!(
            extract_provider_error("{\"error\":{\"message\":\"bad key\"}}"),
            "bad key"
        );
        assert_eq!(
            extract_provider_error("{\"error\":\"model missing\"}"),
            "model missing"
        );
        assert_eq!(extract_provider_error("   "), "The provider returned an empty error response.");
        let long = "x".repeat(500);
        assert!(extract_provider_error(&long).chars().count() <= 401);
    }

    #[tokio::test]
    async fn streams_openai_sse_and_emits_phases_deltas_and_done() {
        let chunks = vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ];
        let (base_url, request_receiver, handle) =
            spawn_server("200 OK", "text/event-stream", chunks, None);
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let provider = test_provider(ProviderKind::OpenAiCompatible, &base_url);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = CollectingSink {
            events: events.clone(),
            delta_sender: None,
        };
        let (_cancel_sender, cancel) = watch::channel(false);
        run_chat(
            &client,
            &provider,
            Some("sk-test"),
            vec![message(ChatRole::User, "Hi")],
            "req-1",
            cancel,
            &sink,
        )
        .await;
        let request = request_receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        handle.join().unwrap();
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains("authorization: bearer sk-test"));
        assert!(lower.contains("\"stream\":true"));
        assert!(lower.contains("\"content\":\"hi\""));
        let events = events.lock().unwrap().clone();
        assert_eq!(
            events,
            vec![
                ChatEvent::Phase {
                    request_id: "req-1".to_owned(),
                    phase: ChatPhase::Connecting,
                    provider: "Test Provider".to_owned(),
                    model: "test-model".to_owned(),
                },
                ChatEvent::Phase {
                    request_id: "req-1".to_owned(),
                    phase: ChatPhase::Awaiting,
                    provider: "Test Provider".to_owned(),
                    model: "test-model".to_owned(),
                },
                ChatEvent::Phase {
                    request_id: "req-1".to_owned(),
                    phase: ChatPhase::Streaming,
                    provider: "Test Provider".to_owned(),
                    model: "test-model".to_owned(),
                },
                ChatEvent::Delta {
                    request_id: "req-1".to_owned(),
                    text: "Hel".to_owned(),
                },
                ChatEvent::Delta {
                    request_id: "req-1".to_owned(),
                    text: "lo".to_owned(),
                },
                ChatEvent::Done {
                    request_id: "req-1".to_owned(),
                    stopped: false,
                    finish_reason: Some("stop".to_owned()),
                },
            ]
        );
    }

    #[tokio::test]
    async fn streams_ollama_ndjson_without_authorization() {
        let chunks = vec![
            "{\"message\":{\"content\":\"Po\"},\"done\":false}\n",
            "{\"message\":{\"content\":\"ng\"},\"done\":false}\n",
            "{\"message\":{\"content\":\"\"},\"done\":true,\"done_reason\":\"stop\"}\n",
        ];
        let (base_url, request_receiver, handle) =
            spawn_server("200 OK", "application/x-ndjson", chunks, None);
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let provider = test_provider(ProviderKind::Ollama, &base_url);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = CollectingSink {
            events: events.clone(),
            delta_sender: None,
        };
        let (_cancel_sender, cancel) = watch::channel(false);
        run_chat(
            &client,
            &provider,
            None,
            vec![message(ChatRole::User, "Ping")],
            "req-2",
            cancel,
            &sink,
        )
        .await;
        let request = request_receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        handle.join().unwrap();
        assert!(!request.to_ascii_lowercase().contains("authorization:"));
        assert!(request.to_ascii_lowercase().contains("post /api/chat"));
        let events = events.lock().unwrap().clone();
        let deltas: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::Delta { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(deltas, vec!["Po".to_owned(), "ng".to_owned()]);
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Done {
                request_id: "req-2".to_owned(),
                stopped: false,
                finish_reason: Some("stop".to_owned()),
            })
        );
    }

    #[tokio::test]
    async fn emits_auth_error_for_non_success_responses() {
        let (base_url, request_receiver, handle) = spawn_server(
            "401 Unauthorized",
            "application/json",
            vec!["{\"error\":{\"message\":\"bad key\"}}"],
            None,
        );
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let provider = test_provider(ProviderKind::OpenAiCompatible, &base_url);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = CollectingSink {
            events: events.clone(),
            delta_sender: None,
        };
        let (_cancel_sender, cancel) = watch::channel(false);
        run_chat(
            &client,
            &provider,
            Some("sk-wrong"),
            vec![message(ChatRole::User, "Hi")],
            "req-3",
            cancel,
            &sink,
        )
        .await;
        let _ = request_receiver.recv_timeout(Duration::from_secs(2));
        handle.join().unwrap();
        let events = events.lock().unwrap().clone();
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Error {
                request_id: "req-3".to_owned(),
                code: "provider-auth".to_owned(),
                message: "Test Provider returned HTTP 401: bad key".to_owned(),
            })
        );
    }

    #[tokio::test]
    async fn stopping_mid_stream_emits_done_stopped() {
        let chunks = vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"First\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Second\"},\"finish_reason\":null}]}\n\n",
        ];
        let (release_sender, release_receiver) = mpsc::channel();
        let (base_url, request_receiver, handle) = spawn_server(
            "200 OK",
            "text/event-stream",
            chunks,
            Some(release_receiver),
        );
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let provider = test_provider(ProviderKind::OpenAiCompatible, &base_url);
        let events = Arc::new(Mutex::new(Vec::new()));
        let (delta_sender, delta_receiver) = mpsc::channel();
        let sink = CollectingSink {
            events: events.clone(),
            delta_sender: Some(delta_sender),
        };
        let (cancel_sender, cancel_receiver) = watch::channel(false);
        let task = tokio::spawn(async move {
            let sink_ref = &sink;
            run_chat(
                &client,
                &provider,
                None,
                vec![message(ChatRole::User, "Stream slowly")],
                "req-4",
                cancel_receiver,
                sink_ref,
            )
            .await;
        });
        let first_delta = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if delta_receiver.try_recv().is_ok() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        assert!(first_delta.is_ok(), "expected a first delta before stopping");
        cancel_sender.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("chat should stop promptly")
            .unwrap();
        let _ = request_receiver.recv_timeout(Duration::from_secs(2));
        let _ = release_sender.send(());
        handle.join().unwrap();
        let events = events.lock().unwrap().clone();
        assert!(events.iter().any(|event| matches!(event, ChatEvent::Delta { .. })));
        assert_eq!(
            events.last(),
            Some(&ChatEvent::Done {
                request_id: "req-4".to_owned(),
                stopped: true,
                finish_reason: None,
            })
        );
    }
}
