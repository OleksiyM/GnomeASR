use crate::config::{DictationLanguage, WhisperModel};
use gio::prelude::*;
use glib::translate::IntoGlib;
use serde::Deserialize;
use soup::prelude::*;
use std::time::Duration;

pub const TRANSCRIPTIONS_ENDPOINT: &str = "https://api.groq.com/openai/v1/audio/transcriptions";

pub struct TranscriptionRequest<'a> {
    pub wav_bytes: &'a [u8],
    pub api_key: &'a str,
    pub model: WhisperModel,
    pub language: DictationLanguage,
    pub prompt: &'a str,
    pub temperature: f32,
}

#[derive(Deserialize)]
struct SuccessResponse {
    text: String,
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    message: String,
}

pub fn compose_whisper_prompt(style_prompt: &str, custom_vocab: &str) -> String {
    let style = style_prompt.trim();
    let vocab = custom_vocab.trim();
    match (style.is_empty(), vocab.is_empty()) {
        (true, true) => String::new(),
        (false, true) => style.to_string(),
        (true, false) => vocab.to_string(),
        (false, false) => format!("{style} Glossary: {vocab}"),
    }
}

pub fn build_multipart_body(boundary: &str, req: &TranscriptionRequest<'_>) -> Vec<u8> {
    let mut body = Vec::with_capacity(req.wav_bytes.len() + 1024);

    let mut push_field = |name: &str, value: &str| {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    };

    push_field("model", req.model.as_api_str());
    push_field("response_format", "json");
    push_field("temperature", &format!("{:.1}", req.temperature));

    if let Some(lang) = req.language.as_api_str() {
        push_field("language", lang);
    }

    let trimmed_prompt = req.prompt.trim();
    if !trimmed_prompt.is_empty() {
        push_field("prompt", trimmed_prompt);
    }

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"dictation.wav\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    body.extend_from_slice(req.wav_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    body
}

pub fn decode_groq_response(status: u16, body: &[u8]) -> Result<String, String> {
    if (200..300).contains(&status) {
        let parsed: SuccessResponse = serde_json::from_slice(body)
            .map_err(|e| format!("Failed to decode Groq response: {e}"))?;
        let text = parsed.text.trim().to_string();
        if text.is_empty() {
            return Err("Groq returned empty transcription".to_string());
        }
        return Ok(text);
    }

    if let Ok(err_env) = serde_json::from_slice::<ErrorEnvelope>(body) {
        let msg = err_env.error.message.trim();
        if !msg.is_empty() {
            return Err(format!("Groq API ({status}): {msg}"));
        }
    }

    Err(format!("Groq API returned HTTP {status}"))
}

