//! DrishtiBook: reference accessible book reader demo built on the `bulbul-safe` Rust crate.
//!
//! Also serves:
//! - `/demos`: Interactive Raw OFF vs Guarded ON A/B showcase (6 workloads)
//! - `/sandbox`: Live zero-key sanitizer, language-aware Indic normalizer, and chunker inspector
//! - `/docs`: `bulbul-safe` documentation and `GET /api/audit-evidence` 10-probe explorer
//! - `/demo`: Inline YouTube walkthrough player with MP4 download link
//! - `/api/health`, `/api/voices`, `/api/sandbox`, `/api/audit-evidence`, `/api/parse-document`,
//!   `/api/preview-voice`, `/api/narrate`, `/api/study-aid`, `/api/doubt`, `/api/prism-analyze`,
//!   `/api/dictate`, `/api/refine`

use axum::{
    Json, Router,
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, Query, State},
    http::{HeaderMap, HeaderValue, Request, StatusCode, header},
    middleware::{self, Next},
    response::{Html, Response},
    routing::{get, post},
};
use base64::Engine;
use bulbul_safe::{
    BulbulError, BulbulSafeClient, ChunkOptions, ClientConfig, PRO_SPEAKERS, RefineMode,
    RefineOptions, SUPPORTED_LANGUAGES, SanitizeOptions, SarvamCompanionClient, SpeakOptions,
    TranslateStyle, chunk_text, inspect_wav_clipping, list_voices, recommended_reader,
    sanitize_for_bulbul,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{Mutex, RwLock, Semaphore};
use tower_http::services::ServeDir;

const MAX_CHAPTER_CHARS: usize = 12_000;
const MAX_QUESTION_CHARS: usize = 2_000;
const MAX_CONTEXT_CHARS: usize = 4_000;
const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;
const MAX_UPLOAD_B64_CHARS: usize = (MAX_UPLOAD_BYTES * 4).div_ceil(3) + 4;
const MAX_NARRATE_CHUNKS: usize = 40;
const MAX_SESSION_CLIENTS: usize = 64;
const SESSION_IDLE_TTL: Duration = Duration::from_secs(15 * 60);
const DEFAULT_KEY_RATE_LIMIT_PER_MIN: usize = 30;
const DEFAULT_KEY_GLOBAL_RATE_LIMIT_PER_MIN: usize = 120;
const SANDBOX_RATE_LIMIT_PER_MIN: usize = 120;
const BYOK_NEW_SESSION_RATE_LIMIT_PER_MIN: usize = 12;
const BYOK_NEW_SESSION_GLOBAL_RATE_LIMIT_PER_MIN: usize = 30;
const MAX_RATE_BUCKETS: usize = 2048;

#[derive(Clone, Copy)]
enum TrustProxyMode {
    Auto,
    Always,
    Never,
}

fn is_private_or_loopback(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn normalize_audio_mime(
    raw: Option<&str>,
) -> Result<(&'static str, &'static str), (StatusCode, Json<Value>)> {
    let clean = raw
        .unwrap_or("audio/webm")
        .split(';')
        .next()
        .unwrap_or("audio/webm")
        .trim()
        .to_ascii_lowercase();
    match clean.as_str() {
        "audio/webm" | "video/webm" => Ok(("audio/webm", "webm")),
        "audio/wav" | "audio/wave" | "audio/x-wav" => Ok(("audio/wav", "wav")),
        "audio/mpeg" | "audio/mp3" => Ok(("audio/mpeg", "mp3")),
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" | "audio/aac" => Ok(("audio/mp4", "mp4")),
        "audio/ogg" | "audio/opus" => Ok(("audio/ogg", "ogg")),
        "audio/flac" => Ok(("audio/flac", "flac")),
        _ => Err(err_json(
            StatusCode::BAD_REQUEST,
            "Unsupported audio MIME type.",
        )),
    }
}

struct RateLimiter {
    buckets: HashMap<String, VecDeque<Instant>>,
    globals: HashMap<&'static str, VecDeque<Instant>>,
}

impl RateLimiter {
    fn new() -> Self {
        Self {
            buckets: HashMap::new(),
            globals: HashMap::new(),
        }
    }

    fn allow_bucket(q: &mut VecDeque<Instant>, now: Instant, max_per_min: usize) -> bool {
        let cutoff = Duration::from_secs(60);
        while let Some(front) = q.front() {
            if now.saturating_duration_since(*front) >= cutoff {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= max_per_min {
            return false;
        }
        q.push_back(now);
        true
    }

    fn allow(
        &mut self,
        key: &str,
        max_per_min: usize,
        global_scope: Option<(&'static str, usize)>,
    ) -> bool {
        let now = Instant::now();
        let cutoff = Duration::from_secs(60);
        if let Some((scope, cap)) = global_scope {
            let gq = self.globals.entry(scope).or_default();
            if !Self::allow_bucket(gq, now, cap) {
                return false;
            }
        }
        if self.buckets.len() > 256 {
            self.buckets.retain(|_, q| {
                q.back()
                    .is_some_and(|t| now.saturating_duration_since(*t) < cutoff)
            });
        }
        if self.buckets.len() >= MAX_RATE_BUCKETS
            && !self.buckets.contains_key(key)
            && let Some(oldest_key) = self
                .buckets
                .iter()
                .min_by_key(|(_, q)| q.back().copied().unwrap_or(now))
                .map(|(k, _)| k.clone())
        {
            self.buckets.remove(&oldest_key);
        }
        let safe_key: &str = if key.len() > 64 { &key[..64] } else { key };
        let q = self.buckets.entry(safe_key.to_string()).or_default();
        Self::allow_bucket(q, now, max_per_min)
    }
}

#[derive(Clone)]
struct CachedSession {
    bulbul: BulbulSafeClient,
    companion: SarvamCompanionClient,
    last_used: Instant,
}

struct SessionCache {
    salt: u64,
    map: HashMap<u64, CachedSession>,
    order: VecDeque<u64>,
}

impl SessionCache {
    fn new() -> Self {
        let salt = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x517cc1b727220a95);
        Self {
            salt,
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn hash_key(&self, key: &str) -> u64 {
        let mut h = DefaultHasher::new();
        self.salt.hash(&mut h);
        key.hash(&mut h);
        h.finish()
    }

    fn get(&mut self, key_hash: u64) -> Option<CachedSession> {
        let now = Instant::now();
        if let Some(entry) = self.map.get_mut(&key_hash) {
            if now.saturating_duration_since(entry.last_used) <= SESSION_IDLE_TTL {
                entry.last_used = now;
                return Some(entry.clone());
            }
            self.map.remove(&key_hash);
            self.order.retain(|k| *k != key_hash);
        }
        None
    }

    /// FIFO bounded eviction with idle TTL: never stores plaintext API keys in cache maps.
    fn insert(&mut self, key_hash: u64, mut entry: CachedSession) {
        let now = Instant::now();
        if let Some(existing) = self.map.get_mut(&key_hash) {
            existing.last_used = now;
            return;
        }
        entry.last_used = now;
        while self.order.len() >= MAX_SESSION_CLIENTS {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            }
        }
        self.order.push_back(key_hash);
        self.map.insert(key_hash, entry);
    }
}

#[derive(Clone)]
struct AppState {
    default_api_key: String,
    default_client: Option<BulbulSafeClient>,
    default_companion: Option<SarvamCompanionClient>,
    raw_http: reqwest::Client,
    raw_semaphore: Arc<Semaphore>,
    rate_limiter: Arc<Mutex<RateLimiter>>,
    session_clients: Arc<RwLock<SessionCache>>,
    static_dir: PathBuf,
    audit_evidence_path: Option<PathBuf>,
    trust_proxy_mode: TrustProxyMode,
}

impl AppState {
    fn client_ip(&self, headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
        let trust_xff = match self.trust_proxy_mode {
            TrustProxyMode::Always => true,
            TrustProxyMode::Never => false,
            TrustProxyMode::Auto => peer.is_some_and(|a| is_private_or_loopback(a.ip())),
        };
        if trust_xff
            && let Some(xff) = headers
                .get("x-forwarded-for")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.rsplit(',').next())
                .map(str::trim)
                .and_then(|s| s.parse::<std::net::IpAddr>().ok())
        {
            return xff.to_string();
        }
        peer.map(|a| a.ip().to_string())
            .unwrap_or_else(|| "local".to_string())
    }

    async fn enforce_default_key_rate_limit(
        &self,
        headers: &HeaderMap,
        peer: Option<SocketAddr>,
    ) -> Result<(), (StatusCode, Json<Value>)> {
        if self.header_key(headers).is_some() || self.default_api_key.is_empty() {
            return Ok(());
        }
        let ip = format!("d:{}", self.client_ip(headers, peer));
        let mut rl = self.rate_limiter.lock().await;
        if !rl.allow(
            &ip,
            DEFAULT_KEY_RATE_LIMIT_PER_MIN,
            Some(("default_key", DEFAULT_KEY_GLOBAL_RATE_LIMIT_PER_MIN)),
        ) {
            return Err(err_json(
                StatusCode::TOO_MANY_REQUESTS,
                "Server demo rate limit reached (30 req/min per IP, 120 req/min global). Add your own Sarvam API key via the API Key button for unlimited testing.",
            ));
        }
        Ok(())
    }

    fn header_key(&self, headers: &HeaderMap) -> Option<String> {
        headers
            .get("x-sarvam-api-key")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| {
                !s.is_empty() && s.len() <= 256 && s.bytes().all(|b| (0x21..=0x7E).contains(&b))
            })
            .map(str::to_string)
    }

    fn resolve_key(&self, headers: &HeaderMap) -> Option<String> {
        self.header_key(headers)
            .or_else(|| (!self.default_api_key.is_empty()).then(|| self.default_api_key.clone()))
    }

    async fn resolve_session(
        &self,
        headers: &HeaderMap,
        peer: Option<SocketAddr>,
    ) -> Result<CachedSession, (StatusCode, Json<Value>)> {
        if let Some(key) = self.header_key(headers) {
            if !self.default_api_key.is_empty()
                && key == self.default_api_key
                && let (Some(bulbul), Some(companion)) =
                    (self.default_client.clone(), self.default_companion.clone())
            {
                return Ok(CachedSession {
                    bulbul,
                    companion,
                    last_used: Instant::now(),
                });
            }
            let key_hash = {
                let mut guard = self.session_clients.write().await;
                let h = guard.hash_key(&key);
                if let Some(existing) = guard.get(h) {
                    return Ok(existing);
                }
                h
            };
            {
                let rl_key = format!("b:{}", self.client_ip(headers, peer));
                let mut rl = self.rate_limiter.lock().await;
                if !rl.allow(
                    &rl_key,
                    BYOK_NEW_SESSION_RATE_LIMIT_PER_MIN,
                    Some((
                        "byok_new_session",
                        BYOK_NEW_SESSION_GLOBAL_RATE_LIMIT_PER_MIN,
                    )),
                ) {
                    return Err(err_json(
                        StatusCode::TOO_MANY_REQUESTS,
                        "Too many new API key sessions created from this IP. Wait a minute and retry.",
                    ));
                }
            }
            let bulbul = BulbulSafeClient::new(ClientConfig::new(&key))
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            let companion = SarvamCompanionClient::new(&key)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            let entry = CachedSession {
                bulbul,
                companion,
                last_used: Instant::now(),
            };
            let mut guard = self.session_clients.write().await;
            if let Some(existing) = guard.get(key_hash) {
                return Ok(existing);
            }
            guard.insert(key_hash, entry.clone());
            return Ok(entry);
        }

        match (self.default_client.clone(), self.default_companion.clone()) {
            (Some(bulbul), Some(companion)) => Ok(CachedSession {
                bulbul,
                companion,
                last_used: Instant::now(),
            }),
            _ => Err(err_json(StatusCode::UNAUTHORIZED, "Missing SARVAM_API_KEY")),
        }
    }

    async fn resolve_bulbul_client(
        &self,
        headers: &HeaderMap,
        peer: Option<SocketAddr>,
    ) -> Result<BulbulSafeClient, (StatusCode, Json<Value>)> {
        Ok(self.resolve_session(headers, peer).await?.bulbul)
    }

    async fn resolve_companion(
        &self,
        headers: &HeaderMap,
        peer: Option<SocketAddr>,
    ) -> Result<SarvamCompanionClient, (StatusCode, Json<Value>)> {
        Ok(self.resolve_session(headers, peer).await?.companion)
    }
}

async fn security_headers_middleware(req: Request<Body>, next: Next) -> Response {
    let is_api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self' 'unsafe-inline' https://static.cloudflareinsights.com; style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; font-src 'self' https://fonts.gstatic.com data:; img-src 'self' data: https:; media-src 'self' blob: data:; frame-src https://www.youtube-nocookie.com https://www.youtube.com; connect-src 'self' https://cloudflareinsights.com; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
        ),
    );
    if is_api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

fn map_bulbul_status(err: &BulbulError) -> StatusCode {
    match err {
        BulbulError::MissingApiKey => StatusCode::UNAUTHORIZED,
        BulbulError::EmptyText
        | BulbulError::UnsupportedCodec(_)
        | BulbulError::InvalidParameter(_)
        | BulbulError::ChunkLimitExceeded { .. } => StatusCode::BAD_REQUEST,
        BulbulError::CircuitOpen { .. } => StatusCode::SERVICE_UNAVAILABLE,
        BulbulError::Api { status, .. } => {
            StatusCode::from_u16(*status).unwrap_or(StatusCode::BAD_GATEWAY)
        }
        _ => StatusCode::BAD_GATEWAY,
    }
}

#[derive(Deserialize)]
struct VoiceQuery {
    lang: Option<String>,
    domain: Option<String>,
    q: Option<String>,
}

#[derive(Deserialize)]
struct SandboxReq {
    text: String,
    #[serde(default = "default_max_chars")]
    max_chars: usize,
    #[serde(default = "default_true")]
    normalize_indic: bool,
    #[serde(default = "default_true")]
    normalize_textbook: bool,
    #[serde(default = "default_true")]
    carry_emotion: bool,
    #[serde(default)]
    language_code: Option<String>,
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
    #[serde(default)]
    refine: bool,
    #[serde(default)]
    refine_mode: Option<String>,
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

#[derive(Deserialize)]
struct RefineReq {
    text: String,
    #[serde(default = "default_en")]
    language_code: String,
    #[serde(default = "default_refine_mode")]
    mode: String,
    #[serde(default = "default_true")]
    strict_numbers: bool,
}

fn default_refine_mode() -> String {
    "clean-ocr".to_string()
}
#[derive(Deserialize)]
struct PrismAnalyzeReq {
    text: String,
    #[serde(default = "default_en")]
    language_code: String,
}

#[derive(Deserialize)]
struct DictateReq {
    audio_base64: String,
    audio_mime: Option<String>,
    #[serde(default = "default_en")]
    language_code: String,
    context: Option<String>,
}

#[derive(Serialize)]
struct HealthResp {
    ok: bool,
    version: &'static str,
    has_env_key: bool,
    total_pro_voices: usize,
    languages: &'static [bulbul_safe::voices::LanguageInfo],
    products: [&'static str; 8],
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
fn default_max_chars() -> usize {
    440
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

fn extract_json_object(raw: &str) -> Option<String> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    (end >= start).then(|| raw[start..=end].to_string())
}

async fn serve_route_html(
    st: &AppState,
    route: &str,
) -> Result<Html<String>, (StatusCode, String)> {
    let nested = st.static_dir.join(route).join("index.html");
    let flat = st.static_dir.join(format!("{route}.html"));
    let path = if nested.is_file() { nested } else { flat };
    tokio::fs::read_to_string(&path)
        .await
        .map(Html)
        .map_err(|_| (StatusCode::NOT_FOUND, format!("{route} page not found")))
}

async fn docs_page(State(st): State<AppState>) -> Result<Html<String>, (StatusCode, String)> {
    serve_route_html(&st, "docs").await
}

async fn demos_page(State(st): State<AppState>) -> Result<Html<String>, (StatusCode, String)> {
    serve_route_html(&st, "demos").await
}

async fn sandbox_page(State(st): State<AppState>) -> Result<Html<String>, (StatusCode, String)> {
    serve_route_html(&st, "sandbox").await
}

async fn demo_page(State(st): State<AppState>) -> Result<Html<String>, (StatusCode, String)> {
    serve_route_html(&st, "demo").await
}

fn validate_lang_code(code: &str) -> &'static str {
    SUPPORTED_LANGUAGES
        .iter()
        .find(|l| l.code.eq_ignore_ascii_case(code.trim()))
        .map(|l| l.code)
        .unwrap_or("en-IN")
}

async fn health(State(st): State<AppState>) -> Json<HealthResp> {
    Json(HealthResp {
        ok: true,
        version: env!("CARGO_PKG_VERSION"),
        has_env_key: !st.default_api_key.is_empty(),
        total_pro_voices: PRO_SPEAKERS.len(),
        languages: SUPPORTED_LANGUAGES,
        products: [
            "bulbul:v4-pro",
            "sarvam-prism",
            "token-factory (embeddinggemma-2)",
            "dictate-v1",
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

/// Live sanitizer, Indic normalizer, and Unicode chunker inspector (no API key required).
async fn sandbox(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<SandboxReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let ip = format!("s:{}", st.client_ip(&headers, Some(peer)));
    {
        let mut rl = st.rate_limiter.lock().await;
        if !rl.allow(&ip, SANDBOX_RATE_LIMIT_PER_MIN, None) {
            return Err(err_json(
                StatusCode::TOO_MANY_REQUESTS,
                "Sandbox rate limit reached (120 req/min per IP). Please pause briefly and retry.",
            ));
        }
    }
    if req.text.chars().count() > MAX_CHAPTER_CHARS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Input exceeds {MAX_CHAPTER_CHARS} character limit."),
        ));
    }
    let opts = SanitizeOptions {
        enabled: true,
        map_aliases: true,
        normalize_textbook: req.normalize_textbook,
        normalize_indic: req.normalize_indic,
        strip_all_tags: false,
        language_code: req.language_code.clone(),
    };
    let san = sanitize_for_bulbul(&req.text, &opts);
    let chunks = chunk_text(
        &san.text,
        &ChunkOptions {
            max_chars: req.max_chars.clamp(60, 2450),
            carry_emotion: req.carry_emotion,
        },
    );
    Ok(Json(json!({
        "ok": true,
        "sanitized": san,
        "chunks": chunks,
    })))
}

async fn audit_evidence(
    State(st): State<AppState>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let Some(ref path) = st.audit_evidence_path else {
        return Err(err_json(
            StatusCode::NOT_FOUND,
            "audit-evidence.json not packaged on this server.",
        ));
    };
    let raw = tokio::fs::read_to_string(path).await.map_err(|_| {
        err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load audit evidence.",
        )
    })?;
    let val: Value = serde_json::from_str(&raw).map_err(|_| {
        err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load audit evidence.",
        )
    })?;
    Ok(Json(val))
}

async fn parse_document(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<ParseDocReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;
    let started = Instant::now();
    let b64 = req.file_base64.trim();
    if b64.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Uploaded file is empty."));
    }
    if b64.len() > MAX_UPLOAD_B64_CHARS {
        return Err(err_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Document must be between 1 byte and 10 MiB.",
        ));
    }
    let clean_mime = req
        .mime_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        clean_mime.as_str(),
        "application/pdf" | "image/png" | "image/jpeg" | "image/webp"
    ) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Unsupported document MIME type. Allowed: PDF, PNG, JPEG, WebP.",
        ));
    }
    let safe_filename: String = req
        .filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("document")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(128)
        .collect();
    let safe_filename = if safe_filename.is_empty() {
        "document".to_string()
    } else {
        safe_filename
    };
    let safe_lang = validate_lang_code(&req.language);
    let companion = st.resolve_companion(&headers, Some(peer)).await?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, format!("Invalid file base64: {e}")))?;
    if bytes.is_empty() || bytes.len() > MAX_UPLOAD_BYTES {
        return Err(err_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Document must be between 1 byte and 10 MiB.",
        ));
    }

    let parsed = companion
        .parse_document(bytes, &safe_filename, &clean_mime, safe_lang)
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), format!("Document AI failed: {e}")))?;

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
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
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

    let safe_source_lang = validate_lang_code(&req.source_lang).to_string();
    let safe_target_lang = validate_lang_code(&req.target_lang).to_string();
    let planned_chunks = chunk_text(
        &working_text,
        &ChunkOptions {
            max_chars: 440,
            carry_emotion: true,
        },
    );
    if planned_chunks.len() > MAX_NARRATE_CHUNKS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!(
                "Chapter produces too many chunks ({} > max {MAX_NARRATE_CHUNKS}). Merge short paragraphs and retry.",
                planned_chunks.len()
            ),
        ));
    }

    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;
    let style = parse_translate_style(&req.translation_style);

    // Raw bypass mode (bulbul-safe: OFF) for direct side-by-side comparison
    if !req.bulbul_safe {
        let _raw_permit = st
            .raw_semaphore
            .acquire()
            .await
            .map_err(|_| err_json(StatusCode::SERVICE_UNAVAILABLE, "Raw limiter closed"))?;
        if !req.pace.is_finite() || !req.loudness.is_finite() {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "pace and loudness must be finite numbers.",
            ));
        }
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
                    err_json(StatusCode::BAD_GATEWAY, format!("Raw translate error: {e}"))
                })?;
            if !tr_res.status().is_success() {
                let code = tr_res.status().as_u16();
                let msg: String = tr_res
                    .text()
                    .await
                    .unwrap_or_default()
                    .chars()
                    .take(300)
                    .collect();
                let http_status = StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY);
                return Err((
                    http_status,
                    Json(json!({
                        "ok": false,
                        "bulbul_safe": false,
                        "raw_api_status": code,
                        "error": format!("Raw translate HTTP {code}: {msg}"),
                    })),
                ));
            }
            let tr_json: Value = tr_res.json().await.map_err(|e| {
                err_json(
                    StatusCode::BAD_GATEWAY,
                    format!("Translate JSON error: {e}"),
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
            .map(str::to_string);

        if !raw_res.status().is_success() {
            let msg: String = raw_res
                .text()
                .await
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect();
            let http_status = StatusCode::from_u16(status_code).unwrap_or(StatusCode::BAD_GATEWAY);
            return Err((
                http_status,
                Json(json!({
                    "ok": false,
                    "bulbul_safe": false,
                    "raw_api_status": status_code,
                    "error": format!("Raw bulbul:v4-pro HTTP {status_code}: {msg}"),
                })),
            ));
        }

        let payload: Value = raw_res.json().await.map_err(|e| {
            err_json(
                StatusCode::BAD_GATEWAY,
                format!("Raw JSON parse failed: {e}"),
            )
        })?;
        let audio_b64 = payload["audios"][0]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if audio_b64.is_empty() {
            return Err(err_json(
                StatusCode::BAD_GATEWAY,
                "Raw bulbul:v4-pro returned empty audio payload.",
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
            .map_err(|e| {
                err_json(
                    StatusCode::BAD_GATEWAY,
                    format!("Raw bulbul:v4-pro returned invalid audio base64: {e}"),
                )
            })?;
        let audio_bytes_len = wav_bytes.len();
        let clipping = tokio::task::spawn_blocking(move || inspect_wav_clipping(&wav_bytes).ok())
            .await
            .ok()
            .flatten();
        let req_id = payload["request_id"]
            .as_str()
            .map(str::to_string)
            .or(header_req_id);
        let request_ids: Vec<String> = req_id.into_iter().collect();
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let char_count = working_text.chars().count();

        return Ok(Json(json!({
            "ok": true,
            "bulbul_safe": false,
            "mime_type": "audio/wav",
            "audio_base64": audio_b64,
            "audio_bytes": audio_bytes_len,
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
    let should_translate = req.translate && safe_source_lang != safe_target_lang;
    if req.refine {
        let companion = st.resolve_companion(&headers, Some(peer)).await?;
        let refine_opts = RefineOptions {
            mode: RefineMode::parse(req.refine_mode.as_deref().unwrap_or("clean-ocr")),
            language_code: safe_source_lang.clone(),
            strict_numbers: true,
        };
        let refine_san_opts = SanitizeOptions {
            normalize_textbook: !should_translate && req.normalize_textbook,
            normalize_indic: !should_translate && req.normalize_textbook,
            language_code: Some(safe_source_lang.clone()),
            ..Default::default()
        };
        let refined = companion
            .refine_for_tts(&working_text, &refine_opts, &refine_san_opts)
            .await;
        if refined.used_llm {
            pre_repairs.push(format!("llm_refine ({})", refined.mode));
        } else if let Some(reason) = refined.fallback_reason {
            pre_repairs.push(format!("llm_refine_fallback ({reason})"));
        }
        working_text = refined.text;
        let post_refine_chunks = chunk_text(
            &working_text,
            &ChunkOptions {
                max_chars: 440,
                carry_emotion: true,
            },
        );
        if post_refine_chunks.len() > MAX_NARRATE_CHUNKS {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                format!(
                    "Refined text produces too many chunks ({} > max {MAX_NARRATE_CHUNKS}). Shorten the chapter and retry.",
                    post_refine_chunks.len()
                ),
            ));
        }
    }
    if should_translate {
        // Strip non-Bulbul markup before translation while preserving valid Bulbul emotion tags
        // so translate_with_style can mask and restore them across translation.
        let pre_clean = sanitize_for_bulbul(
            &working_text,
            &SanitizeOptions {
                enabled: true,
                map_aliases: true,
                normalize_textbook: false,
                normalize_indic: false,
                strip_all_tags: false,
                language_code: Some(safe_source_lang.clone()),
            },
        );
        pre_repairs.extend(pre_clean.repairs);
        if !pre_clean.text.trim().is_empty() {
            let companion = st.resolve_companion(&headers, Some(peer)).await?;
            let translated = companion
                .translate_with_style(&pre_clean.text, &safe_source_lang, &safe_target_lang, style)
                .await
                .map_err(|e| err_json(map_bulbul_status(&e), format!("Translate failed: {e}")))?;
            working_text = translated.clone();
            translated_text = Some(translated);
        }
    }

    let client = st.resolve_bulbul_client(&headers, Some(peer)).await?;
    let opts = SpeakOptions {
        model: "bulbul:v4-pro".to_string(),
        language_code: safe_target_lang.clone(),
        speaker: req.speaker.clone(),
        pace: req.pace,
        loudness: req.loudness,
        output_audio_codec: "wav".to_string(),
        max_chunks: Some(MAX_NARRATE_CHUNKS),
        use_crossfade: true,
        sanitize: SanitizeOptions {
            enabled: true,
            map_aliases: true,
            normalize_textbook: req.normalize_textbook,
            normalize_indic: req.normalize_textbook,
            strip_all_tags: false,
            language_code: Some(safe_target_lang.clone()),
        },
        ..Default::default()
    };

    let mut res = client
        .speak(&working_text, &opts, true)
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), e.to_string()))?;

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
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<PreviewVoiceReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;
    let safe_lang = validate_lang_code(&req.language_code);
    let client = st.resolve_bulbul_client(&headers, Some(peer)).await?;
    let sample = match safe_lang {
        "hi-IN" => "हेलो! मैं DrishtiBook reader हूँ। आज का chapter सुनने के लिए ready हैं?",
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
        _ => "Hello! I am DrishtiBook. Ready to read today's chapter aloud?",
    };

    let resolved_speaker = req
        .speaker
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| recommended_reader(safe_lang).to_string());

    let res = client
        .speak(
            sample,
            &SpeakOptions {
                model: "bulbul:v4-pro".to_string(),
                language_code: safe_lang.to_string(),
                speaker: Some(resolved_speaker.clone()),
                output_audio_codec: "wav".to_string(),
                ..Default::default()
            },
            false,
        )
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), e.to_string()))?;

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
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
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

    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;
    let companion = st.resolve_companion(&headers, Some(peer)).await?;
    let safe_lang = validate_lang_code(&req.language_code);
    let register_note = if req.translation_style != "formal" && safe_lang == "hi-IN" {
        " Use everyday Hinglish (Devanagari Hindi mixed with common English words like chapter, formula, concept)."
    } else if req.translation_style != "formal" {
        " Use plain everyday spoken phrasing rather than stiff textbook language."
    } else {
        ""
    };
    let sys = format!(
        "Return ONLY valid JSON without commentary: \
         {{\"summary\":[\"...\",\"...\",\"...\"],\"flashcards\":[{{\"q\":\"...\",\"a\":\"...\"}}]}}. \
         Respond in BCP-47 language '{safe_lang}'.{register_note} Stay strictly grounded in the chapter."
    );

    let raw = companion
        .chat_with_options(&sys, &req.text, 1200, 0.2, true)
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), e.to_string()))?;

    let parsed: Value = extract_json_object(&raw)
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({ "summary": [raw.trim()], "flashcards": [] }));

    Ok(Json(json!({ "ok": true, "aid": parsed })))
}

