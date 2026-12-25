//! Companion Sarvam AI API clients used by `drishtibook` and `bulbul-safe eval --asr-verify`.
//!
//! Gated behind the `companion` Cargo feature (enabled by default).
//! Covers `mayura:v1` / `sarvam-translate:v1`, Document AI (`/doc-ai/v1/job/parse`),
//! `sarvam-105b-conversations`, and `saaras:v3` STT.

use crate::client::{BulbulError, DEFAULT_BASE_URL, parse_retry_after};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TranslateStyle {
    /// Code-mixed Hindi/regional speech via `mayura:v1` (`mode: "code-mixed"`).
    #[default]
    CodeMixed,
    /// Casual modern spoken register via `mayura:v1` (`mode: "modern-colloquial"`).
    ModernColloquial,
    /// Formal textbook register via `sarvam-translate:v1`.
    Formal,
}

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
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<&'a str>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentParseResult {
    pub job_id: String,
    pub pages_processed: usize,
    pub blocks_count: usize,
    pub text: String,
    pub warnings: Vec<String>,
}

#[derive(Deserialize)]
struct DocAiStartRes {
    job_id: String,
}

const BACKOFF_MS: [u64; 3] = [400, 900, 1800];

impl SarvamCompanionClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, BulbulError> {
        Self::with_base_url(api_key, DEFAULT_BASE_URL)
    }

    pub fn with_base_url(
        api_key: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Result<Self, BulbulError> {
        let key = api_key.into().trim().to_string();
        if key.is_empty() {
            return Err(BulbulError::MissingApiKey);
        }
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .gzip(true)
            .build()?;
        Ok(Self {
            http,
            api_key: key,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        })
    }

    async fn send_with_retry<F>(&self, mut build: F) -> Result<String, BulbulError>
    where
        F: FnMut(&reqwest::Client) -> reqwest::RequestBuilder,
    {
        for attempt in 0..=BACKOFF_MS.len() {
            let res = build(&self.http)
                .header("api-subscription-key", &self.api_key)
                .send()
                .await;
            match res {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    if resp.status().is_success() {
                        return Ok(resp.text().await.unwrap_or_default());
                    }
                    let wait = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(parse_retry_after)
                        .unwrap_or_else(|| {
                            Duration::from_millis(BACKOFF_MS.get(attempt).copied().unwrap_or(1800))
                        });
                    let message = resp.text().await.unwrap_or_default();
                    let retryable = matches!(status, 429 | 502 | 503 | 504);
                    if retryable && attempt < BACKOFF_MS.len() {
                        tokio::time::sleep(wait).await;
                        continue;
                    }
                    return Err(BulbulError::Api { status, message });
                }
                Err(err) if err.is_timeout() || err.is_connect() => {
                    if let Some(&delay_ms) = BACKOFF_MS.get(attempt) {
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        continue;
                    }
                    return Err(err.into());
                }
                Err(err) => return Err(err.into()),
            }
        }
        Err(BulbulError::Api {
            status: 503,
            message: "exhausted retries".to_string(),
        })
    }

    /// Translate text using `mayura:v1` or `sarvam-translate:v1`. If `mayura:v1` rejects
    /// a language pair with HTTP `400`/`422`, switches stickily to `sarvam-translate:v1`
    /// for the rest of the document.
    pub async fn translate_with_style(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
        style: TranslateStyle,
    ) -> Result<String, BulbulError> {
        if source_lang == target_lang {
            return Ok(text.to_string());
        }

        let (mut active_model, mut active_mode, max_chunk_chars) = match style {
            TranslateStyle::CodeMixed => ("mayura:v1", Some("code-mixed"), 850usize),
            TranslateStyle::ModernColloquial => ("mayura:v1", Some("modern-colloquial"), 850usize),
            TranslateStyle::Formal => ("sarvam-translate:v1", None, 1400usize),
        };

        let mut translated_parts = Vec::new();
        for para in text.split('\n') {
            let trimmed = para.trim();
            if trimmed.is_empty() {
                continue;
            }
            let chunks = split_translate_chunks(trimmed, max_chunk_chars);
            let mut para_out = Vec::new();
            for chunk in chunks {
                let res = self
                    .send_translate(&chunk, source_lang, target_lang, active_model, active_mode)
                    .await;
                let translated = match res {
                    Ok(out) => out,
                    Err(BulbulError::Api { status, .. })
                        if active_model == "mayura:v1" && matches!(status, 400 | 422) =>
                    {
                        active_model = "sarvam-translate:v1";
                        active_mode = None;
                        self.send_translate(
                            &chunk,
                            source_lang,
                            target_lang,
                            active_model,
                            active_mode,
                        )
                        .await?
                    }
                    Err(e) => return Err(e),
                };
                para_out.push(translated);
            }
            translated_parts.push(para_out.join(" "));
        }
        Ok(translated_parts.join("\n\n"))
    }

    async fn send_translate(
        &self,
        chunk: &str,
        source_lang: &str,
        target_lang: &str,
        model: &str,
        mode: Option<&str>,
    ) -> Result<String, BulbulError> {
        let url = format!("{}/translate", self.base_url);
        let body = self
            .send_with_retry(|http| {
                http.post(&url).json(&TranslateReq {
                    input: chunk,
                    source_language_code: source_lang,
                    target_language_code: target_lang,
                    model,
                    mode,
                })
            })
            .await?;
        let parsed: TranslateRes = serde_json::from_str(&body).map_err(|e| BulbulError::Api {
            status: 502,
            message: format!("translate decode error ({e})"),
        })?;
        Ok(parsed.translated_text)
    }

    pub async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<String, BulbulError> {
        self.translate_with_style(text, source_lang, target_lang, TranslateStyle::Formal)
            .await
    }

    pub async fn chat(
        &self,
        system: &str,
        prompt: &str,
        max_tokens: u32,
    ) -> Result<String, BulbulError> {
        let url = format!("{}/v1/chat/completions", self.base_url);
        let body = self
            .send_with_retry(|http| {
                http.post(&url).json(&ChatReq {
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
            })
            .await?;
        let parsed: ChatRes = serde_json::from_str(&body).map_err(|e| BulbulError::Api {
            status: 502,
            message: format!("chat decode error ({e})"),
        })?;
        Ok(parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default()
            .trim()
            .to_string())
    }

    pub async fn transcribe(
        &self,
        audio_bytes: Vec<u8>,
        filename: &str,
        mime: &str,
        language_code: Option<&str>,
    ) -> Result<TranscribeResult, BulbulError> {
        let url = format!("{}/speech-to-text", self.base_url);
        let shared = std::sync::Arc::new(audio_bytes);
        let fname = filename.to_string();
        let mime_owned = mime.to_string();
        let lang_owned = language_code.map(str::to_string);

        let body = self
            .send_with_retry(|http| {
                let part = multipart::Part::bytes((*shared).clone())
                    .file_name(fname.clone())
                    .mime_str(&mime_owned)
                    .unwrap_or_else(|_| multipart::Part::bytes((*shared).clone()));
                let mut form = multipart::Form::new()
                    .part("file", part)
                    .text("model", "saaras:v3");
                if let Some(ref lang) = lang_owned
                    && !lang.is_empty()
                    && lang != "unknown"
                {
                    form = form.text("language_code", lang.clone());
                }
                http.post(&url).multipart(form)
            })
            .await?;
        serde_json::from_str(&body).map_err(|e| BulbulError::Api {
            status: 502,
            message: format!("saaras decode error ({e})"),
        })
    }

    pub async fn parse_document(
        &self,
        bytes: Vec<u8>,
        filename: &str,
        mime: &str,
        language: &str,
    ) -> Result<DocumentParseResult, BulbulError> {
        self.parse_document_with_poll(bytes, filename, mime, language, 1200, 50)
            .await
    }

    #[doc(hidden)]
    pub async fn parse_document_with_poll(
        &self,
        bytes: Vec<u8>,
        filename: &str,
        mime: &str,
        language: &str,
        poll_interval_ms: u64,
        max_attempts: usize,
    ) -> Result<DocumentParseResult, BulbulError> {
        let file_part = multipart::Part::bytes(bytes)
            .file_name(filename.to_string())
            .mime_str(mime)?;
        let form = multipart::Form::new()
            .part("file", file_part)
            .text("language", language.to_string())
            .text("output_format", "md".to_string());

        let start_res = self
            .http
            .post(format!("{}/doc-ai/v1/job/parse", self.base_url))
            .header("api-subscription-key", &self.api_key)
            .multipart(form)
            .send()
            .await?;

        if !start_res.status().is_success() {
            let status = start_res.status().as_u16();
            let message = start_res.text().await.unwrap_or_default();
            return Err(BulbulError::Api { status, message });
        }

        let start_text = start_res.text().await.unwrap_or_default();
        let started: DocAiStartRes =
            serde_json::from_str(&start_text).map_err(|e| BulbulError::Api {
                status: 502,
                message: format!("Document AI start decode error ({e})"),
            })?;
        let job_id = started.job_id;
        let mut final_status = String::new();

        for _ in 0..max_attempts {
            if poll_interval_ms > 0 {
                tokio::time::sleep(Duration::from_millis(poll_interval_ms)).await;
            }
            let st_url = format!("{}/doc-ai/v1/job/{job_id}/status", self.base_url);
            let st_text = self.send_with_retry(|http| http.get(&st_url)).await?;
            let st_val: serde_json::Value =
                serde_json::from_str(&st_text).map_err(|e| BulbulError::Api {
                    status: 502,
                    message: format!("Document AI status decode error ({e})"),
                })?;
            let state = st_val["status"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            match state.as_str() {
                "completed" | "partially_completed" => {
                    final_status = state;
                    break;
                }
                "failed" | "rejected" => {
                    let err_detail = st_val["error"]
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| st_val["error"]["message"].as_str().map(str::to_string))
                        .or_else(|| st_val["documents"][0]["error"].as_str().map(str::to_string))
                        .unwrap_or_else(|| st_text.chars().take(240).collect());
                    return Err(BulbulError::Api {
                        status: 502,
                        message: format!("Document AI job {job_id} {state}: {err_detail}"),
                    });
                }
                _ => continue,
            }
        }

        if final_status.is_empty() {
            return Err(BulbulError::Api {
                status: 504,
                message: format!("Document AI job {job_id} timed out waiting for completion"),
            });
        }

        let res_url = format!("{}/doc-ai/v1/job/{job_id}/results", self.base_url);
        let res_text = self.send_with_retry(|http| http.get(&res_url)).await?;
        let res_val: serde_json::Value =
            serde_json::from_str(&res_text).map_err(|e| BulbulError::Api {
                status: 502,
                message: format!("Document AI results decode error ({e})"),
            })?;

        let docs = res_val["documents"]
            .as_array()
            .ok_or_else(|| BulbulError::Api {
                status: 502,
                message: format!("Document AI job {job_id} returned no documents array"),
            })?;

        let mut warnings = Vec::new();
        let mut text_blocks = Vec::new();
        let mut counted_pages = 0usize;

        for doc in docs {
            if let Some(ws) = doc["warnings"].as_array() {
                for w in ws {
                    if let Some(s) = w.as_str() {
                        warnings.push(s.to_string());
                    } else if let Some(msg) = w["message"].as_str() {
                        warnings.push(msg.to_string());
                    } else {
                        warnings.push(w.to_string());
                    }
                }
            }
            let mut pages: Vec<(usize, &serde_json::Value)> = doc["pages"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .enumerate()
                        .map(|(idx, p)| {
                            let pnum = p["page_num"].as_u64().unwrap_or(idx as u64 + 1) as usize;
                            (pnum, p)
                        })
                        .collect()
                })
                .unwrap_or_default();
            pages.sort_by_key(|(pnum, _)| *pnum);
            counted_pages += pages.len();
            for (_, page) in pages {
                let mut blocks: Vec<(usize, &str)> = page["blocks"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .enumerate()
                            .filter_map(|(idx, b)| {
                                // Skip running page chrome so headers/footers/page numbers aren't read aloud.
                                let btype =
                                    b["type"].as_str().unwrap_or_default().to_ascii_lowercase();
                                if matches!(
                                    btype.as_str(),
                                    "header"
                                        | "footer"
                                        | "page_number"
                                        | "page-header"
                                        | "page-footer"
                                ) {
                                    return None;
                                }
                                let txt = b["text"].as_str()?.trim();
                                if txt.is_empty() {
                                    return None;
                                }
                                let ord =
                                    b["reading_order"].as_u64().unwrap_or(idx as u64) as usize;
                                Some((ord, txt))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                blocks.sort_by_key(|(ord, _)| *ord);
                for (_, txt) in blocks {
                    text_blocks.push(txt.to_string());
                }
            }
        }

        let pages_processed = res_val["usage"]["pages_processed"]
            .as_u64()
            .map(|n| n as usize)
            .filter(|&p| p > 0)
            .unwrap_or(counted_pages);

        Ok(DocumentParseResult {
            job_id,
            pages_processed,
            blocks_count: text_blocks.len(),
            text: text_blocks.join("\n\n"),
            warnings,
        })
    }
}

fn split_translate_chunks(trimmed: &str, max_chunk_chars: usize) -> Vec<String> {
    let mut slice_buf = String::new();
    let mut chunks = Vec::new();
    for sentence in crate::chunker::chunk_text(
        trimmed,
        &crate::chunker::ChunkOptions {
            max_chars: max_chunk_chars,
            carry_emotion: false,
        },
    ) {
        if slice_buf.chars().count() + 1 + sentence.text.chars().count() > max_chunk_chars
            && !slice_buf.is_empty()
        {
            chunks.push(std::mem::take(&mut slice_buf));
        }
        if !slice_buf.is_empty() {
            slice_buf.push(' ');
        }
        slice_buf.push_str(&sentence.text);
    }
    if !slice_buf.is_empty() {
        chunks.push(slice_buf);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_style_defaults_to_code_mixed_and_serializes_kebab_case() {
        assert_eq!(TranslateStyle::default(), TranslateStyle::CodeMixed);
        assert_eq!(
            serde_json::to_string(&TranslateStyle::CodeMixed).unwrap(),
            "\"code-mixed\""
        );
        assert_eq!(
            serde_json::to_string(&TranslateStyle::ModernColloquial).unwrap(),
            "\"modern-colloquial\""
        );
        assert_eq!(
            serde_json::to_string(&TranslateStyle::Formal).unwrap(),
            "\"formal\""
        );
        let parsed: TranslateStyle = serde_json::from_str("\"code-mixed\"").unwrap();
        assert_eq!(parsed, TranslateStyle::CodeMixed);
    }
}
