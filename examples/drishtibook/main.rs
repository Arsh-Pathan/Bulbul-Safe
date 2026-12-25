//! DrishtiBook — Accessible Regional-Language Textbook & Book Reader
//! Built directly on the `bulbul-safe` Rust crate + Axum.
//!
//! Uses 5 real Sarvam AI products:
//! - `bulbul:v4-pro` (via shared `bulbul-safe` `Semaphore(4)`: sanitized, chunked, clip-checked, stitched WAV)
//! - `doc-ai` / Sarvam Vision (`POST /doc-ai/v1/job/parse`: PDF & scanned textbook OCR)
//! - `mayura:v1` (everyday Hinglish / colloquial) & `sarvam-translate:v1` (11 Indian languages + English)
//! - `sarvam-105b-conversations` (study summaries, flashcards, grounded doubt clearing)
//! - `saaras:v3` (push-to-talk voice doubt transcription)

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use base64::Engine;
use bulbul_safe::{
    BulbulSafeClient, ClientConfig, PRO_SPEAKERS, SUPPORTED_LANGUAGES, SanitizeOptions,
    SarvamCompanionClient, SpeakOptions, TranslateStyle, inspect_wav_clipping, list_voices,
    recommended_reader, sanitize_for_bulbul,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tower_http::services::ServeDir;

const MAX_CHAPTER_CHARS: usize = 12_000;
const MAX_SESSION_CLIENTS: usize = 64;

#[derive(Clone)]
struct AppState {
    default_api_key: String,
    default_client: Option<BulbulSafeClient>,
    default_companion: Option<SarvamCompanionClient>,
    raw_http: reqwest::Client,
    session_clients: Arc<RwLock<HashMap<String, BulbulSafeClient>>>,
}

impl AppState {
    fn header_key(&self, headers: &HeaderMap) -> Option<String> {
        headers
            .get("x-sarvam-api-key")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    fn resolve_key(&self, headers: &HeaderMap) -> Option<String> {
        self.header_key(headers)
            .or_else(|| (!self.default_api_key.is_empty()).then(|| self.default_api_key.clone()))
    }

    /// Return a shared `BulbulSafeClient` so concurrent HTTP requests share a single `Semaphore(4)`
    /// and a single HTTP connection pool instead of rebuilding clients per request.
    async fn resolve_bulbul_client(
        &self,
        headers: &HeaderMap,
    ) -> Result<BulbulSafeClient, (StatusCode, Json<Value>)> {
        if let Some(key) = self.header_key(headers) {
            if key == self.default_api_key
                && let Some(ref c) = self.default_client
            {
                return Ok(c.clone());
            }
            {
                let guard = self.session_clients.read().await;
                if let Some(existing) = guard.get(&key) {
                    return Ok(existing.clone());
                }
            }
            let client = BulbulSafeClient::new(ClientConfig::new(&key))
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            let mut guard = self.session_clients.write().await;
            if guard.len() >= MAX_SESSION_CLIENTS {
                guard.clear();
            }
            guard.insert(key, client.clone());
            return Ok(client);
        }

        self.default_client
            .clone()
            .ok_or_else(|| err_json(StatusCode::UNAUTHORIZED, "Missing SARVAM_API_KEY"))
    }

    fn resolve_companion(
        &self,
        headers: &HeaderMap,
    ) -> Result<SarvamCompanionClient, (StatusCode, Json<Value>)> {
        if let Some(key) = self.header_key(headers) {
            if key == self.default_api_key
                && let Some(ref c) = self.default_companion
            {
                return Ok(c.clone());
            }
            return SarvamCompanionClient::new(&key)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
        }

        self.default_companion
            .clone()
            .ok_or_else(|| err_json(StatusCode::UNAUTHORIZED, "Missing SARVAM_API_KEY"))
    }
}

#[derive(Deserialize)]
struct VoiceQuery {
    lang: Option<String>,
    domain: Option<String>,
    q: Option<String>,
}

#[derive(Deserialize)]
struct PreviewVoiceReq {
    speaker: Option<String>,
    #[serde(default = "default_en")]
    language_code: String,
}

#[derive(Deserialize)]
struct ParseDocReq {
    file_base64: String,
    #[serde(default = "default_doc_name")]
    filename: String,
    #[serde(default = "default_doc_mime")]
    mime_type: String,
    #[serde(default = "default_en")]
    language: String,
}

#[derive(Deserialize)]
struct NarrateReq {
    text: String,
    #[serde(default = "default_en")]
    source_lang: String,
    #[serde(default = "default_en")]
    target_lang: String,
    speaker: Option<String>,
    #[serde(default = "default_one")]
    pace: f32,
    #[serde(default = "default_one")]
    loudness: f32,
    #[serde(default)]
    translate: bool,
    #[serde(default = "default_true")]
    normalize_textbook: bool,
    #[serde(default = "default_style")]
    translation_style: String,
    #[serde(default = "default_true")]
    bulbul_safe: bool,
}

#[derive(Deserialize)]
struct StudyAidReq {
    text: String,
    #[serde(default = "default_en")]
    language_code: String,
    #[serde(default = "default_style")]
    translation_style: String,
}

#[derive(Deserialize)]
struct DoubtReq {
    chapter: String,
    question: Option<String>,
    audio_base64: Option<String>,
    audio_mime: Option<String>,
    #[serde(default = "default_en")]
    language_code: String,
    speaker: Option<String>,
    #[serde(default = "default_style")]
    translation_style: String,
}

#[derive(Serialize)]
struct HealthResp {
    ok: bool,
    has_env_key: bool,
    total_pro_voices: usize,
    languages: &'static [bulbul_safe::voices::LanguageInfo],
    products: [&'static str; 5],
}

fn default_en() -> String {
    "en-IN".to_string()
}
fn default_doc_name() -> String {
    "chapter.pdf".to_string()
}
fn default_doc_mime() -> String {
    "application/pdf".to_string()
}
fn default_one() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}
fn default_style() -> String {
    "hinglish".to_string()
}

fn parse_translate_style(s: &str) -> TranslateStyle {
    match s.trim().to_ascii_lowercase().as_str() {
        "formal" => TranslateStyle::Formal,
        "colloquial" | "modern-colloquial" => TranslateStyle::ModernColloquial,
        _ => TranslateStyle::CodeMixed,
    }
}

fn err_json(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "ok": false, "error": msg.into() })))
}