async fn doubt(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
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
    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;

    let companion = st.resolve_companion(&headers, Some(peer)).await?;
    let safe_lang = validate_lang_code(&req.language_code);
    let question = if let Some(b64) = req.audio_base64.filter(|s| !s.trim().is_empty()) {
        let trimmed_b64 = b64.trim();
        if trimmed_b64.len() > MAX_UPLOAD_B64_CHARS {
            return Err(err_json(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Audio must be between 1 byte and 10 MiB.",
            ));
        }
        let audio_bytes = base64::engine::general_purpose::STANDARD
            .decode(trimmed_b64)
            .map_err(|e| {
                err_json(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid audio base64: {e}"),
                )
            })?;
        if audio_bytes.is_empty() || audio_bytes.len() > MAX_UPLOAD_BYTES {
            return Err(err_json(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Audio must be between 1 byte and 10 MiB.",
            ));
        }
        let (mime, ext) = normalize_audio_mime(req.audio_mime.as_deref())?;
        companion
            .transcribe(audio_bytes, &format!("doubt.{ext}"), mime, Some(safe_lang))
            .await
            .map_err(|e| err_json(map_bulbul_status(&e), format!("Saaras STT failed: {e}")))?
            .transcript
    } else {
        req.question.unwrap_or_default().trim().to_string()
    };

    if question.is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "No question heard or entered.",
        ));
    }
    if question.chars().count() > MAX_QUESTION_CHARS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Question exceeds {MAX_QUESTION_CHARS} character limit."),
        ));
    }

    let para_count = req
        .chapter
        .split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .count();
    let (retrieved_context, retrieved_meta) = if para_count >= 2 {
        match companion
            .retrieve_top_passages(&req.chapter, &question, 3)
            .await
        {
            Ok(passages) if !passages.is_empty() => {
                let ctx = passages
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let meta: Vec<Value> = passages
                    .iter()
                    .map(|p| {
                        let snippet: String = p.text.chars().take(120).collect();
                        json!({
                            "index": p.index,
                            "score": ((p.score as f64) * 1000.0).round() / 1000.0,
                            "snippet": snippet,
                        })
                    })
                    .collect();
                (ctx, meta)
            }
            _ => (req.chapter.clone(), Vec::new()),
        }
    } else {
        (req.chapter.clone(), Vec::new())
    };

    let lang_name = SUPPORTED_LANGUAGES
        .iter()
        .find(|l| l.code == safe_lang)
        .map(|l| format!("{} ({})", l.name, l.code))
        .unwrap_or_else(|| safe_lang.to_string());
    let register_note = if req.translation_style != "formal" && safe_lang == "hi-IN" {
        " Use everyday Hinglish (Devanagari Hindi mixed with common English words)."
    } else {
        " Use native script and plain spoken phrasing."
    };
    let sys = format!(
        "Answer the student's question in {lang_name} strictly grounded in the chapter below.{register_note} \
         Keep it under 350 characters. No Markdown, bullets, or asterisks."
    );
    let prompt = format!("CHAPTER:\n{retrieved_context}\n\nSTUDENT QUESTION:\n{question}");

    let answer = companion
        .chat(&sys, &prompt, 450)
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), format!("LLM failed: {e}")))?;

    let tts_client = st.resolve_bulbul_client(&headers, Some(peer)).await?;
    let tts = tts_client
        .speak(
            &answer,
            &SpeakOptions {
                language_code: safe_lang.to_string(),
                speaker: req.speaker.clone(),
                pace: 0.96,
                ..Default::default()
            },
            false,
        )
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), format!("TTS failed: {e}")))?;

    let audio_b64 = base64::engine::general_purpose::STANDARD.encode(&tts.audio);
    Ok(Json(json!({
        "ok": true,
        "question": question,
        "answer": answer,
        "audio_base64": audio_b64,
        "mime_type": tts.mime_type,
        "retrieval_model": (!retrieved_meta.is_empty()).then_some("embeddinggemma-2"),
        "retrieved_passages": retrieved_meta,
        "repairs": tts.repairs,
        "warnings": tts.warnings,
        "request_ids": tts.request_ids,
    })))
}

