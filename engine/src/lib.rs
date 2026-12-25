use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::Path;

const MAX_PCM_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Cmd {
    Ping,
    Load {
        model: String,
        #[serde(default)]
        gpu: bool,
    },
    Transcribe {
        pcm: String,
        lang: Option<String>,
        prompt: Option<String>,
        beam: Option<u32>,
    },
}

#[derive(Debug, Serialize)]
pub struct Response {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Response {
    pub fn ok_backend(backend: &str) -> Self {
        Self {
            ok: true,
            backend: Some(backend.to_string()),
            text: None,
            error: None,
        }
    }

    pub fn ok_text(text: String) -> Self {
        Self {
            ok: true,
            backend: None,
            text: Some(text),
            error: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            backend: None,
            text: None,
            error: Some(msg.into()),
        }
    }
}

pub struct EngineState {
    pub model_path: Option<String>,
    pub backend: String,
}

impl Default for EngineState {
    fn default() -> Self {
        Self {
            model_path: None,
            backend: "cpu".to_string(),
        }
    }
}

pub fn read_pcm_f32le(path: &str) -> io::Result<Vec<f32>> {
    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    if length > MAX_PCM_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "PCM file exceeds the 64 MiB limit",
        ));
    }
    if length % 4 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "PCM length must be a multiple of 4 bytes for f32le samples",
        ));
    }
    let mut bytes = Vec::with_capacity(length as usize);
    file.read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length || bytes.len() % 4 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "PCM file changed while it was being read",
        ));
    }
    let (chunks, _) = bytes.as_chunks::<4>();
    Ok(chunks.iter().map(|chunk| f32::from_le_bytes(*chunk)).collect())
}

pub fn process_line(line: &str, state: &mut EngineState) -> Response {
    let cmd: Cmd = match serde_json::from_str(line) {
        Ok(cmd) => cmd,
        Err(e) => return Response::err(format!("bad command: {e}")),
    };

    match cmd {
        Cmd::Ping => Response::ok_backend(&state.backend),
        Cmd::Load { model, gpu } => {
            if !Path::new(&model).is_file() {
                return Response::err(format!("load failed: model file not found: {model}"));
            }
            state.model_path = Some(model);
            state.backend = if gpu { "gpu" } else { "cpu" }.to_string();
            Response::ok_backend(&state.backend)
        }
        Cmd::Transcribe {
            pcm,
            lang,
            prompt: _,
            beam: _,
        } => {
            if state.model_path.is_none() {
                return Response::err("model not loaded");
            }
            let samples = match read_pcm_f32le(&pcm) {
                Ok(samples) => samples,
                Err(e) => return Response::err(format!("transcribe failed: {e}")),
            };
            let lang_label = lang.as_deref().unwrap_or("auto");
            Response::ok_text(format!(
                "[stub: {} samples, lang={lang_label}]",
                samples.len()
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_ping_and_unloaded_transcribe() {
        let mut state = EngineState::default();
        let ping = process_line(r#"{"cmd":"ping"}"#, &mut state);
        assert!(ping.ok);
        assert_eq!(ping.backend.as_deref(), Some("cpu"));

        let tr = process_line(r#"{"cmd":"transcribe","pcm":"missing.pcm"}"#, &mut state);
        assert!(!tr.ok);
        assert_eq!(tr.error.as_deref(), Some("model not loaded"));
    }

    #[test]
    fn test_load_and_transcribe_pcm() {
        let tmp_dir = std::env::temp_dir();
        let model_path = tmp_dir.join("layzee_test_model.bin");
        let pcm_path = tmp_dir.join("layzee_test_audio.pcm");
        fs::write(&model_path, b"dummy").unwrap();
        let mut file = fs::File::create(&pcm_path).unwrap();
        file.write_all(&0.25f32.to_le_bytes()).unwrap();
        file.write_all(&(-0.25f32).to_le_bytes()).unwrap();

        let mut state = EngineState::default();
        let load_cmd = serde_json::json!({
            "cmd": "load",
            "model": model_path.to_string_lossy(),
            "gpu": false
        })
        .to_string();
        assert!(process_line(&load_cmd, &mut state).ok);

        let tr_cmd = serde_json::json!({
            "cmd": "transcribe",
            "pcm": pcm_path.to_string_lossy(),
            "lang": "id"
        })
        .to_string();
        let result = process_line(&tr_cmd, &mut state);
        assert!(result.ok);
        assert_eq!(result.text.as_deref(), Some("[stub: 2 samples, lang=id]"));

        let _ = fs::remove_file(model_path);
        let _ = fs::remove_file(pcm_path);
    }

    #[test]
    fn rejects_trailing_partial_sample() {
        let pcm_path = std::env::temp_dir().join("layzee_test_bad_audio.pcm");
        fs::write(&pcm_path, [1u8, 2, 3, 4, 5]).unwrap();
        let error = read_pcm_f32le(pcm_path.to_string_lossy().as_ref()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let _ = fs::remove_file(pcm_path);
    }
}