async fn health(State(st): State<AppState>) -> Json<HealthResp> {
    Json(HealthResp {
        ok: true,
        has_env_key: !st.default_api_key.is_empty(),
        total_pro_voices: PRO_SPEAKERS.len(),
        languages: SUPPORTED_LANGUAGES,
        products: [
            "bulbul:v4-pro",
            "doc-ai:parse",
            "mayura:v1 + sarvam-translate:v1",
            "sarvam-105b-conversations",
            "saaras:v3",
        ],
    })
}

async fn voices(Query(q): Query<VoiceQuery>) -> Json<Value> {
    let items = list_voices(q.lang.as_deref(), q.domain.as_deref(), q.q.as_deref());
    let recommended_hinglish_reader = q
        .lang
        .as_deref()
        .filter(|l| l.eq_ignore_ascii_case("hi-IN") || l.eq_ignore_ascii_case("hi"))
        .map(|_| "ishita_enhi_companion");
    Json(json!({
        "ok": true,
        "count": items.len(),
        "recommended_reader": q.lang.as_deref().map(recommended_reader),
        "recommended_hinglish_reader": recommended_hinglish_reader,
        "voices": items,
    }))
}

async fn parse_document(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ParseDocReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let started = Instant::now();
    let companion = st.resolve_companion(&headers)?;
    let b64 = req.file_base64.trim();
    if b64.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Uploaded file is empty."));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, format!("Invalid file base64: {e}")))?;
    if bytes.is_empty() || bytes.len() > 12 * 1024 * 1024 {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Document must be between 1 byte and 12 MiB.",
        ));
    }

    let parsed = companion
        .parse_document(bytes, &req.filename, &req.mime_type, &req.language)
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("Document AI failed: {e}")))?;

    Ok(Json(json!({
        "ok": true,
        "job_id": parsed.job_id,
        "pages_processed": parsed.pages_processed,
        "blocks_count": parsed.blocks_count,
        "text": parsed.text,
        "warnings": parsed.warnings,
        "total_ms": started.elapsed().as_millis() as u64,
    })))
}