async fn refine_text(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<RefineReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let text = req.text.trim();
    if text.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Text is empty."));
    }
    if text.chars().count() > MAX_CHAPTER_CHARS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Text exceeds {MAX_CHAPTER_CHARS} character limit."),
        ));
    }
    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;
    let safe_lang = validate_lang_code(&req.language_code);
    let companion = st.resolve_companion(&headers, Some(peer)).await?;
    let opts = RefineOptions {
        mode: RefineMode::parse(&req.mode),
        language_code: safe_lang.to_string(),
        strict_numbers: req.strict_numbers,
    };
    let san_opts = SanitizeOptions {
        language_code: Some(safe_lang.to_string()),
        ..Default::default()
    };
    let result = companion.refine_for_tts(text, &opts, &san_opts).await;
    Ok(Json(json!({
        "ok": true,
        "model": result.model,
        "mode": result.mode,
        "used_llm": result.used_llm,
        "fallback_reason": result.fallback_reason,
        "violations": result.violations,
        "original_chars": result.original_chars,
        "refined_chars": result.refined_chars,
        "refined_text": result.text,
        "latency_ms": result.latency_ms,
    })))
}

async fn prism_analyze(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<PrismAnalyzeReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let text = req.text.trim();
    if text.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Text is empty."));
    }
    if text.chars().count() > MAX_CHAPTER_CHARS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Text exceeds {MAX_CHAPTER_CHARS} character limit."),
        ));
    }
    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;
    let safe_lang = validate_lang_code(&req.language_code);
    let companion = st.resolve_companion(&headers, Some(peer)).await?;
    let analysis = companion
        .prism_analyze_tts(text, safe_lang)
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), format!("Sarvam Prism failed: {e}")))?;
    Ok(Json(json!({
        "ok": true,
        "model": "sarvam-prism",
        "analysis": analysis,
    })))
}

