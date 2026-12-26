use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

use crate::shell::ShellError;

pub const MAX_AUDIO_BYTES: usize = 8 * 1024 * 1024;
pub const WHISPER_TIMEOUT: Duration = Duration::from_secs(60);
pub const BINARY_CANDIDATES: [&str; 3] = ["whisper-cli", "whisper", "whisper.cpp"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VoiceState {
    Idle,
    Listening,
    Transcribing,
    Thinking,
    Speaking,
    Muted,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCapabilities {
    pub stt_available: bool,
    pub whisper_binary: Option<String>,
    pub model_path: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStateEvent {
    pub state: VoiceState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcription {
    pub text: String,
    pub engine: String,
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

pub fn find_binary_in_paths(name: &str, paths: &[PathBuf]) -> Option<PathBuf> {
    paths
        .iter()
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let raw = env::var_os("PATH")?;
    let paths: Vec<PathBuf> = env::split_paths(&raw).collect();
    find_binary_in_paths(name, &paths)
}

pub fn resolve_whisper_binary() -> Option<PathBuf> {
    if let Some(raw) = env::var_os("ULTRON_WHISPER_BIN") {
        let candidate = PathBuf::from(raw);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    BINARY_CANDIDATES.iter().find_map(|name| find_on_path(name))
}

pub fn resolve_model_path(data_dir: &Path) -> Option<PathBuf> {
    if let Some(raw) = env::var_os("ULTRON_WHISPER_MODEL") {
        let candidate = PathBuf::from(raw);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let bundled = data_dir.join("whisper").join("ggml-base.en.bin");
    if bundled.is_file() {
        Some(bundled)
    } else {
        None
    }
}

pub fn capabilities_for(binary: Option<PathBuf>, model: Option<PathBuf>) -> VoiceCapabilities {
    let stt_available = binary.is_some() && model.is_some();
    let detail = match (&binary, &model) {
        (Some(_), Some(_)) => "On-device transcription is ready through local whisper.cpp.".to_owned(),
        (None, Some(_)) => {
            "No local whisper binary found. Install whisper-cli or set ULTRON_WHISPER_BIN.".to_owned()
        }
        (Some(_), None) => {
            "No whisper model found. Place ggml-base.en.bin in the app whisper folder or set ULTRON_WHISPER_MODEL."
                .to_owned()
        }
        (None, None) => {
            "Local transcription needs a whisper.cpp binary and a ggml model; audio never leaves this machine."
                .to_owned()
        }
    };
    VoiceCapabilities {
        stt_available,
        whisper_binary: binary.map(|path| path.display().to_string()),
        model_path: model.map(|path| path.display().to_string()),
        detail,
    }
}

pub fn capabilities(data_dir: &Path) -> VoiceCapabilities {
    capabilities_for(resolve_whisper_binary(), resolve_model_path(data_dir))
}

pub fn validate_audio(audio_base64: &str, sample_rate: u32) -> Result<Vec<u8>, ShellError> {
    if !(8_000..=96_000).contains(&sample_rate) {
        return Err(ShellError::new(
            "invalid-audio",
            "Audio sample rate must be between 8000 and 96000 Hz.",
        ));
    }
    let bytes = STANDARD.decode(audio_base64.trim()).map_err(|_| {
        ShellError::new("invalid-audio", "The audio payload is not valid base64 data.")
    })?;
    if bytes.is_empty() {
        return Err(ShellError::new(
            "invalid-audio",
            "The audio payload is empty.",
        ));
    }
    if bytes.len() > MAX_AUDIO_BYTES {
        return Err(ShellError::new(
            "audio-too-large",
            "That recording is too large. Keep voice clips under 8 MB.",
        ));
    }
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(ShellError::new(
            "invalid-audio",
            "Ultron expects a 16-bit PCM WAV recording.",
        ));
    }
    Ok(bytes)
}

fn unique_stamp() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

pub fn transcribe_with(
    binary: &Path,
    model: &Path,
    audio: &[u8],
    data_dir: &Path,
) -> Result<String, ShellError> {
    let tmp_dir = data_dir.join("voice-tmp");
    fs::create_dir_all(&tmp_dir).map_err(|error| {
        ShellError::new(
            "stt-temp",
            format!("Ultron could not create a temporary voice folder: {error}"),
        )
    })?;
    let stamp = unique_stamp();
    let wav_path = tmp_dir.join(format!("clip-{stamp}.wav"));
    let out_base = tmp_dir.join(format!("clip-{stamp}"));
    let out_txt = tmp_dir.join(format!("clip-{stamp}.txt"));

    fs::write(&wav_path, audio).map_err(|error| {
        ShellError::new(
            "stt-temp",
            format!("Ultron could not write the temporary recording: {error}"),
        )
    })?;

    let result = run_whisper(binary, model, &wav_path, &out_base, &out_txt);
    let _ = fs::remove_file(&wav_path);
    let _ = fs::remove_file(&out_txt);
    let _ = fs::remove_file(&out_base);

    let text = result?.trim().to_owned();
    if text.is_empty() {
        return Err(ShellError::new(
            "stt-empty",
            "No speech was recognized in that recording.",
        ));
    }
    Ok(text)
}

fn run_whisper(
    binary: &Path,
    model: &Path,
    wav_path: &Path,
    out_base: &Path,
    out_txt: &Path,
) -> Result<String, ShellError> {
    let mut child = Command::new(binary)
        .arg("-m")
        .arg(model)
        .arg("-f")
        .arg(wav_path)
        .arg("-nt")
        .arg("-otxt")
        .arg("-of")
        .arg(out_base)
        .arg("-l")
        .arg("en")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            ShellError::new(
                "stt-unavailable",
                format!("Ultron could not start local whisper: {error}"),
            )
        })?;

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() > WHISPER_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ShellError::new(
                        "stt-timeout",
                        "Local transcription took longer than 60 seconds and was stopped.",
                    ));
                }
                thread::sleep(Duration::from_millis(40));
            }
            Err(error) => {
                let _ = child.kill();
                return Err(ShellError::new(
                    "stt-failed",
                    format!("Ultron lost track of local whisper: {error}"),
                ));
            }
        }
    };

    if !status.success() {
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        let summary = stderr.trim().lines().last().unwrap_or("no detail").to_owned();
        return Err(ShellError::new(
            "stt-failed",
            format!("Local whisper exited with an error: {summary}"),
        ));
    }

    fs::read_to_string(out_txt).map_err(|error| {
        ShellError::new(
            "stt-failed",
            format!("Local whisper did not write a transcript: {error}"),
        )
    })
}

