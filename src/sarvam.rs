//! Companion Sarvam AI API clients used by `drishtibook` and `bulbul-safe eval --asr-verify`.
//!
//! Gated behind the `companion` Cargo feature (enabled by default).
//! Covers `mayura:v1` / `sarvam-translate:v1`, Document AI (`/doc-ai/v1/job/parse`),
//! Token Factory (`/v2/chat/completions` with `sarvam-105b-conversations` and
//! `/v2/embeddings` with `embeddinggemma-2`), Sarvam Prism (`/v2/systemone`),
//! Sarvam Dictate (`/v2/dictate`), and `saaras:v3` STT.

use crate::client::{BulbulError, DEFAULT_BASE_URL, parse_retry_after};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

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
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<serde_json::Value>,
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

/// Calibrated System-1 routing analysis returned by Sarvam Prism (`POST /v2/systemone`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrismTtsAnalysis {
    pub domain: String,
    pub domain_confidence: f64,
    pub domain_probabilities: HashMap<String, f64>,
    pub needs_stem_prob: f64,
    pub hazard_level: u8,
    pub hazard_confidence: f64,
    pub recommended_speaker: String,
    pub input_tokens: u64,
}

/// Semantic passage match ranked via Token Factory `embeddinggemma-2`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievedPassage {
    pub index: usize,
    pub score: f32,
    pub text: String,
}