async fn narrate(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NarrateReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let mut working_text = req.text.trim().to_string();
    if working_text.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Chapter text is empty."));
    }
    if working_text.chars().count() > MAX_CHAPTER_CHARS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!(
                "Chapter exceeds {MAX_CHAPTER_CHARS} character limit (got {} chars).",
                working_text.chars().count()
            ),
        ));
    }

    let style = parse_translate_style(&req.translation_style);

    // RAW / UNPROTECTED BYPASS MODE (bulbul-safe: OFF) for honest live A/B comparison
    if !req.bulbul_safe {
        let api_key = st
            .resolve_key(&headers)
            .ok_or_else(|| err_json(StatusCode::UNAUTHORIZED, "Missing SARVAM_API_KEY"))?;
        let started = Instant::now();
        let mut translated_text: Option<String> = None;

        if req.translate && req.source_lang != req.target_lang {
            let (model, mode) = match style {
                TranslateStyle::CodeMixed => ("mayura:v1", Some("code-mixed")),
                TranslateStyle::ModernColloquial => ("mayura:v1", Some("modern-colloquial")),
                TranslateStyle::Formal => ("sarvam-translate:v1", None),
            };
            let mut tr_body = json!({
                "input": working_text,
                "source_language_code": req.source_lang,
                "target_language_code": req.target_lang,
                "model": model,
            });
            if let Some(m) = mode {
                tr_body["mode"] = json!(m);
            }
            let tr_res = st
                .raw_http
                .post("https://api.sarvam.ai/translate")
                .header("api-subscription-key", &api_key)
                .json(&tr_body)
                .send()
                .await
                .map_err(|e| {
                    (
                        StatusCode::BAD_GATEWAY,
                        Json(json!({
                            "ok": false,
                            "bulbul_safe": false,
                            "error": format!("Raw translate request error: {e}"),
                        })),
                    )
                })?;
            if !tr_res.status().is_success() {
                let code = tr_res.status().as_u16();
                let msg = tr_res.text().await.unwrap_or_default();
                return Err((
                    StatusCode::BAD_GATEWAY,
                    Json(json!({
                        "ok": false,
                        "bulbul_safe": false,
                        "raw_api_status": code,
                        "error": format!("Raw translate HTTP {code}: {msg}"),
                    })),
                ));
            }
            let tr_json: Value = tr_res.json().await.map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({
                        "ok": false,
                        "bulbul_safe": false,
                        "error": format!("Raw translate JSON error: {e}"),
                    })),
                )
            })?;
            let translated = tr_json["translated_text"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if !translated.is_empty() {
                working_text = translated.clone();
                translated_text = Some(translated);
            }
        }

        let speaker = req
            .speaker
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| recommended_reader(&req.target_lang).to_string());

        let raw_res = st
            .raw_http
            .post("https://api.sarvam.ai/text-to-speech")
            .header("api-subscription-key", &api_key)
            .json(&json!({
                "text": working_text,
                "language_code": req.target_lang,
                "model": "bulbul:v4-pro",
                "speaker": speaker,
                "pace": req.pace,
                "pitch": 0.0,
                "loudness": req.loudness,
                "speech_sample_rate": 22050,
                "output_audio_codec": "wav",
            }))
            .send()
            .await
            .map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({
                        "ok": false,
                        "bulbul_safe": false,
                        "error": format!("Raw bulbul:v4-pro request error: {e}"),
                    })),
                )
            })?;

        let status_code = raw_res.status().as_u16();
        let header_req_id = raw_res
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        if !raw_res.status().is_success() {
            let msg = raw_res.text().await.unwrap_or_default();
            return Err((
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "ok": false,
                    "bulbul_safe": false,
                    "raw_api_status": status_code,
                    "error": format!("Raw bulbul:v4-pro HTTP {status_code}: {msg}"),
                })),
            ));
        }

        let payload: Value = raw_res.json().await.map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "ok": false,
                    "bulbul_safe": false,
                    "error": format!("Raw bulbul:v4-pro JSON parse failed: {e}"),
                })),
            )
        })?;

        let audio_b64 = payload["audios"][0]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if audio_b64.is_empty() {
            return Err((
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "ok": false,
                    "bulbul_safe": false,
                    "error": "Raw bulbul:v4-pro returned empty audio payload.",
                })),
            ));
        }

        let warnings: Vec<String> = payload["warnings"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let wav_bytes = base64::engine::general_purpose::STANDARD
            .decode(&audio_b64)
            .unwrap_or_default();
        let clipping = inspect_wav_clipping(&wav_bytes).ok();
        let req_id = payload["request_id"]
            .as_str()
            .map(|s| s.to_string())
            .or(header_req_id);
        let request_ids: Vec<String> = req_id.into_iter().collect();
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let char_count = working_text.chars().count();

        return Ok(Json(json!({
            "ok": true,
            "bulbul_safe": false,
            "mime_type": "audio/wav",
            "audio_base64": audio_b64,
            "audio_bytes": wav_bytes.len(),
            "sanitized_text": working_text,
            "translated_text": translated_text,
            "translation_style": req.translation_style,
            "repairs": [],
            "warnings": warnings,
            "request_ids": request_ids,
            "clipping": clipping,
            "telemetry": {
                "total_chars": char_count,
                "total_chunks": 1,
                "total_retries": 0,
                "avg_chunk_ms": elapsed_ms,
                "headroom_applied": false,
            },
            "total_ms": elapsed_ms,
            "chunks": [{
                "index": 0,
                "text": working_text,
                "chars": char_count,
                "latency_ms": elapsed_ms,
                "audio_base64": audio_b64,
            }],
        })));
    }

    let mut pre_repairs: Vec<String> = Vec::new();
    let mut translated_text: Option<String> = None;
    if req.translate && req.source_lang != req.target_lang {
        let pre_clean = sanitize_for_bulbul(
            &working_text,
            &SanitizeOptions {
                map_aliases: false,
                normalize_textbook: req.normalize_textbook,
                strip_all_tags: true,
            },
        );
        pre_repairs = pre_clean.repairs;
        let companion = st.resolve_companion(&headers)?;
        let translated = companion
            .translate_with_style(&pre_clean.text, &req.source_lang, &req.target_lang, style)
            .await
            .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("Translate failed: {e}")))?;
        working_text = translated.clone();
        translated_text = Some(translated);
    }

    let client = st.resolve_bulbul_client(&headers).await?;
    let opts = SpeakOptions {
        model: "bulbul:v4-pro".to_string(),
        language_code: req.target_lang.clone(),
        speaker: req.speaker.clone(),
        pace: req.pace,
        loudness: req.loudness,
        output_audio_codec: "wav".to_string(),
        sanitize: SanitizeOptions {
            map_aliases: true,
            normalize_textbook: req.normalize_textbook,
            strip_all_tags: false,
        },
        ..Default::default()
    };

    let mut res = client
        .speak(&working_text, &opts, true)
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, e.to_string()))?;

    for r in pre_repairs {
        if !res.repairs.contains(&r) {
            res.repairs.push(r);
        }
    }

    let audio_b64 = base64::engine::general_purpose::STANDARD.encode(&res.audio);
    Ok(Json(json!({
        "ok": true,
        "bulbul_safe": true,
        "mime_type": res.mime_type,
        "audio_base64": audio_b64,
        "audio_bytes": res.audio.len(),
        "sanitized_text": res.sanitized_text,
        "translated_text": translated_text,
        "translation_style": req.translation_style,
        "repairs": res.repairs,
        "warnings": res.warnings,
        "request_ids": res.request_ids,
        "clipping": res.clipping,
        "telemetry": res.telemetry,
        "total_ms": res.total_ms,
        "chunks": res.chunks,
    })))
}

