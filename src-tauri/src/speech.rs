//! Dictation: the recording from the composer goes to the user's own speech-to-text server
//! (OpenAI's `/audio/transcriptions`: Speaches, LocalAI, vLLM…, or whisper.cpp's `/inference`).
//! Reading aloud needs no backend: the window uses the voices installed in the system.

use crate::client::normalize_api_base;
use crate::config::AppSettings;
use base64::Engine;
use std::time::Duration;

/// A long recording on a slow computer takes a while.
const TIMEOUT: Duration = Duration::from_secs(600);
/// The name OpenAI-compatible servers accept when they have one model.
const DEFAULT_MODEL: &str = "whisper-1";

/// The key of the chat server goes along only when the speech server is the same one.
fn key_for(settings: &AppSettings) -> Option<&str> {
    let origin = |u: &str| url::Url::parse(&normalize_api_base(u)).ok().map(|u| u.origin());
    let same = origin(&settings.speech_url).is_some_and(|o| origin(&settings.api_base) == Some(o));
    (same && !settings.api_key.is_empty()).then_some(settings.api_key.as_str())
}

/// The text of a WAV recording (base64).
pub async fn transcribe(settings: &AppSettings, audio: &str) -> Result<String, String> {
    if settings.speech_url.trim().is_empty() {
        return Err(tr!("speech.no-server"));
    }
    let wav = base64::engine::general_purpose::STANDARD.decode(audio).map_err(|e| e.to_string())?;
    let http = reqwest::ClientBuilder::new()
        .no_proxy()
        .connect_timeout(crate::client::CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?;
    let base = normalize_api_base(&settings.speech_url);
    let root = base.trim_end_matches("/v1");
    let mut not_found = String::new();
    // whisper.cpp's server has its own path and takes "auto" for an unknown language.
    for (url, any_language) in
        [(format!("{base}/audio/transcriptions"), None), (format!("{root}/inference"), Some("auto"))]
    {
        let model = Some(settings.speech_model.trim()).filter(|m| !m.is_empty()).unwrap_or(DEFAULT_MODEL);
        let language = Some(settings.speech_language.trim()).filter(|l| !l.is_empty()).or(any_language);
        let file = reqwest::multipart::Part::bytes(wav.clone()).file_name("speech.wav");
        let file = file.mime_str("audio/wav").map_err(|e| e.to_string())?;
        let mut form = reqwest::multipart::Form::new()
            .part("file", file)
            .text("model", model.to_string())
            .text("response_format", "json");
        if let Some(language) = language {
            form = form.text("language", language.to_string());
        }
        let mut req = http.post(&url).multipart(form);
        if let Some(key) = key_for(settings) {
            req = req.bearer_auth(key);
        }
        let res = req.send().await.map_err(|e| tr!("speech.no-connection", url = settings.speech_url, e))?;
        let status = res.status();
        let body = res.text().await.map_err(|e| e.to_string())?;
        if matches!(status.as_u16(), 404 | 405) {
            not_found = url;
            continue;
        }
        let answer: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        return match answer["text"].as_str() {
            Some(text) if status.is_success() => Ok(text.split_whitespace().collect::<Vec<_>>().join(" ")),
            _ => {
                let said = answer["error"]["message"].as_str().or(answer["error"].as_str()).unwrap_or(&body);
                let said: String = said.chars().take(200).collect();
                Err(tr!("speech.failed", e = format!("HTTP {} {said}", status.as_u16())))
            }
        };
    }
    Err(tr!("speech.failed", e = format!("HTTP 404 {not_found}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn settings(url: String) -> AppSettings {
        AppSettings {
            speech_url: url,
            api_base: "http://127.0.0.1:9/v1".into(),
            api_key: "tajny".into(),
            ..Default::default()
        }
    }

    fn wav() -> String {
        base64::engine::general_purpose::STANDARD.encode(b"RIFF....WAVE")
    }

    #[tokio::test]
    async fn a_recording_becomes_text_and_the_chat_key_stays_home() {
        let srv = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/audio/transcriptions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "text": " Dodaj test\n do  koszyka. " })))
            .mount(&srv)
            .await;
        let mut s = settings(srv.uri());
        s.speech_language = "pl".into();
        assert_eq!(transcribe(&s, &wav()).await.unwrap(), "Dodaj test do koszyka.");
        let sent = &srv.received_requests().await.unwrap()[0];
        assert!(sent.headers.get("authorization").is_none(), "another server");
        let body = String::from_utf8_lossy(&sent.body).to_string();
        for part in ["name=\"language\"\r\n\r\npl", "name=\"model\"\r\n\r\nwhisper-1", "filename=\"speech.wav\""] {
            assert!(body.contains(part), "{part}: {body}");
        }
        // The same server as the chat: its key is needed.
        s.api_base = format!("{}/v1", srv.uri());
        transcribe(&s, &wav()).await.unwrap();
        let sent = &srv.received_requests().await.unwrap()[1];
        assert_eq!(sent.headers.get("authorization").unwrap(), "Bearer tajny");
    }

    #[tokio::test]
    async fn the_whisper_cpp_server_works_too() {
        let srv = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/inference"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "text": "Cześć" })))
            .mount(&srv)
            .await;
        assert_eq!(transcribe(&settings(srv.uri()), &wav()).await.unwrap(), "Cześć");
        let sent = srv.received_requests().await.unwrap();
        assert!(String::from_utf8_lossy(&sent[1].body).contains("name=\"language\"\r\n\r\nauto"));
    }

    #[tokio::test]
    async fn problems_are_named() {
        assert_eq!(transcribe(&settings(String::new()), &wav()).await, Err(tr!("speech.no-server")));
        let srv = MockServer::start().await;
        let none = transcribe(&settings(srv.uri()), &wav()).await.unwrap_err();
        assert!(none.contains("404"), "{none}");
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "error": { "message": "brak modelu" } })))
            .mount(&srv)
            .await;
        assert!(transcribe(&settings(srv.uri()), &wav()).await.unwrap_err().contains("brak modelu"));
    }
}