/// Cleaned regional dictation result from Sarvam Dictate (`POST /v2/dictate`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictateResult {
    pub text: String,
    pub transcript: String,
    pub language_code: Option<String>,
    pub model: Option<String>,
    pub request_id: Option<String>,
    #[serde(default)]
    pub corrections: Vec<serde_json::Value>,
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let xf = x as f64;
        let yf = y as f64;
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom <= 1e-12 {
        0.0
    } else {
        (dot / denom) as f32
    }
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
                        .map(|d| d.min(Duration::from_secs(30)))
                        .unwrap_or_else(|| {
                            let base_ms = BACKOFF_MS.get(attempt).copied().unwrap_or(1800);
                            Duration::from_millis(base_ms + (attempt as u64 * 137))
                        });
                    let message: String = resp
                        .text()
                        .await
                        .unwrap_or_default()
                        .chars()
                        .take(300)
                        .collect();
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

        let normalized_text = text.replace("\r\n", "\n").replace('\r', "\n");
        let paragraphs: Vec<String> = normalized_text
            .split("\n\n")
            .map(|block| {
                block
                    .split('\n')
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|p| !p.is_empty())
            .collect();
        // Pack consecutive short paragraphs up to max_chunk_chars to prevent HTTP fan-out amplification.
        let mut packed_paras: Vec<String> = Vec::new();
        for p in paragraphs {
            if let Some(last) = packed_paras.last_mut()
                && last.chars().count() + 2 + p.chars().count() <= max_chunk_chars
            {
                last.push_str("\n\n");
                last.push_str(&p);
            } else {
                packed_paras.push(p);
            }
        }
        let mut translated_parts = Vec::new();
        for para in packed_paras {
            let trimmed = para.trim();
            if trimmed.is_empty() {
                continue;
            }
            let chunks = if trimmed.chars().count() <= max_chunk_chars {
                vec![(trimmed.to_string(), false)]
            } else {
                split_translate_chunks(trimmed, max_chunk_chars)
            };
            let mut para_out: Vec<(String, bool)> = Vec::new();
            for (chunk, ends_para) in chunks {
                // Mask valid Bulbul emotion/sound tags so translation never mutates prosody cues.
                let mut masks: Vec<String> = Vec::new();
                let masked = mask_bulbul_tags(&chunk, &mut masks);
                let res = self
                    .send_translate(&masked, source_lang, target_lang, active_model, active_mode)
                    .await;
                let translated = match res {
                    Ok(out) => out,
                    Err(BulbulError::Api { status, .. })
                        if active_model == "mayura:v1" && matches!(status, 400 | 422) =>
                    {
                        active_model = "sarvam-translate:v1";
                        active_mode = None;
                        self.send_translate(
                            &masked,
                            source_lang,
                            target_lang,
                            active_model,
                            active_mode,
                        )
                        .await?
                    }
                    Err(e) => return Err(e),
                };
                para_out.push((unmask_bulbul_tags(&translated, &masks), ends_para));
            }
            let mut joined = String::new();
            for (idx, (part, ends_para)) in para_out.iter().enumerate() {
                joined.push_str(part);
                if idx + 1 < para_out.len() {
                    joined.push_str(if *ends_para { "\n\n" } else { " " });
                }
            }
            translated_parts.push(joined);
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

    /// Call Token Factory chat completions (`POST /v2/chat/completions`) with `sarvam-105b-conversations`.
    pub async fn chat(
        &self,
        system: &str,
        prompt: &str,
        max_tokens: u32,
    ) -> Result<String, BulbulError> {
        self.chat_with_options(system, prompt, max_tokens, 0.4, false)
            .await
    }

    /// Call Token Factory chat completions with explicit temperature and optional JSON mode.
    pub async fn chat_with_options(
        &self,
        system: &str,
        prompt: &str,
        max_tokens: u32,
        temperature: f32,
        json_mode: bool,
    ) -> Result<String, BulbulError> {
        let url = format!("{}/v2/chat/completions", self.base_url);
        let response_format = json_mode.then(|| serde_json::json!({ "type": "json_object" }));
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
                    temperature,
                    response_format: response_format.clone(),
                })
            })
            .await?;
        let parsed: ChatRes = serde_json::from_str(&body).map_err(|e| BulbulError::Api {
            status: 502,
            message: format!(
                "chat decode error ({e}): {}",
                body.chars().take(200).collect::<String>()
            ),
        })?;
        let text = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default()
            .trim()
            .to_string();
        if text.is_empty() {
            return Err(BulbulError::Api {
                status: 502,
                message: format!(
                    "Token Factory chat returned empty choices/content: {}",
                    body.chars().take(240).collect::<String>()
                ),
            });
        }
        Ok(text)
    }

    /// Refine raw text for natural TTS playback using `sarvam-105b-conversations`
    /// gated by deterministic zero-hallucination and zero-tag-injection checks.
    /// Automatically falls back to deterministic `sanitize_for_bulbul` on any error or violation.
    pub async fn refine_for_tts(
        &self,
        text: &str,
        opts: &crate::refiner::RefineOptions,
        sanitize_opts: &crate::sanitizer::SanitizeOptions,
    ) -> crate::refiner::RefineResult {
        let started = Instant::now();
        let original_chars = text.chars().count();
        let fallback_san = crate::sanitizer::sanitize_for_bulbul(text, sanitize_opts);

        if text.trim().is_empty() {
            return crate::refiner::RefineResult {
                text: fallback_san.text,
                used_llm: false,
                model: "sarvam-105b-conversations",
                mode: opts.mode.as_str().to_string(),
                fallback_reason: Some("empty input".to_string()),
                violations: Vec::new(),
                original_chars,
                refined_chars: fallback_san.char_count,
                latency_ms: started.elapsed().as_millis() as u64,
            };
        }

        let system = crate::refiner::build_refine_system_prompt(opts);
        let max_tokens = ((original_chars as u32) * 2).clamp(256, 2048);

        let llm_res = self
            .chat_with_options(&system, text, max_tokens, 0.0, false)
            .await;

        match llm_res {
            Ok(candidate) => {
                let violations = crate::refiner::verify_refinement(text, &candidate, opts);
                if violations.is_empty() {
                    let final_san =
                        crate::sanitizer::sanitize_for_bulbul(&candidate, sanitize_opts);
                    let mut post_violations: Vec<crate::refiner::RefinementViolation> =
                        crate::refiner::verify_refinement(
                            &fallback_san.text,
                            &final_san.text,
                            &crate::refiner::RefineOptions {
                                strict_numbers: false,
                                ..opts.clone()
                            },
                        )
                        .into_iter()
                        .filter(|v| v.rule_id != "length_ratio_out_of_bounds")
                        .collect();
                    if !final_san.has_speakable_text && fallback_san.has_speakable_text {
                        post_violations.push(crate::refiner::RefinementViolation {
                            rule_id: "empty_output".to_string(),
                            detail: "sanitized LLM output has no speakable text".to_string(),
                        });
                    }
                    if post_violations.is_empty() {
                        crate::refiner::RefineResult {
                            refined_chars: final_san.char_count,
                            text: final_san.text,
                            used_llm: true,
                            model: "sarvam-105b-conversations",
                            mode: opts.mode.as_str().to_string(),
                            fallback_reason: None,
                            violations: post_violations,
                            original_chars,
                            latency_ms: started.elapsed().as_millis() as u64,
                        }
                    } else {
                        crate::refiner::RefineResult {
                            refined_chars: fallback_san.char_count,
                            text: fallback_san.text,
                            used_llm: false,
                            model: "sarvam-105b-conversations",
                            mode: opts.mode.as_str().to_string(),
                            fallback_reason: Some(format!(
                                "post-sanitize guardrail rejected candidate ({} violation(s))",
                                post_violations.len()
                            )),
                            violations: post_violations,
                            original_chars,
                            latency_ms: started.elapsed().as_millis() as u64,
                        }
                    }
                } else {
                    crate::refiner::RefineResult {
                        refined_chars: fallback_san.char_count,
                        text: fallback_san.text,
                        used_llm: false,
                        model: "sarvam-105b-conversations",
                        mode: opts.mode.as_str().to_string(),
                        fallback_reason: Some(format!(
                            "guardrail rejected candidate ({} violation(s))",
                            violations.len()
                        )),
                        violations,
                        original_chars,
                        latency_ms: started.elapsed().as_millis() as u64,
                    }
                }
            }
            Err(err) => crate::refiner::RefineResult {
                refined_chars: fallback_san.char_count,
                text: fallback_san.text,
                used_llm: false,
                model: "sarvam-105b-conversations",
                mode: opts.mode.as_str().to_string(),
                fallback_reason: Some(format!("LLM error: {err}")),
                violations: Vec::new(),
                original_chars,
                latency_ms: started.elapsed().as_millis() as u64,
            },
        }
    }

    /// Run calibrated System-1 routing analysis via Sarvam Prism (`POST /v2/systemone`).
    pub async fn prism_analyze_tts(
        &self,
        text: &str,
        language_code: &str,
    ) -> Result<PrismTtsAnalysis, BulbulError> {
        if text.trim().is_empty() {
            return Err(BulbulError::Api {
                status: 400,
                message: "Text for sarvam-prism analysis cannot be empty.".to_string(),
            });
        }
        let url = format!("{}/v2/systemone", self.base_url);
        let snippet: String = text.chars().take(2400).collect();
        let req_body = serde_json::json!({
            "model": "sarvam-prism",
            "state": snippet,
            "questions": {
                "domain": {
                    "type": "choice",
                    "instructions": "Pick the best voice reading style for this text.",
                    "criteria": {
                        "edtech": "Academic textbook, formulas, exam notes, or study material",
                        "audiobook": "Story, fiction, biography, or long-form narrative prose",
                        "conversational": "Casual spoken pitch, dialogue, WhatsApp note, or chat",
                        "news": "Factual announcement, receipt, bulletin, or formal report"
                    }
                },
                "has_stem": {
                    "type": "noul",
                    "instructions": "Does this text contain formulas, math symbols, science units, code, or currency amounts that benefit from spoken expansion?"
                },
                "tts_hazard": {
                    "type": "score",
                    "instructions": "How likely is raw TTS to misread markup, symbols, code, or mixed formatting in this text?",
                    "criteria": [
                        "Clean plain prose with no markup or tricky symbols",
                        "Minor abbreviations, dates, or punctuation formatting",
                        "Heavy HTML/bracket tags, formulas, URLs, currency, or code"
                    ]
                }
            }
        });
        let body = self
            .send_with_retry(|http| http.post(&url).json(&req_body))
            .await?;
        let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| BulbulError::Api {
            status: 502,
            message: format!("sarvam-prism decode error ({e})"),
        })?;
        let answers = val
            .get("answers")
            .filter(|v| v.is_object())
            .ok_or_else(|| BulbulError::Api {
                status: 502,
                message: "sarvam-prism returned unexpected schema (missing answers object)"
                    .to_string(),
            })?;
        let domain = answers["domain"]["choice"]
            .as_str()
            .unwrap_or("edtech")
            .to_ascii_lowercase();
        let domain_confidence = answers["domain"]["confidence"].as_f64().unwrap_or(0.0);
        let mut domain_probabilities = HashMap::new();
        if let Some(obj) = answers["domain"]["probabilities"].as_object() {
            for (k, v) in obj {
                if let Some(p) = v.as_f64() {
                    domain_probabilities.insert(k.clone(), p);
                }
            }
        }
        let needs_stem_prob = answers["has_stem"]["noul"].as_f64().unwrap_or(0.0);
        let hazard_level = answers["tts_hazard"]["score"]
            .as_f64()
            .map(|f| f.round().clamp(0.0, 2.0) as u8)
            .or_else(|| {
                answers["tts_hazard"]["choice"]
                    .as_str()
                    .and_then(|s| s.parse::<u8>().ok())
            })
            .unwrap_or(0);
        let hazard_confidence = answers["tts_hazard"]["confidence"].as_f64().unwrap_or(0.0);
        let input_tokens = val["usage"]["input_tokens"].as_u64().unwrap_or(0);

        let domain_candidates: &[&str] = match domain.as_str() {
            "edtech" => &["edtech", "narration", "documentary", "stories"],
            "audiobook" => &["audiobook", "stories", "narration", "drama"],
            "news" => &["news", "documentary", "narration", "formal"],
            _ => &["conversational", "conversation", "companion", "casual"],
        };
        let recommended_speaker = domain_candidates
            .iter()
            .find_map(|style_hint| {
                crate::voices::list_voices(Some(language_code), Some(style_hint), None)
                    .into_iter()
                    .next()
                    .map(|v| v.id)
            })
            .unwrap_or_else(|| crate::voices::recommended_reader(language_code).to_string());

        Ok(PrismTtsAnalysis {
            domain,
            domain_confidence,
            domain_probabilities,
            needs_stem_prob,
            hazard_level,
            hazard_confidence,
            recommended_speaker,
            input_tokens,
        })
    }

    /// Generate embeddings via Token Factory (`POST /v2/embeddings`, `embeddinggemma-2`).
    pub async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, BulbulError> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/v2/embeddings", self.base_url);
        let req_body = serde_json::json!({
            "model": "embeddinggemma-2",
            "input": inputs,
        });
        let body = self
            .send_with_retry(|http| http.post(&url).json(&req_body))
            .await?;
        let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| BulbulError::Api {
            status: 502,
            message: format!("embeddinggemma-2 decode error ({e})"),
        })?;
        let data = val["data"].as_array().ok_or_else(|| BulbulError::Api {
            status: 502,
            message: format!(
                "embeddinggemma-2 returned no data array: {}",
                body.chars().take(200).collect::<String>()
            ),
        })?;
        let mut indexed: Vec<(usize, Vec<f32>)> = Vec::with_capacity(data.len());
        for (pos, item) in data.iter().enumerate() {
            let idx = item["index"].as_u64().map(|n| n as usize).unwrap_or(pos);
            let vec: Vec<f32> = item["embedding"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|n| n.as_f64().map(|f| f as f32))
                        .collect()
                })
                .unwrap_or_default();
            indexed.push((idx, vec));
        }
        indexed.sort_by_key(|(idx, _)| *idx);
        let out: Vec<Vec<f32>> = indexed.into_iter().map(|(_, v)| v).collect();
        if out.len() != inputs.len() || out.iter().any(|v| v.is_empty()) {
            return Err(BulbulError::Api {
                status: 502,
                message: format!(
                    "embeddinggemma-2 returned {} vectors for {} inputs",
                    out.len(),
                    inputs.len()
                ),
            });
        }
        Ok(out)
    }

    /// Rank chapter paragraphs against a student question using Token Factory `embeddinggemma-2`.
    pub async fn retrieve_top_passages(
        &self,
        chapter: &str,
        question: &str,
        top_k: usize,
    ) -> Result<Vec<RetrievedPassage>, BulbulError> {
        let normalized = chapter.replace("\r\n", "\n").replace('\r', "\n");
        let mut passages: Vec<String> = Vec::new();
        for block in normalized.split("\n\n") {
            let joined = block
                .split('\n')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if joined.is_empty() {
                continue;
            }
            if joined.chars().count() <= 900 {
                passages.push(joined);
            } else {
                for ch in crate::chunker::chunk_text(
                    &joined,
                    &crate::chunker::ChunkOptions {
                        max_chars: 900,
                        carry_emotion: false,
                    },
                ) {
                    passages.push(ch.text);
                    if passages.len() >= 48 {
                        break;
                    }
                }
            }
            if passages.len() >= 48 {
                break;
            }
        }
        passages.truncate(48);
        if passages.is_empty() || top_k == 0 {
            return Ok(Vec::new());
        }
        let q_vec_res = self
            .embed(&[format!("task: search result | query: {question}")])
            .await?;
        let Some(q_vec) = q_vec_res.into_iter().next() else {
            return Ok(Vec::new());
        };
        let mut passage_vecs: Vec<Vec<f32>> = Vec::with_capacity(passages.len());
        for batch in passages.chunks(32) {
            let inputs: Vec<String> = batch
                .iter()
                .map(|p| format!("title: none | text: {p}"))
                .collect();
            let vecs = self.embed(&inputs).await?;
            passage_vecs.extend(vecs);
        }
        let mut scored: Vec<RetrievedPassage> = passages
            .into_iter()
            .enumerate()
            .filter_map(|(idx, text)| {
                let v = passage_vecs.get(idx)?;
                Some(RetrievedPassage {
                    index: idx,
                    score: cosine_similarity(&q_vec, v),
                    text,
                })
            })
            .collect();
        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored.truncate(top_k);
        Ok(scored)
    }

    /// Transcribe & clean disfluent regional speech via Sarvam Dictate (`POST /v2/dictate`).
    pub async fn dictate(
        &self,
        audio_bytes: Vec<u8>,
        filename: &str,
        mime: &str,
        language_code: Option<&str>,
        context: Option<&str>,
    ) -> Result<DictateResult, BulbulError> {
        let url = format!("{}/v2/dictate", self.base_url);
        let shared = std::sync::Arc::new(audio_bytes);
        let fname = filename.to_string();
        let mime_owned = mime.split(';').next().unwrap_or(mime).trim().to_string();
        let lang_owned = language_code.map(str::to_string);
        let ctx_owned = context.map(str::trim).filter(|s| !s.is_empty()).map(|s| {
            serde_json::json!({ "text": s.chars().take(1200).collect::<String>() }).to_string()
        });

        let body = self
            .send_with_retry(|http| {
                let base_part = multipart::Part::bytes((*shared).clone()).file_name(fname.clone());
                let part = base_part.mime_str(&mime_owned).unwrap_or_else(|_| {
                    multipart::Part::bytes((*shared).clone()).file_name(fname.clone())
                });
                let mut form = multipart::Form::new().part("file", part);
                if let Some(ref lang) = lang_owned
                    && !lang.is_empty()
                    && lang != "unknown"
                {
                    form = form.text("language_code", lang.clone());
                }
                if let Some(ref ctx) = ctx_owned {
                    form = form.text("context", ctx.clone());
                }
                http.post(&url).multipart(form)
            })
            .await?;
        let val: serde_json::Value = serde_json::from_str(&body).map_err(|e| BulbulError::Api {
            status: 502,
            message: format!("dictate decode error ({e})"),
        })?;
        let text_opt = val.get("text").and_then(serde_json::Value::as_str);
        let tx_opt = val.get("transcript").and_then(serde_json::Value::as_str);
        if text_opt.is_none() && tx_opt.is_none() {
            return Err(BulbulError::Api {
                status: 502,
                message: "dictate returned unexpected schema (missing text/transcript)".to_string(),
            });
        }
        Ok(DictateResult {
            text: text_opt.unwrap_or_default().to_string(),
            transcript: tx_opt.unwrap_or_default().to_string(),
            language_code: val["language_code"].as_str().map(str::to_string),
            model: val["model"].as_str().map(str::to_string),
            request_id: val["request_id"].as_str().map(str::to_string),
            corrections: val["corrections"].as_array().cloned().unwrap_or_default(),
        })
    }

    pub async fn transcribe(
        &self,
        audio_bytes: Vec<u8>,
        filename: &str,
        mime: &str,
        language_code: Option<&str>,
    ) -> Result<TranscribeResult, BulbulError> {
        self.transcribe_with_mode(audio_bytes, filename, mime, language_code, None)
            .await
    }

    /// Transcribe audio via `saaras:v3` with an optional mode (e.g. `"verbatim"` or `"codemix"`).
    pub async fn transcribe_with_mode(
        &self,
        audio_bytes: Vec<u8>,
        filename: &str,
        mime: &str,
        language_code: Option<&str>,
        mode: Option<&str>,
    ) -> Result<TranscribeResult, BulbulError> {
        let url = format!("{}/speech-to-text", self.base_url);
        let shared = std::sync::Arc::new(audio_bytes);
        let fname = filename.to_string();
        let mime_owned = mime.split(';').next().unwrap_or(mime).trim().to_string();
        let lang_owned = language_code.map(str::to_string);
        let mode_owned = mode.map(str::to_string);

        let body = self
            .send_with_retry(|http| {
                let part = multipart::Part::bytes((*shared).clone())
                    .file_name(fname.clone())
                    .mime_str(&mime_owned)
                    .unwrap_or_else(|_| {
                        multipart::Part::bytes((*shared).clone()).file_name(fname.clone())
                    });
                let mut form = multipart::Form::new()
                    .part("file", part)
                    .text("model", "saaras:v3");
                if let Some(ref lang) = lang_owned
                    && !lang.is_empty()
                    && lang != "unknown"
                {
                    form = form.text("language_code", lang.clone());
                }
                if let Some(ref m) = mode_owned
                    && !m.trim().is_empty()
                {
                    form = form.text("mode", m.trim().to_string());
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
        let shared = std::sync::Arc::new(bytes);
        let fname = filename.to_string();
        let mime_owned = mime.split(';').next().unwrap_or(mime).trim().to_string();
        let lang_owned = language.to_string();
        let parse_url = format!("{}/doc-ai/v1/job/parse", self.base_url);
        let start_text = self
            .send_with_retry(|http| {
                let part = multipart::Part::bytes((*shared).clone())
                    .file_name(fname.clone())
                    .mime_str(&mime_owned)
                    .unwrap_or_else(|_| {
                        multipart::Part::bytes((*shared).clone()).file_name(fname.clone())
                    });
                let form = multipart::Form::new()
                    .part("file", part)
                    .text("language", lang_owned.clone())
                    .text("output_format", "md".to_string());
                http.post(&parse_url).multipart(form)
            })
            .await?;
        let started: DocAiStartRes =
            serde_json::from_str(&start_text).map_err(|e| BulbulError::Api {
                status: 502,
                message: format!("Document AI start decode error ({e})"),
            })?;
        let job_id = started.job_id;
        if job_id.is_empty()
            || !job_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(BulbulError::Api {
                status: 502,
                message: "Document AI returned malformed job_id".to_string(),
            });
        }
        let mut final_status = String::new();
        let deadline = Instant::now() + Duration::from_secs(75);

        for _ in 0..max_attempts {
            if Instant::now() >= deadline {
                break;
            }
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
                "failed" | "rejected" | "cancelled" | "expired" | "error" => {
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

fn mask_bulbul_tags(input: &str, masks: &mut Vec<String>) -> String {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = R.get_or_init(|| {
        regex::Regex::new(
            r"</?(?:happy|sad|angry|fear|confused|lust|whisper|shout)>|\[(?:LAUGH|CRY|SIGH|COUGH)\]",
        )
        .unwrap()
    });
    re.replace_all(input, |caps: &regex::Captures| {
        let idx = masks.len();
        masks.push(caps[0].to_string());
        format!("__BTAG_{idx}__")
    })
    .into_owned()
}

fn unmask_bulbul_tags(input: &str, masks: &[String]) -> String {
    if masks.is_empty() {
        return input.to_string();
    }
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = R.get_or_init(|| {
        regex::Regex::new(
            r"(?i)_{0,2}\s*btag\s*_?\s*([0-9\u{0966}-\u{096F}\u{09E6}-\u{09EF}\u{0A66}-\u{0A6F}\u{0AE6}-\u{0AEF}\u{0B66}-\u{0B6F}\u{0BE6}-\u{0BEF}\u{0C66}-\u{0C6F}\u{0CE6}-\u{0CEF}\u{0D66}-\u{0D6F}]+)\s*_{0,2}",
        )
        .unwrap()
    });
    re.replace_all(input, |caps: &regex::Captures| {
        let idx_str = crate::refiner::fold_indic_digits(&caps[1]);
        if let Ok(idx) = idx_str.parse::<usize>()
            && let Some(tag) = masks.get(idx)
        {
            return tag.clone();
        }
        String::new()
    })
    .into_owned()
}

fn split_translate_chunks(trimmed: &str, max_chunk_chars: usize) -> Vec<(String, bool)> {
    let mut slice_buf = String::new();
    let mut chunks = Vec::new();
    let mut prev_was_para = false;
    for sentence in crate::chunker::chunk_text(
        trimmed,
        &crate::chunker::ChunkOptions {
            max_chars: max_chunk_chars,
            carry_emotion: false,
        },
    ) {
        let sep = if prev_was_para { "\n\n" } else { " " };
        if slice_buf.chars().count() + sep.len() + sentence.text.chars().count() > max_chunk_chars
            && !slice_buf.is_empty()
        {
            chunks.push((std::mem::take(&mut slice_buf), prev_was_para));
        }
        if !slice_buf.is_empty() {
            slice_buf.push_str(sep);
        }
        slice_buf.push_str(&sentence.text);
        prev_was_para = sentence.boundary == crate::chunker::BoundaryKind::Paragraph;
    }
    if !slice_buf.is_empty() {
        chunks.push((slice_buf, false));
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

    #[test]
    fn masks_and_restores_bulbul_tags_around_translation() {
        let mut masks = Vec::new();
        let masked = mask_bulbul_tags("<whisper>Hello world.</whisper> [LAUGH]", &mut masks);
        assert!(!masked.contains("<whisper>"));
        assert!(!masked.contains("[LAUGH]"));
        let restored = unmask_bulbul_tags(&masked, &masks);
        assert_eq!(restored, "<whisper>Hello world.</whisper> [LAUGH]");
    }
}