async fn preview_voice(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PreviewVoiceReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let client = st.resolve_bulbul_client(&headers).await?;

    let sample = match req.language_code.as_str() {
        "hi-IN" => "हेलो! मैं DrishtiBook reader हूँ। आज का chapter आराम से सुनने के लिए ready हैं?",
        "mr-IN" => "नमस्कार! मी दृष्टिबुक रीडर आहे. आजचा धडा ऐकण्यासाठी तयार आहात का?",
        "ta-IN" => "வணக்கம்! நான் திருஷ்டிபுக் வாசிப்பாளர். இன்றைய பாடத்தைக் கேட்கத் தயாரா?",
        "te-IN" => "నమస్కారం! నేను దృష్టిబుక్ రీడర్ ని. ఈ రోజు పాఠం వినడానికి సిద్ధమా?",
        "kn-IN" => "ನಮಸ್ಕಾರ! ನಾನು ದೃಷ್ಟಿಬುಕ್ ರೀಡರ್. ಇಂದಿನ ಪಾಠವನ್ನು ಕೇಳಲು ಸಿದ್ಧರಿದ್ದೀರಾ?",
        "bn-IN" => "নমস্কার! আমি দৃষ্টিবুক রিডার। আজকের অধ্যায় শুনতে প্রস্তুত?",
        "as-IN" => "নমস্কাৰ! মই দৃষ্টিবুক ৰিডাৰ। আজিৰ অধ্যায় শুনিবলৈ সাজু নে?",
        "gu-IN" => "નમસ્તે! હું દૃષ્ટિબુક રીડર છું. આજનો પાઠ સાંભળવા તૈયાર છો?",
        "pa-IN" => "ਸਤ ਸ੍ਰੀ ਅਕਾਲ! ਮੈਂ ਦ੍ਰਿਸ਼ਟੀਬੁੱਕ ਰੀਡਰ ਹਾਂ। ਕੀ ਤੁਸੀਂ ਅੱਜ ਦਾ ਪਾਠ ਸੁਣਨ ਲਈ ਤਿਆਰ ਹੋ?",
        "ml-IN" => "നമസ്കാരം! ഞാൻ ദൃഷ്ടിബുക്ക് റീഡർ ആണ്. ഇന്നത്തെ പാഠം കേൾക്കാൻ തയ്യാറാണോ?",
        "od-IN" => "ନମସ୍କାର! ମୁଁ ଦୃଷ୍ଟିବୁକ୍ ରିଡର୍। ଆଜିର ଅଧ୍ୟାୟ ଶୁଣିବାକୁ ପ୍ରସ୍ତୁତ କି?",
        _ => "Hello! I am DrishtiBook. Ready to listen to today's chapter clearly and comfortably?",
    };

    let resolved_speaker = req
        .speaker
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| recommended_reader(&req.language_code).to_string());

    let opts = SpeakOptions {
        model: "bulbul:v4-pro".to_string(),
        language_code: req.language_code,
        speaker: Some(resolved_speaker.clone()),
        output_audio_codec: "wav".to_string(),
        ..Default::default()
    };

    let res = client
        .speak(sample, &opts, false)
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, e.to_string()))?;

    let audio_b64 = base64::engine::general_purpose::STANDARD.encode(&res.audio);
    Ok(Json(json!({
        "ok": true,
        "mime_type": res.mime_type,
        "audio_base64": audio_b64,
        "speaker": resolved_speaker,
        "total_ms": res.total_ms,
        "warnings": res.warnings,
        "request_ids": res.request_ids,
    })))
}

