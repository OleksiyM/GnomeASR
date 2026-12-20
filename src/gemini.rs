use crate::config::{DictationLanguage, GeminiMode, GeminiModel};
use gio::prelude::*;
use glib::translate::IntoGlib;
use serde_json::{Value, json};
use soup::prelude::*;
use std::collections::HashSet;
use std::time::Duration;

pub const INTERACTIONS_ENDPOINT: &str =
    "https://generativelanguage.googleapis.com/v1beta/interactions";
pub const API_REVISION: &str = "2026-05-20";
pub const MAX_INLINE_REQUEST_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_SOURCE_TEXT_BYTES: usize = 64 * 1024;
const MAX_VOCAB_TERMS: usize = 1000;

pub struct GeminiTranscriptionRequest<'a> {
    pub wav_bytes: &'a [u8],
    pub api_key: &'a str,
    pub model: GeminiModel,
    pub mode: GeminiMode,
    pub language: DictationLanguage,
    pub custom_vocabulary: &'a str,
    pub source_text: Option<&'a str>,
}

pub fn parse_custom_vocabulary(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut terms = Vec::new();
    for piece in raw.split([',', ';', '\n', '\r']) {
        let term = piece.trim();
        if term.is_empty() {
            continue;
        }
        if seen.insert(term.to_string()) {
            terms.push(term.to_string());
            if terms.len() >= MAX_VOCAB_TERMS {
                break;
            }
        }
    }
    terms
}

pub fn build_request_body(req: &GeminiTranscriptionRequest<'_>) -> Result<Vec<u8>, String> {
    let audio_b64 = glib::base64_encode(req.wav_bytes);

    let mut transcription_config = serde_json::Map::new();
    match req.source_text.filter(|s| !s.trim().is_empty()) {
        Some(text) => {
            if text.len() > MAX_SOURCE_TEXT_BYTES {
                return Err("Source text exceeds Gemini 64 KiB limit.".to_string());
            }
            transcription_config.insert(
                "mode".to_string(),
                json!({
                    "type": "smart",
                    "source_text": text
                }),
            );
        }
        None => {
            transcription_config.insert("mode".to_string(), json!(req.mode.as_api_str()));
        }
    }

    if let Some(code) = req.language.as_bcp47_str() {
        transcription_config.insert("language_codes".to_string(), json!([code]));
    }

    let vocab = parse_custom_vocabulary(req.custom_vocabulary);
    if !vocab.is_empty() {
        transcription_config.insert("custom_vocabulary".to_string(), json!(vocab));
    }

    let payload = json!({
        "model": req.model.as_api_str(),
        "store": false,
        "input": [
            {
                "type": "audio",
                "data": audio_b64.as_str(),
                "mime_type": "audio/wav"
            }
        ],
        "generation_config": {
            "transcription_config": Value::Object(transcription_config)
        }
    });

    let bytes = serde_json::to_vec(&payload)
        .map_err(|e| format!("Failed to encode Gemini request: {e}"))?;
    if bytes.len() > MAX_INLINE_REQUEST_BYTES {
        return Err(
            "Audio recording exceeds Gemini 20 MB inline limit. Try a shorter recording or use Groq."
                .to_string(),
        );
    }
    Ok(bytes)
}

fn extract_error_message(val: &Value) -> Option<String> {
    if let Some(msg) = val
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(msg.to_string());
    }

    if let Some(errors) = val.get("errors").and_then(|e| e.as_array()) {
        for err in errors {
            if let Some(msg) = err
                .get("message")
                .and_then(|m| m.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(msg.to_string());
            }
        }
    }

    None
}

fn extract_trailing_model_output(steps: &[Value]) -> String {
    let mut trailing: Vec<&Value> = Vec::new();
    for step in steps.iter().rev() {
        if step.get("type").and_then(|t| t.as_str()) == Some("model_output") {
            trailing.push(step);
        } else if !trailing.is_empty() {
            break;
        }
    }
    trailing.reverse();

    let mut out = String::new();
    for step in trailing {
        if let Some(items) = step.get("content").and_then(|c| c.as_array()) {
            for item in items {
                if item.get("type").and_then(|t| t.as_str()) == Some("text")
                    && let Some(text) = item.get("text").and_then(|t| t.as_str())
                {
                    out.push_str(text);
                }
            }
        }
    }
    out
}