async fn dictate_audio(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<DictateReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let b64 = req.audio_base64.trim();
    if b64.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Audio payload is empty."));
    }
    if b64.len() > MAX_UPLOAD_B64_CHARS {
        return Err(err_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Audio must be between 1 byte and 10 MiB.",
        ));
    }
    if req
        .context
        .as_deref()
        .is_some_and(|c| c.chars().count() > MAX_CONTEXT_CHARS)
    {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Context exceeds {MAX_CONTEXT_CHARS} character limit."),
        ));
    }
    st.enforce_default_key_rate_limit(&headers, Some(peer))
        .await?;
    let audio_bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| {
            err_json(
                StatusCode::BAD_REQUEST,
                format!("Invalid audio base64: {e}"),
            )
        })?;
    if audio_bytes.is_empty() || audio_bytes.len() > MAX_UPLOAD_BYTES {
        return Err(err_json(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Audio must be between 1 byte and 10 MiB.",
        ));
    }
    let safe_lang = validate_lang_code(&req.language_code);
    let (mime, ext) = normalize_audio_mime(req.audio_mime.as_deref())?;
    let companion = st.resolve_companion(&headers, Some(peer)).await?;
    let res = companion
        .dictate(
            audio_bytes,
            &format!("dictation.{ext}"),
            mime,
            Some(safe_lang),
            req.context.as_deref(),
        )
        .await
        .map_err(|e| err_json(map_bulbul_status(&e), format!("Sarvam Dictate failed: {e}")))?;
    Ok(Json(json!({
        "ok": true,
        "text": res.text,
        "transcript": res.transcript,
        "language_code": res.language_code,
        "model": res.model,
        "request_id": res.request_id,
        "corrections": res.corrections,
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
            let next_out = PathBuf::from("web/out");
            next_out.is_dir().then_some(next_out)
        })
        .or_else(|| {
            let manifest_out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web/out");
            manifest_out.is_dir().then_some(manifest_out)
        })
        .or_else(|| {
            let local = PathBuf::from("examples/drishtibook/static");
            local.is_dir().then_some(local)
        })
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/drishtibook/static")
        });

    let audit_evidence_path = [
        PathBuf::from("/app/audit-evidence.json"),
        PathBuf::from("audit-evidence.json"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("audit-evidence.json"),
    ]
    .into_iter()
    .find(|p| p.is_file());

    let default_client = (!default_api_key.is_empty())
        .then(|| BulbulSafeClient::new(ClientConfig::new(&default_api_key)).ok())
        .flatten();
    let default_companion = (!default_api_key.is_empty())
        .then(|| SarvamCompanionClient::new(&default_api_key).ok())
        .flatten();
    let raw_http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()
        .expect("failed to build HTTP client");

    let trust_proxy_mode = match std::env::var("TRUST_PROXY_HEADERS")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("1") | Some("true") | Some("yes") => TrustProxyMode::Always,
        Some("0") | Some("false") | Some("no") => TrustProxyMode::Never,
        _ => TrustProxyMode::Auto,
    };
    let state = AppState {
        default_api_key: default_api_key.clone(),
        default_client,
        default_companion,
        raw_http,
        raw_semaphore: Arc::new(Semaphore::new(4)),
        rate_limiter: Arc::new(Mutex::new(RateLimiter::new())),
        session_clients: Arc::new(RwLock::new(SessionCache::new())),
        static_dir: static_dir.clone(),
        audit_evidence_path,
        trust_proxy_mode,
    };

    let text_routes = Router::new()
        .route("/api/sandbox", post(sandbox))
        .route("/api/preview-voice", post(preview_voice))
        .route("/api/narrate", post(narrate))
        .route("/api/study-aid", post(study_aid))
        .route("/api/prism-analyze", post(prism_analyze))
        .route("/api/refine", post(refine_text))
        .layer(DefaultBodyLimit::max(64 * 1024));

    let upload_routes = Router::new()
        .route("/api/parse-document", post(parse_document))
        .route("/api/doubt", post(doubt))
        .route("/api/dictate", post(dictate_audio))
        .layer(DefaultBodyLimit::max(15 * 1024 * 1024));

    let app = Router::new()
        .route("/docs", get(docs_page))
        .route("/docs/", get(docs_page))
        .route("/demos", get(demos_page))
        .route("/demos/", get(demos_page))
        .route("/sandbox", get(sandbox_page))
        .route("/sandbox/", get(sandbox_page))
        .route("/demo", get(demo_page))
        .route("/demo/", get(demo_page))
        .route("/api/health", get(health))
        .route("/api/voices", get(voices))
        .route("/api/audit-evidence", get(audit_evidence))
        .merge(text_routes)
        .merge(upload_routes)
        .layer(middleware::from_fn(security_headers_middleware))
        .fallback_service(ServeDir::new(&static_dir))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!(
        "\n  DrishtiBook (demo built on bulbul-safe v{})",
        env!("CARGO_PKG_VERSION")
    );
    println!("  App:     http://{addr}/");
    println!("  Demos:   http://{addr}/demos");
    println!("  Docs:    http://{addr}/docs");
    println!("  Sandbox: http://{addr}/sandbox");
    println!("  Demo:    http://{addr}/demo");
    println!(
        "  SARVAM_API_KEY: {}\n",
        if default_api_key.is_empty() {
            "not set (enter via UI)"
        } else {
            "loaded from env"
        }
    );

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind port");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("server error");
}