async fn study_aid(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<StudyAidReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if req.text.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Chapter text is empty."));
    }
    if req.text.chars().count() > MAX_CHAPTER_CHARS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Chapter exceeds {MAX_CHAPTER_CHARS} character limit."),
        ));
    }

    let companion = st.resolve_companion(&headers)?;
    let register_note = if req.translation_style != "formal" && req.language_code == "hi-IN" {
        " Use natural everyday Hinglish (casual conversational Hindi in Devanagari naturally mixed with everyday English words like chapter, light, mirror, formula, concept — avoid heavy shuddh/Sanskritized textbook Hindi)."
    } else if req.translation_style != "formal" {
        " Use simple, friendly everyday spoken language rather than stiff textbook phrasing."
    } else {
        ""
    };
    let sys = format!(
        "You are DrishtiBook, an accessible study assistant for print-disabled and college students. \
         Respond in the language matching BCP-47 code '{}'.{} \
         Return ONLY valid JSON without markdown fences: \
         {{\"summary\":[\"...\",\"...\",\"...\"],\"flashcards\":[{{\"q\":\"...\",\"a\":\"...\"}}]}} \
         Keep each bullet and flashcard concise, clear, and strictly grounded in the provided chapter.",
        req.language_code, register_note
    );

    let raw = companion
        .chat(&sys, &req.text, 1200)
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, e.to_string()))?;

    let cleaned = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    let parsed: Value = serde_json::from_str(cleaned).unwrap_or_else(|_| {
        json!({
            "summary": [cleaned],
            "flashcards": []
        })
    });

    Ok(Json(json!({ "ok": true, "aid": parsed })))
}