pub fn decode_gemini_response(status: u16, body: &[u8]) -> Result<String, String> {
    if (200..300).contains(&status) {
        let val: Value = serde_json::from_slice(body)
            .map_err(|e| format!("Failed to decode Gemini response: {e}"))?;

        if val.get("status").and_then(|s| s.as_str()) == Some("failed") {
            let msg =
                extract_error_message(&val).unwrap_or_else(|| "Interaction failed".to_string());
            return Err(format!("Gemini API error: {msg}"));
        }

        if let Some(err_msg) = extract_error_message(&val) {
            return Err(format!("Gemini API error: {err_msg}"));
        }

        let mut text = val
            .get("steps")
            .and_then(|s| s.as_array())
            .map(|steps| extract_trailing_model_output(steps))
            .unwrap_or_default();

        if text.trim().is_empty()
            && let Some(direct) = val.get("output_text").and_then(|t| t.as_str())
        {
            text = direct.to_string();
        }

        if text.trim().is_empty()
            && let Some(outputs) = val.get("outputs").and_then(|o| o.as_array())
        {
            for item in outputs {
                if item.get("type").and_then(|t| t.as_str()) == Some("text")
                    && let Some(t) = item.get("text").and_then(|t| t.as_str())
                {
                    text.push_str(t);
                }
            }
        }

        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Err("Gemini returned empty transcription".to_string());
        }
        return Ok(trimmed);
    }

    if let Ok(val) = serde_json::from_slice::<Value>(body)
        && let Some(msg) = extract_error_message(&val)
    {
        return Err(format!("Gemini API ({status}): {msg}"));
    }

    Err(format!("Gemini API returned HTTP {status}"))
}