pub async fn transcribe_wav(req: TranscriptionRequest<'_>) -> Result<String, String> {
    if req.api_key.trim().is_empty() {
        return Err("Groq API key is not configured".to_string());
    }

    struct SessionGuard(soup::Session);
    impl Drop for SessionGuard {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    let boundary = format!(
        "GnomeASRBoundary{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(1)
    );
    let body_bytes = build_multipart_body(&boundary, &req);

    let message = soup::Message::new("POST", TRANSCRIPTIONS_ENDPOINT)
        .map_err(|e| format!("Invalid API endpoint: {e}"))?;

    if let Some(headers) = message.request_headers() {
        headers.append("Authorization", &format!("Bearer {}", req.api_key.trim()));
    }

    let content_type = format!("multipart/form-data; boundary={boundary}");
    let glib_bytes = glib::Bytes::from_owned(body_bytes);
    message.set_request_body_from_bytes(Some(&content_type), Some(&glib_bytes));

    let session = SessionGuard(
        soup::Session::builder()
            .timeout(45)
            .user_agent(concat!("GnomeASR/", env!("CARGO_PKG_VERSION")))
            .build(),
    );

    let fut = async {
        let stream = session
            .0
            .send_future(&message, glib::Priority::DEFAULT)
            .await
            .map_err(|e| format!("Network error: {e}"))?;

        let status = message.status().into_glib() as u16;
        let mut resp_bytes = Vec::new();
        loop {
            let chunk = stream
                .read_bytes_future(8192, glib::Priority::DEFAULT)
                .await
                .map_err(|e| format!("Failed reading response: {e}"))?;
            if chunk.is_empty() {
                break;
            }
            resp_bytes.extend_from_slice(chunk.as_ref());
        }
        decode_groq_response(status, &resp_bytes)
    };

    glib::future_with_timeout(Duration::from_secs(45), fut)
        .await
        .map_err(|_| "Groq request timed out".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_composer_combines_editable_style_and_glossary_cleanly() {
        let cases = [
            ("", "", ""),
            ("  Style only. ", "   ", "Style only."),
            ("  ", " Rust, GTK4 ", "Rust, GTK4"),
            (
                "Use punctuation.",
                "GnomeASR, PipeWire",
                "Use punctuation. Glossary: GnomeASR, PipeWire",
            ),
        ];

        for (style, vocab, expected) in cases {
            assert_eq!(compose_whisper_prompt(style, vocab), expected);
        }
    }

    #[test]
    fn multipart_builder_encodes_fields_and_preserves_binary_wav() {
        let wav = vec![0x52, 0x49, 0x46, 0x46, 0x00, 0xff, 0x10];
        let boundary = "TESTBOUNDARY";

        let auto_body = build_multipart_body(
            boundary,
            &TranscriptionRequest {
                wav_bytes: &wav,
                api_key: "gsk_test",
                model: WhisperModel::WhisperLargeV3Turbo,
                language: DictationLanguage::Auto,
                prompt: "Custom prompt",
                temperature: 0.0,
            },
        );
        let auto_lossy = String::from_utf8_lossy(&auto_body);
        assert!(auto_lossy.contains("name=\"model\"\r\n\r\nwhisper-large-v3-turbo\r\n"));
        assert!(auto_lossy.contains("name=\"temperature\"\r\n\r\n0.0\r\n"));
        assert!(auto_lossy.contains("name=\"prompt\"\r\n\r\nCustom prompt\r\n"));
        assert!(!auto_lossy.contains("name=\"language\""));
        assert!(auto_body.windows(wav.len()).any(|w| w == wav.as_slice()));
        assert!(auto_body.ends_with(b"--TESTBOUNDARY--\r\n"));

        let uk_body = build_multipart_body(
            boundary,
            &TranscriptionRequest {
                wav_bytes: &wav,
                api_key: "gsk_test",
                model: WhisperModel::WhisperLargeV3,
                language: DictationLanguage::Uk,
                prompt: "",
                temperature: 0.2,
            },
        );
        let uk_lossy = String::from_utf8_lossy(&uk_body);
        assert!(uk_lossy.contains("name=\"model\"\r\n\r\nwhisper-large-v3\r\n"));
        assert!(uk_lossy.contains("name=\"language\"\r\n\r\nuk\r\n"));
        assert!(!uk_lossy.contains("name=\"prompt\""));
    }

    #[test]
    fn response_decoder_handles_valid_transcript_and_groq_error_payloads() {
        assert_eq!(
            decode_groq_response(200, br#"{"text": "  Hello GnomeASR!  "}"#),
            Ok("Hello GnomeASR!".to_string())
        );
        assert!(decode_groq_response(200, br#"{"text": "   "}"#).is_err());
        assert_eq!(
            decode_groq_response(
                401,
                br#"{"error": {"message": "Invalid API Key", "type": "invalid_request_error"}}"#
            ),
            Err("Groq API (401): Invalid API Key".to_string())
        );
        assert_eq!(
            decode_groq_response(503, b"Service Unavailable"),
            Err("Groq API returned HTTP 503".to_string())
        );
    }
}