async fn doubt(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<DoubtReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if req.chapter.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Chapter text is empty."));
    }
    if req.chapter.chars().count() > MAX_CHAPTER_CHARS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Chapter exceeds {MAX_CHAPTER_CHARS} character limit."),
        ));
    }

    let companion = st.resolve_companion(&headers)?;
    let question = if let Some(b64) = req.audio_base64.filter(|s| !s.trim().is_empty()) {
        let audio_bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|e| {
                err_json(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid audio base64: {e}"),
                )
            })?;
        let mime = req.audio_mime.as_deref().unwrap_or("audio/webm");
        let ext = if mime.contains("mp4") || mime.contains("m4a") {
            "mp4"
        } else if mime.contains("wav") {
            "wav"
        } else {
            "webm"
        };
        let tr = companion
            .transcribe(
                audio_bytes,
                &format!("doubt.{ext}"),
                mime,
                Some(&req.language_code),
            )
            .await
            .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("Saaras STT failed: {e}")))?;
        tr.transcript
    } else {
        req.question.unwrap_or_default().trim().to_string()
    };

    if question.is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "No question heard or entered.",
        ));
    }

    let lang_name = SUPPORTED_LANGUAGES
        .iter()
        .find(|l| l.code == req.language_code)
        .map(|l| format!("{} ({})", l.name, l.code))
        .unwrap_or_else(|| req.language_code.clone());
    let register_note = if req.translation_style != "formal" && req.language_code == "hi-IN" {
        " Use natural everyday Hinglish (conversational Hindi in Devanagari naturally mixed with everyday English words like chapter, light, mirror, formula — avoid heavy shuddh/Sanskritized textbook Hindi)."
    } else {
        " Use native script and simple everyday spoken phrasing."
    };
    let sys = format!(
        "You are DrishtiBook, a patient, accessible teacher. Answer the student's doubt in {lang_name} \
         strictly grounded in the chapter below.{register_note} \
         Keep the answer under 350 characters. Do NOT use Markdown, bullet points, or asterisks."
    );
    let prompt = format!(
        "CHAPTER:\n{}\n\nSTUDENT QUESTION:\n{}",
        req.chapter, question
    );

    let answer = companion
        .chat(&sys, &prompt, 450)
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("LLM failed: {e}")))?;

    let tts_client = st.resolve_bulbul_client(&headers).await?;
    let tts = tts_client
        .speak(
            &answer,
            &SpeakOptions {
                language_code: req.language_code.clone(),
                speaker: req.speaker.clone(),
                pace: 0.96,
                ..Default::default()
            },
            false,
        )
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("TTS failed: {e}")))?;

    let audio_b64 = base64::engine::general_purpose::STANDARD.encode(&tts.audio);
    Ok(Json(json!({
        "ok": true,
        "question": question,
        "answer": answer,
        "audio_base64": audio_b64,
        "mime_type": tts.mime_type,
        "repairs": tts.repairs,
        "warnings": tts.warnings,
        "request_ids": tts.request_ids,
    })))
}

#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();
    let default_api_key = std::env::var("SARVAM_API_KEY")
        .unwrap_or_default()
        .trim()
        .to_string();
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3000);

    let static_dir = std::env::var("STATIC_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| {
            let local = PathBuf::from("examples/drishtibook/static");
            local.is_dir().then_some(local)
        })
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/drishtibook/static")
        });

    let default_client = if default_api_key.is_empty() {
        None
    } else {
        BulbulSafeClient::new(ClientConfig::new(&default_api_key)).ok()
    };
    let default_companion = if default_api_key.is_empty() {
        None
    } else {
        SarvamCompanionClient::new(&default_api_key).ok()
    };
    let raw_http = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .expect("failed to build HTTP client");

    let state = AppState {
        default_api_key: default_api_key.clone(),
        default_client,
        default_companion,
        raw_http,
        session_clients: Arc::new(RwLock::new(HashMap::new())),
    };

    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/voices", get(voices))
        .route("/api/parse-document", post(parse_document))
        .route("/api/preview-voice", post(preview_voice))
        .route("/api/narrate", post(narrate))
        .route("/api/study-aid", post(study_aid))
        .route("/api/doubt", post(doubt))
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .fallback_service(ServeDir::new(&static_dir))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let key_note = if default_api_key.is_empty() {
        "not set in .env (enter via API Key button)"
    } else {
        "loaded from .env"
    };
    println!("\n  DrishtiBook (powered by bulbul-safe Rust SDK)");
    println!("  Listening on  http://{addr}");
    println!("  Static dir:   {}", static_dir.display());
    println!("  SARVAM_API_KEY: {key_note}");
    println!(
        "  Products: bulbul:v4-pro | doc-ai:parse | mayura:v1 + sarvam-translate:v1 | sarvam-105b | saaras:v3\n"
    );

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind port");
    axum::serve(listener, app).await.expect("server error");
}