pub async fn transcribe_wav(req: GeminiTranscriptionRequest<'_>) -> Result<String, String> {
    if req.api_key.trim().is_empty() {
        return Err("Gemini API key is not configured".to_string());
    }

    struct SessionGuard(soup::Session);
    impl Drop for SessionGuard {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    let body_bytes = build_request_body(&req)?;

    let message = soup::Message::new("POST", INTERACTIONS_ENDPOINT)
        .map_err(|e| format!("Invalid API endpoint: {e}"))?;

    if let Some(headers) = message.request_headers() {
        headers.append("x-goog-api-key", req.api_key.trim());
        headers.append("Api-Revision", API_REVISION);
    }

    let glib_bytes = glib::Bytes::from_owned(body_bytes);
    message.set_request_body_from_bytes(Some("application/json"), Some(&glib_bytes));

    let session = SessionGuard(
        soup::Session::builder()
            .timeout(60)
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
        decode_gemini_response(status, &resp_bytes)
    };

    glib::future_with_timeout(Duration::from_secs(60), fut)
        .await
        .map_err(|_| "Gemini request timed out".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_vocabulary_parser_splits_dedups_and_caps() {
        let parsed = parse_custom_vocabulary("  GnomeASR, PipeWire;\nRust\r\nGnomeASR,  , GTK4 ");
        assert_eq!(parsed, vec!["GnomeASR", "PipeWire", "Rust", "GTK4"]);

        let many: String = (0..1200)
            .map(|i| format!("term{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let capped = parse_custom_vocabulary(&many);
        assert_eq!(capped.len(), MAX_VOCAB_TERMS);
        assert_eq!(capped[0], "term0");
        assert_eq!(capped[999], "term999");
    }

    #[test]
    fn request_builder_encodes_inline_audio_store_false_and_config() {
        let wav = vec![0x52, 0x49, 0x46, 0x46, 0x01, 0x02];
        let body = build_request_body(&GeminiTranscriptionRequest {
            wav_bytes: &wav,
            api_key: "AIza_test",
            model: GeminiModel::GeminiTranscribe1,
            mode: GeminiMode::Smart,
            language: DictationLanguage::Uk,
            custom_vocabulary: "GnomeASR, Wayland",
            source_text: None,
        })
        .expect("build request");

        let parsed: Value = serde_json::from_slice(&body).expect("valid json");
        assert_eq!(parsed["model"], "gemini-transcribe-1");
        assert_eq!(parsed["store"], false);
        assert_eq!(parsed["input"][0]["type"], "audio");
        assert_eq!(parsed["input"][0]["mime_type"], "audio/wav");
        assert_eq!(
            parsed["input"][0]["data"],
            glib::base64_encode(&wav).as_str()
        );
        assert_eq!(
            parsed["generation_config"]["transcription_config"]["mode"],
            "smart"
        );
        assert_eq!(
            parsed["generation_config"]["transcription_config"]["language_codes"],
            json!(["uk-UA"])
        );
        assert_eq!(
            parsed["generation_config"]["transcription_config"]["custom_vocabulary"],
            json!(["GnomeASR", "Wayland"])
        );

        let auto_body = build_request_body(&GeminiTranscriptionRequest {
            wav_bytes: &wav,
            api_key: "AIza_test",
            model: GeminiModel::GeminiTranscribe1,
            mode: GeminiMode::Verbatim,
            language: DictationLanguage::Auto,
            custom_vocabulary: "   ",
            source_text: None,
        })
        .expect("build auto request");
        let auto_parsed: Value = serde_json::from_slice(&auto_body).expect("valid json");
        let tc = &auto_parsed["generation_config"]["transcription_config"];
        assert_eq!(tc["mode"], "verbatim");
        assert!(tc.get("language_codes").is_none());
        assert!(tc.get("custom_vocabulary").is_none());
    }

    #[test]
    fn request_builder_rejects_payloads_exceeding_20mb() {
        let huge_wav = vec![0u8; 16 * 1024 * 1024];
        let err = build_request_body(&GeminiTranscriptionRequest {
            wav_bytes: &huge_wav,
            api_key: "AIza_test",
            model: GeminiModel::GeminiTranscribe1,
            mode: GeminiMode::Smart,
            language: DictationLanguage::Auto,
            custom_vocabulary: "",
            source_text: None,
        })
        .expect_err("should reject >20MB JSON");
        assert!(err.contains("20 MB"));
    }

    #[test]
    fn request_builder_encodes_source_text_and_validates_limit() {
        let wav = vec![0x52, 0x49, 0x46, 0x46, 0x01, 0x02];
        let body = build_request_body(&GeminiTranscriptionRequest {
            wav_bytes: &wav,
            api_key: "AIza_test",
            model: GeminiModel::GeminiTranscribe1,
            mode: GeminiMode::Verbatim,
            language: DictationLanguage::Ru,
            custom_vocabulary: "GnomeASR",
            source_text: Some("Original draft text."),
        })
        .expect("build voice edit request");

        let parsed: Value = serde_json::from_slice(&body).expect("valid json");
        let tc = &parsed["generation_config"]["transcription_config"];
        assert_eq!(parsed["store"], false);
        assert_eq!(
            tc["mode"],
            json!({
                "type": "smart",
                "source_text": "Original draft text."
            })
        );
        assert_eq!(tc["language_codes"], json!(["ru-RU"]));
        assert_eq!(tc["custom_vocabulary"], json!(["GnomeASR"]));

        let blank_body = build_request_body(&GeminiTranscriptionRequest {
            wav_bytes: &wav,
            api_key: "AIza_test",
            model: GeminiModel::GeminiTranscribe1,
            mode: GeminiMode::Verbatim,
            language: DictationLanguage::Auto,
            custom_vocabulary: "",
            source_text: Some("   \n\t "),
        })
        .expect("build blank source_text request");
        let blank_parsed: Value = serde_json::from_slice(&blank_body).expect("valid json");
        assert_eq!(
            blank_parsed["generation_config"]["transcription_config"]["mode"],
            "verbatim"
        );

        let oversized = "a".repeat(MAX_SOURCE_TEXT_BYTES + 1);
        let err = build_request_body(&GeminiTranscriptionRequest {
            wav_bytes: &wav,
            api_key: "AIza_test",
            model: GeminiModel::GeminiTranscribe1,
            mode: GeminiMode::Smart,
            language: DictationLanguage::Auto,
            custom_vocabulary: "",
            source_text: Some(&oversized),
        })
        .expect_err("should reject >64 KiB source_text");
        assert!(err.contains("64 KiB"));
    }

    #[test]
    fn response_decoder_extracts_trailing_model_output_and_handles_errors() {
        let ok_payload = json!({
            "id": "int_123",
            "status": "completed",
            "steps": [
                {
                    "type": "user_input",
                    "content": [{"type": "text", "text": "ignored"}]
                },
                {
                    "type": "thought",
                    "signature": "sig",
                    "summary": [{"type": "text", "text": "thinking"}]
                },
                {
                    "type": "model_output",
                    "content": [
                        {"type": "text", "text": "  Hello, "},
                        {"type": "text", "text": "world!  "}
                    ]
                }
            ]
        });
        assert_eq!(
            decode_gemini_response(200, ok_payload.to_string().as_bytes()),
            Ok("Hello, world!".to_string())
        );

        let empty_payload = json!({
            "status": "completed",
            "steps": [{"type": "model_output", "content": [{"type": "text", "text": "   "}]}]
        });
        assert!(decode_gemini_response(200, empty_payload.to_string().as_bytes()).is_err());

        let failed_payload = json!({
            "status": "failed",
            "errors": [{"code": "INVALID_ARGUMENT", "message": "Unsupported audio"}]
        });
        assert_eq!(
            decode_gemini_response(200, failed_payload.to_string().as_bytes()),
            Err("Gemini API error: Unsupported audio".to_string())
        );

        let err_401 = json!({
            "error": {"code": 401, "message": "API key not valid"}
        });
        assert_eq!(
            decode_gemini_response(401, err_401.to_string().as_bytes()),
            Err("Gemini API (401): API key not valid".to_string())
        );

        assert_eq!(
            decode_gemini_response(503, b"Service Unavailable"),
            Err("Gemini API returned HTTP 503".to_string())
        );
    }
}
