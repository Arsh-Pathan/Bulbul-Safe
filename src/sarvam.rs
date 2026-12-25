//! Companion Sarvam AI API helpers used alongside `bulbul-safe`:
//! - `sarvam-translate:v1` (`POST /translate`)
//! - `sarvam-105b-conversations` (`POST /v1/chat/completions`)
//! - `saaras:v3` (`POST /speech-to-text`)

use crate::client::{BulbulError, DEFAULT_BASE_URL};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone)]
pub struct SarvamCompanionClient {
    http: reqwest::Client,
    api_key: String,
    base_url: String,
}

#[derive(Serialize)]
struct TranslateReq<'a> {
    input: &'a str,
    source_language_code: &'a str,
    target_language_code: &'a str,
    model: &'a str,
}

#[derive(Deserialize)]
struct TranslateRes {
    translated_text: String,
}

#[derive(Serialize)]
struct ChatMsg<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Serialize)]
struct ChatReq<'a> {
    model: &'a str,
    messages: Vec<ChatMsg<'a>>,
    max_tokens: u32,
    temperature: f32,
}

#[derive(Deserialize)]
struct ChatRes {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMsg,
}

#[derive(Deserialize)]
struct ChatChoiceMsg {
    content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscribeResult {
    pub transcript: String,
    pub language_code: Option<String>,
    pub request_id: Option<String>,
}

impl SarvamCompanionClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, BulbulError> {
        let key = api_key.into().trim().to_string();
        if key.is_empty() {
            return Err(BulbulError::MissingApiKey);
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            api_key: key,
            base_url: DEFAULT_BASE_URL.to_string(),
        })
    }

    /// Translate text cleanly into any supported Indian language via `sarvam-translate:v1`.
    /// Splits large documents into <= 1600-character paragraphs so long chapters never fail.
    pub async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<String, BulbulError> {
        if source_lang == target_lang {
            return Ok(text.to_string());
        }
        let mut translated_parts = Vec::new();
        for para in text.split('\n') {
            let trimmed = para.trim();
            if trimmed.is_empty() {
                continue;
            }
            // Keep each translate request comfortably under API limits
            let mut slice_buf = String::new();
            let mut chunks = Vec::new();
            for sentence in trimmed.split_inclusive(&['.', '!', '?', '।'][..]) {
                if slice_buf.chars().count() + sentence.chars().count() > 1400
                    && !slice_buf.is_empty()
                {
                    chunks.push(std::mem::take(&mut slice_buf));
                }
                slice_buf.push_str(sentence);
            }
            if !slice_buf.is_empty() {
                chunks.push(slice_buf);
            }

            let mut para_out = Vec::new();
            for chunk in chunks {
                let res = self
                    .http
                    .post(format!("{}/translate", self.base_url))
                    .header("api-subscription-key", &self.api_key)
                    .json(&TranslateReq {
                        input: &chunk,
                        source_language_code: source_lang,
                        target_language_code: target_lang,
                        model: "sarvam-translate:v1",
                    })
                    .send()
                    .await?;
                if !res.status().is_success() {
                    let status = res.status().as_u16();
                    let message = res.text().await.unwrap_or_default();
                    return Err(BulbulError::Api { status, message });
                }
                let parsed: TranslateRes = res.json().await?;
                if parsed
                    .translated_text
                    .contains("assuming the subject is female")
                    || parsed.translated_text.contains("'title': 'Female'")
                {
                    return Err(BulbulError::Api {
                        status: 502,
                        message: "sarvam-translate returned malformed schema output".to_string(),
                    });
                }
                para_out.push(parsed.translated_text);
            }
            translated_parts.push(para_out.join(" "));
        }
        Ok(translated_parts.join("\n\n"))
    }

    /// Fast chat completion via `sarvam-105b-conversations`.
    pub async fn chat(
        &self,
        system: &str,
        prompt: &str,
        max_tokens: u32,
    ) -> Result<String, BulbulError> {
        let res = self
            .http
            .post(format!("{}/v1/chat/completions", self.base_url))
            .header("api-subscription-key", &self.api_key)
            .json(&ChatReq {
                model: "sarvam-105b-conversations",
                messages: vec![
                    ChatMsg {
                        role: "system",
                        content: system,
                    },
                    ChatMsg {
                        role: "user",
                        content: prompt,
                    },
                ],
                max_tokens,
                temperature: 0.4,
            })
            .send()
            .await?;

        if !res.status().is_success() {
            let status = res.status().as_u16();
            let message = res.text().await.unwrap_or_default();
            return Err(BulbulError::Api { status, message });
        }
        let parsed: ChatRes = res.json().await?;
        Ok(parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default()
            .trim()
            .to_string())
    }

    /// Speech-to-text transcription via `saaras:v3`.
    pub async fn transcribe(
        &self,
        audio_bytes: Vec<u8>,
        filename: &str,
        mime: &str,
        language_code: Option<&str>,
    ) -> Result<TranscribeResult, BulbulError> {
        let file_part = multipart::Part::bytes(audio_bytes)
            .file_name(filename.to_string())
            .mime_str(mime)?;
        let mut form = multipart::Form::new()
            .part("file", file_part)
            .text("model", "saaras:v3");
        if let Some(lang) = language_code
            && !lang.is_empty()
            && lang != "unknown"
        {
            form = form.text("language_code", lang.to_string());
        }

        let res = self
            .http
            .post(format!("{}/speech-to-text", self.base_url))
            .header("api-subscription-key", &self.api_key)
            .multipart(form)
            .send()
            .await?;

        if !res.status().is_success() {
            let status = res.status().as_u16();
            let message = res.text().await.unwrap_or_default();
            return Err(BulbulError::Api { status, message });
        }
        let parsed: TranscribeResult = res.json().await?;
        Ok(parsed)
    }
}