pub fn transcribe(
    data_dir: &Path,
    audio_base64: &str,
    sample_rate: u32,
) -> Result<Transcription, ShellError> {
    let audio = validate_audio(audio_base64, sample_rate)?;
    let binary = resolve_whisper_binary().ok_or_else(|| {
        ShellError::new(
            "stt-unavailable",
            "Local transcription is unavailable. Install whisper-cli or set ULTRON_WHISPER_BIN.",
        )
    })?;
    let model = resolve_model_path(data_dir).ok_or_else(|| {
        ShellError::new(
            "stt-model-missing",
            "No whisper model is configured. Place ggml-base.en.bin in the app whisper folder or set ULTRON_WHISPER_MODEL.",
        )
    })?;
    let text = transcribe_with(&binary, &model, &audio, data_dir)?;
    Ok(Transcription {
        text,
        engine: "whisper.cpp".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "ultron-voice-{name}-{}-{}",
            std::process::id(),
            unique_stamp()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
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

    #[cfg(unix)]
    fn fake_whisper(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("fake-whisper");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).unwrap();
        path
    }

    #[test]
    fn validates_wav_audio_and_base64() {
        let wav = minimal_wav();
        let encoded = STANDARD.encode(&wav);
        assert_eq!(validate_audio(&encoded, 16_000).unwrap(), wav);
        assert_eq!(
            validate_audio(&encoded, 4_000).unwrap_err().code,
            "invalid-audio"
        );
        assert_eq!(
            validate_audio("not-base64!!", 16_000).unwrap_err().code,
            "invalid-audio"
        );
        assert_eq!(
            validate_audio(&STANDARD.encode(b"hello"), 16_000)
                .unwrap_err()
                .code,
            "invalid-audio"
        );
        let oversized = STANDARD.encode(vec![0u8; MAX_AUDIO_BYTES + 1]);
        assert_eq!(
            validate_audio(&oversized, 16_000).unwrap_err().code,
            "audio-too-large"
        );
    }

    #[test]
    fn reports_capabilities_honestly() {
        let binary = PathBuf::from("/usr/bin/whisper-cli");
        let model = PathBuf::from("/data/ggml-base.en.bin");
        let ready = capabilities_for(Some(binary), Some(model));
        assert!(ready.stt_available);
        assert!(ready.detail.contains("ready"));

        let missing = capabilities_for(None, None);
        assert!(!missing.stt_available);
        assert!(missing.whisper_binary.is_none());
        assert!(missing.detail.contains("whisper.cpp"));

        let no_model = capabilities_for(Some(PathBuf::from("/bin/w")), None);
        assert!(!no_model.stt_available);
        assert!(no_model.detail.contains("ULTRON_WHISPER_MODEL"));
    }

    #[test]
    fn finds_executables_in_search_paths() {
        let dir = temp_dir("path");
        #[cfg(unix)]
        {
            let binary = fake_whisper(&dir, "exit 0");
            assert_eq!(
                find_binary_in_paths("fake-whisper", &[dir.clone()]),
                Some(binary)
            );
        }
        assert_eq!(
            find_binary_in_paths("definitely-missing-binary", &[dir.clone()]),
            None
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn runs_local_whisper_binary_and_reads_transcript() {
        let dir = temp_dir("transcribe");
        let binary = fake_whisper(
            &dir,
            r#"out=""
while [ $# -gt 0 ]; do
  case "$1" in
    -of) shift; out="$1" ;;
  esac
  shift
done
printf 'hello ultron\n' > "$out.txt""#,
        );
        let model = dir.join("model.bin");
        fs::write(&model, b"model").unwrap();
        let text = transcribe_with(&binary, &model, &minimal_wav(), &dir).unwrap();
        assert_eq!(text, "hello ultron");
        assert!(!dir.join("voice-tmp").join("clip-placeholder.wav").exists());
        let leftovers: Vec<_> = fs::read_dir(dir.join("voice-tmp"))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert!(leftovers.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn reports_failures_and_empty_transcripts() {
        let dir = temp_dir("failures");
        let failing = fake_whisper(&dir, "echo 'boom' >&2; exit 3");
        let model = dir.join("model.bin");
        fs::write(&model, b"model").unwrap();
        let error = transcribe_with(&failing, &model, &minimal_wav(), &dir).unwrap_err();
        assert_eq!(error.code, "stt-failed");
        assert!(error.message.contains("boom"));

        let empty = fake_whisper(
            &dir,
            r#"out=""
while [ $# -gt 0 ]; do
  case "$1" in
    -of) shift; out="$1" ;;
  esac
  shift
done
: > "$out.txt""#,
        );
        let error = transcribe_with(&empty, &model, &minimal_wav(), &dir).unwrap_err();
        assert_eq!(error.code, "stt-empty");
        let _ = fs::remove_dir_all(&dir);
    }
}
