//! Guarded async client for Sarvam AI `bulbul:v4-pro` and `bulbul:v4-flash` TTS.
//!
//! Features:
//! - AIMD adaptive concurrency limiter (`min=1`, initial `4`) with shared cooldown
//!   so retries never hold a concurrency slot while sleeping
//! - Full-jitter exponential backoff honoring RFC 9110 `Retry-After` (seconds or HTTP-date)
//! - Three-state circuit breaker (`Closed` / `Open` / `HalfOpen`) over transient failures
//! - `tokio::task::JoinSet` orchestration that cancels sibling chunks on first error
//! - Model-aware limits (`bulbul:v4-pro`: 500 chars, `bulbul:v4-flash`: 2500 chars)
//! - Broadcast DSP stitching (edge-trim, zero-crossing Hann crossfades, BS.1770-4 LUFS,
//!   4x oversampled true-peak ceiling) and `p50`/`p95`/`p99` TTFB/latency/RTF telemetry

use crate::chunker::{BoundaryKind, ChunkOptions, chunk_text};
use crate::dsp::{CrossfadeConfig, apply_loudness_and_true_peak, stitch_pcm_crossfade};
use crate::eval::percentile;
use crate::sanitizer::{SanitizeOptions, sanitize_for_bulbul};
use crate::voices::{is_valid_pro_speaker, recommended_reader};
use crate::wav::{
    ClippingReport, WavError, apply_headroom_ceiling, inspect_wav_clipping, stitch_wav_buffers,
};
use base64::Engine;
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use tokio::sync::Notify;
use tokio::task::JoinSet;

pub const DEFAULT_BASE_URL: &str = "https://api.sarvam.ai";

#[derive(Debug, Error)]
pub enum BulbulError {
    #[error("missing SARVAM_API_KEY")]
    MissingApiKey,
    #[error("input text is empty after sanitization")]
    EmptyText,
    #[error("unsupported audio codec '{0}'; expected wav, mp3, flac, aac, or opus")]
    UnsupportedCodec(String),
    #[error("invalid numeric parameter '{0}' (must be finite)")]
    InvalidParameter(&'static str),
    #[error("circuit breaker open; retry after {retry_after_ms} ms")]
    CircuitOpen { retry_after_ms: u64 },
    #[error("empty audio payload returned by API")]
    EmptyAudio,
    #[error("input produced {actual} chunks (max allowed: {limit})")]
    ChunkLimitExceeded { actual: usize, limit: usize },
    #[error("HTTP {status}: {message}")]
    Api { status: u16, message: String },
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("WAV error: {0}")]
    Wav(#[from] WavError),
    #[error("background synthesis task failed: {0}")]
    TaskJoin(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiMode {
    Rest,
    Stream,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Debug, Clone, Copy)]
pub struct ModelSpec {
    pub api_char_limit: usize,
    pub recommended_chunk_chars: usize,
    pub enforces_pro_speaker_list: bool,
    pub routes_assamese_via_bn: bool,
}

impl ModelSpec {
    pub fn for_model(model: &str) -> Self {
        match model {
            "bulbul:v4-flash" => Self {
                api_char_limit: 2500,
                recommended_chunk_chars: 1800,
                enforces_pro_speaker_list: false,
                routes_assamese_via_bn: false,
            },
            "bulbul:v3" | "bulbul:v2" => Self {
                api_char_limit: 1500,
                recommended_chunk_chars: 1200,
                enforces_pro_speaker_list: false,
                routes_assamese_via_bn: false,
            },
            _ => Self {
                api_char_limit: 500,
                recommended_chunk_chars: 440,
                enforces_pro_speaker_list: true,
                routes_assamese_via_bn: true,
            },
        }
    }

    /// Resolve effective chunk ceiling: uses model-specific recommended size when caller
    /// leaves `requested_max_chars` at the default `440`, clamped below the hard API limit.
    pub fn effective_chunk_chars(&self, requested_max_chars: usize) -> usize {
        let base = if requested_max_chars == 440 {
            self.recommended_chunk_chars
        } else {
            requested_max_chars
        };
        base.min(self.api_char_limit.saturating_sub(15))
    }
}

#[derive(Clone)]
pub struct ClientConfig {
    pub api_key: String,
    pub base_url: String,
    /// Initial and maximum in-flight concurrency bound (AIMD adapts between `1..=max_in_flight`).
    pub max_in_flight: usize,
    pub min_in_flight: usize,
    pub max_retries: usize,
    pub timeout: Duration,
    pub connect_timeout: Duration,
    /// Upper clamp for `loudness` when `clamp_loudness` is true.
    /// Note: sample-tested at 1.0 (0 clips) and 2.5 (70 clips) in `audit-evidence.json`.
    pub max_safe_loudness: f32,
    pub clamp_loudness: bool,
    /// RTT threshold (ms) below which AIMD grows concurrency by +1 per epoch.
    pub aimd_target_rtt_ms: u64,
    /// Sliding window size and failure fraction threshold for the circuit breaker.
    pub circuit_window: usize,
    pub circuit_failure_rate: f64,
    pub circuit_cooldown: Duration,
}

impl std::fmt::Debug for ClientConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientConfig")
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .field("max_in_flight", &self.max_in_flight)
            .field("min_in_flight", &self.min_in_flight)
            .field("max_retries", &self.max_retries)
            .field("timeout", &self.timeout)
            .field("connect_timeout", &self.connect_timeout)
            .field("max_safe_loudness", &self.max_safe_loudness)
            .field("clamp_loudness", &self.clamp_loudness)
            .field("aimd_target_rtt_ms", &self.aimd_target_rtt_ms)
            .field("circuit_window", &self.circuit_window)
            .field("circuit_failure_rate", &self.circuit_failure_rate)
            .field("circuit_cooldown", &self.circuit_cooldown)
            .finish()
    }
}

impl ClientConfig {
    pub fn from_env() -> Result<Self, BulbulError> {
        let _ = dotenvy::dotenv();
        let api_key = std::env::var("SARVAM_API_KEY")
            .unwrap_or_default()
            .trim()
            .to_string();
        if api_key.is_empty() {
            return Err(BulbulError::MissingApiKey);
        }
        Ok(Self::new(api_key))
    }

    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into().trim().to_string(),
            base_url: DEFAULT_BASE_URL.to_string(),
            max_in_flight: 4,
            min_in_flight: 1,
            max_retries: 3,
            timeout: Duration::from_secs(90),
            connect_timeout: Duration::from_secs(10),
            max_safe_loudness: 1.5,
            clamp_loudness: true,
            aimd_target_rtt_ms: 4_000,
            circuit_window: 20,
            circuit_failure_rate: 0.50,
            circuit_cooldown: Duration::from_secs(15),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SpeakOptions {
    pub model: String,
    pub mode: ApiMode,
    pub language_code: String,
    pub speaker: Option<String>,
    pub pace: f32,
    pub pitch: f32,
    pub loudness: f32,
    pub speech_sample_rate: u32,
    pub output_audio_codec: String,
    pub output_audio_bitrate: Option<String>,
    pub dict_id: Option<String>,
    /// Optional fixed pause override in seconds (`0` uses punctuation-aware pauses when `pause_override_sec` is `None`).
    pub pause_sec: f64,
    /// Explicit pause override: `Some(0.0)` triggers direct 15 ms Hann overlap-add crossfade;
    /// `None` uses punctuation-aware pauses (or legacy `pause_sec > 0.0`).
    pub pause_override_sec: Option<f64>,
    /// Optional pass-through for Sarvam's server-side `enable_preprocessing` flag.
    pub enable_preprocessing: Option<bool>,
    pub max_chars: usize,
    /// Optional hard cap on synthesized chunk count (enforced after sanitization & expansion).
    pub max_chunks: Option<usize>,
    pub sanitize: SanitizeOptions,
    pub carry_emotion: bool,
    /// Use edge-silence trimming + zero-crossing / Hann crossfade stitching for WAVs.
    pub use_crossfade: bool,
    /// Optional BS.1770-4 integrated loudness target (e.g. `Some(-16.0)` or `Some(-18.0)`).
    pub target_lufs: Option<f64>,
    /// Attenuate output peaks exceeding `headroom_ceiling_dbfs` (dBTP when DSP enabled).
    pub normalize_headroom: bool,
    pub headroom_ceiling_dbfs: f64,
}

impl Default for SpeakOptions {
    fn default() -> Self {
        Self {
            model: "bulbul:v4-pro".to_string(),
            mode: ApiMode::Rest,
            language_code: "en-IN".to_string(),
            speaker: None,
            pace: 1.0,
            pitch: 0.0,
            loudness: 1.0,
            speech_sample_rate: 22050,
            output_audio_codec: "wav".to_string(),
            output_audio_bitrate: None,
            dict_id: None,
            pause_sec: 0.0,
            pause_override_sec: None,
            enable_preprocessing: None,
            max_chars: 440,
            max_chunks: None,
            sanitize: SanitizeOptions::default(),
            carry_emotion: true,
            use_crossfade: true,
            target_lufs: None,
            normalize_headroom: true,
            headroom_ceiling_dbfs: -0.8,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TtsPayload {
    pub text: String,
    pub language_code: String,
    pub model: String,
    pub speaker: String,
    pub pace: f32,
    pub pitch: f32,
    pub loudness: f32,
    pub speech_sample_rate: u32,
    pub output_audio_codec: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_audio_bitrate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dict_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_preprocessing: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct PreparedRequest {
    pub mode: ApiMode,
    pub payload: TtsPayload,
    pub guards: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChunkReport {
    pub index: usize,
    pub text: String,
    pub chars: usize,
    pub emotion: String,
    pub headers_ms: u64,
    pub first_chunk_ms: u64,
    pub latency_ms: u64,
    pub audio_bytes: usize,
    pub rtf: f64,
    pub request_id: Option<String>,
    pub warnings: Vec<String>,
    pub retries: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelemetrySummary {
    pub total_chars: usize,
    pub total_chunks: usize,
    pub total_retries: usize,
    pub total_audio_bytes: usize,
    pub max_in_flight: usize,
    pub aimd_final_limit: usize,
    pub circuit_state: CircuitState,
    pub avg_chunk_ms: u64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub ttfb_p50_ms: f64,
    pub ttfb_p95_ms: f64,
    pub rtf_p50: f64,
    pub rtf_p95: f64,
    pub headroom_applied: bool,
}

#[derive(Debug, Clone)]
pub struct SpeakResult {
    pub audio: Vec<u8>,
    pub mime_type: String,
    pub sanitized_text: String,
    pub repairs: Vec<String>,
    pub warnings: Vec<String>,
    pub request_ids: Vec<String>,
    pub clipping: Option<ClippingReport>,
    pub telemetry: TelemetrySummary,
    pub total_ms: u64,
    pub chunks: Vec<ChunkReport>,
}

fn re_dict_id() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^p_[A-Za-z0-9]{4,}$").unwrap())
}

#[derive(Deserialize)]
struct RestTtsResponse {
    request_id: Option<String>,
    audios: Vec<String>,
    warnings: Option<Vec<String>>,
}

struct ResilienceState {
    in_flight: usize,
    limit: usize,
    min_limit: usize,
    max_limit: usize,
    good_streak: usize,
    cooldown_until: Option<Instant>,
    circuit_state: CircuitState,
    circuit_epoch: u64,
    circuit_open_until: Option<Instant>,
    half_open_in_flight: bool,
    half_open_ok: usize,
    outcomes: VecDeque<bool>,
    window: usize,
    failure_rate: f64,
    circuit_cooldown: Duration,
}

impl ResilienceState {
    fn new(cfg: &ClientConfig) -> Self {
        let max_limit = cfg.max_in_flight.max(1);
        let min_limit = cfg.min_in_flight.clamp(1, max_limit);
        Self {
            in_flight: 0,
            limit: max_limit,
            min_limit,
            max_limit,
            good_streak: 0,
            cooldown_until: None,
            circuit_state: CircuitState::Closed,
            circuit_epoch: 0,
            circuit_open_until: None,
            half_open_in_flight: false,
            half_open_ok: 0,
            outcomes: VecDeque::with_capacity(cfg.circuit_window.max(4)),
            window: cfg.circuit_window.max(4),
            failure_rate: cfg.circuit_failure_rate.clamp(0.1, 1.0),
            circuit_cooldown: cfg.circuit_cooldown,
        }
    }

    fn check_circuit(&mut self) -> Result<(), BulbulError> {
        let now = Instant::now();
        match self.circuit_state {
            CircuitState::Closed => Ok(()),
            CircuitState::Open => {
                if let Some(until) = self.circuit_open_until
                    && now < until
                {
                    return Err(BulbulError::CircuitOpen {
                        retry_after_ms: (until - now).as_millis() as u64,
                    });
                }
                self.circuit_state = CircuitState::HalfOpen;
                self.half_open_in_flight = false;
                self.half_open_ok = 0;
                Ok(())
            }
            CircuitState::HalfOpen => Ok(()),
        }
    }

    fn record_success(&mut self, epoch: u64, rtt_ms: u64, target_rtt_ms: u64) {
        if epoch != self.circuit_epoch {
            return;
        }
        self.outcomes.push_back(true);
        while self.outcomes.len() > self.window {
            self.outcomes.pop_front();
        }
        match self.circuit_state {
            CircuitState::HalfOpen => {
                self.half_open_in_flight = false;
                self.half_open_ok += 1;
                if self.half_open_ok >= 2 {
                    self.circuit_state = CircuitState::Closed;
                    self.circuit_open_until = None;
                    self.outcomes.clear();
                }
            }
            CircuitState::Open => {
                self.circuit_state = CircuitState::Closed;
                self.circuit_open_until = None;
            }
            CircuitState::Closed => {}
        }
        if rtt_ms <= target_rtt_ms {
            self.good_streak += 1;
            if self.good_streak >= self.limit {
                self.good_streak = 0;
                self.limit = (self.limit + 1).min(self.max_limit);
            }
        }
    }

    fn record_rate_limit(&mut self, wait: Duration) {
        self.good_streak = 0;
        let reduced = ((self.limit as f64) * 0.7).floor() as usize;
        self.limit = reduced.max(self.min_limit);
        let until = Instant::now() + wait;
        self.cooldown_until = Some(match self.cooldown_until {
            Some(prev) if prev > until => prev,
            _ => until,
        });
    }

    fn record_transient_failure(&mut self, epoch: u64) {
        if epoch != self.circuit_epoch {
            return;
        }
        self.good_streak = 0;
        self.outcomes.push_back(false);
        while self.outcomes.len() > self.window {
            self.outcomes.pop_front();
        }
        match self.circuit_state {
            CircuitState::HalfOpen => {
                self.half_open_in_flight = false;
                self.half_open_ok = 0;
                self.circuit_epoch = self.circuit_epoch.wrapping_add(1);
                self.circuit_state = CircuitState::Open;
                self.circuit_open_until = Some(Instant::now() + self.circuit_cooldown);
            }
            CircuitState::Closed => {
                if self.outcomes.len() >= (self.window / 2).max(4) {
                    let fails = self.outcomes.iter().filter(|&&ok| !ok).count();
                    if (fails as f64 / self.outcomes.len() as f64) >= self.failure_rate {
                        self.circuit_epoch = self.circuit_epoch.wrapping_add(1);
                        self.circuit_state = CircuitState::Open;
                        self.circuit_open_until = Some(Instant::now() + self.circuit_cooldown);
                    }
                }
            }
            CircuitState::Open => {}
        }
    }
}

struct ResilienceController {
    state: Mutex<ResilienceState>,
    notify: Notify,
}

struct SlotGuard<'a> {
    ctrl: &'a ResilienceController,
    epoch: u64,
}

impl SlotGuard<'_> {
    fn epoch(&self) -> u64 {
        self.epoch
    }
}

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        let mut st = self.ctrl.state.lock().unwrap_or_else(|e| e.into_inner());
        st.in_flight = st.in_flight.saturating_sub(1);
        if st.circuit_state == CircuitState::HalfOpen {
            st.half_open_in_flight = false;
        }
        drop(st);
        self.ctrl.notify.notify_waiters();
    }
}

impl ResilienceController {
    fn new(cfg: &ClientConfig) -> Self {
        Self {
            state: Mutex::new(ResilienceState::new(cfg)),
            notify: Notify::new(),
        }
    }

    async fn acquire(&self) -> Result<SlotGuard<'_>, BulbulError> {
        loop {
            let sleep_dur = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.check_circuit()?;
                if let Some(until) = st.cooldown_until {
                    let now = Instant::now();
                    if now < until {
                        Some(until - now)
                    } else {
                        st.cooldown_until = None;
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(d) = sleep_dur {
                tokio::time::sleep(d).await;
                continue;
            }

            let notified = self.notify.notified();
            tokio::pin!(notified);
            {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.check_circuit()?;
                let can_enter = if st.circuit_state == CircuitState::HalfOpen {
                    !st.half_open_in_flight && st.in_flight == 0
                } else {
                    st.in_flight < st.limit
                };
                if can_enter {
                    st.in_flight += 1;
                    let epoch = st.circuit_epoch;
                    if st.circuit_state == CircuitState::HalfOpen {
                        st.half_open_in_flight = true;
                    }
                    return Ok(SlotGuard { ctrl: self, epoch });
                }
                // Register waiter BEFORE releasing the mutex so concurrent notify_waiters() cannot be lost.
                notified.as_mut().enable();
            }
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
        }
    }

    async fn snapshot(&self) -> (usize, CircuitState) {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        (st.limit, st.circuit_state)
    }
}

fn jittered_backoff(attempt: usize, base_ms: u64, cap_ms: u64) -> Duration {
    use std::sync::atomic::{AtomicU64, Ordering};
    static JITTER_SEQ: AtomicU64 = AtomicU64::new(1);

    let exp = base_ms.saturating_mul(1u64 << attempt.min(6)).min(cap_ms);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(17);
    let seq = JITTER_SEQ.fetch_add(1, Ordering::Relaxed);
    // SplitMix64 avalanche avoids Windows 100 ns FILETIME tick collapse.
    let mut z = nanos ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    let frac = ((z >> 16) % 1000) as f64 / 1000.0;
    let ms = ((exp as f64) * (0.25 + 0.75 * frac)).round() as u64;
    Duration::from_millis(ms.max(100))
}

/// Parse RFC 9110 `Retry-After` header (delta-seconds or basic IMF-fixdate).
pub fn parse_retry_after(header_val: &str) -> Option<Duration> {
    let trimmed = header_val.trim();
    if let Ok(secs) = trimmed.parse::<f64>()
        && secs.is_finite()
        && secs >= 0.0
    {
        return Some(Duration::from_millis((secs.min(15.0) * 1000.0) as u64));
    }
    // IMF-fixdate: e.g. "Fri, 26 Dec 2026 00:15:30 GMT"
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() >= 5 && parts[4].contains(':') {
        let day: u64 = parts[1].parse().ok()?;
        let month: u64 = match parts[2] {
            "Jan" => 1,
            "Feb" => 2,
            "Mar" => 3,
            "Apr" => 4,
            "May" => 5,
            "Jun" => 6,
            "Jul" => 7,
            "Aug" => 8,
            "Sep" => 9,
            "Oct" => 10,
            "Nov" => 11,
            "Dec" => 12,
            _ => return None,
        };
        let year: u64 = parts[3].parse().ok()?;
        let hms: Vec<u64> = parts[4].split(':').filter_map(|s| s.parse().ok()).collect();
        if hms.len() != 3
            || !(1970..=9999).contains(&year)
            || !(1..=31).contains(&day)
            || hms[0] >= 24
            || hms[1] >= 60
            || hms[2] > 60
        {
            return None;
        }
        // Civil-to-days approximation (Howard Hinnant algorithm)
        let y = if month <= 2 { year - 1 } else { year } as i64;
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let m = month as i64;
        let d = day as i64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        if days < 0 {
            return None;
        }
        let target_secs = (days as u64)
            .checked_mul(86_400)?
            .checked_add(hms[0].checked_mul(3_600)?)?
            .checked_add(hms[1].checked_mul(60)?)?
            .checked_add(hms[2])?;
        let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let diff = target_secs.saturating_sub(now_secs).min(15);
        return Some(Duration::from_secs(diff));
    }
    None
}

fn codec_mime(codec: &str) -> Result<&'static str, BulbulError> {
    match codec {
        "wav" => Ok("audio/wav"),
        "mp3" => Ok("audio/mpeg"),
        "flac" => Ok("audio/flac"),
        "aac" => Ok("audio/aac"),
        "opus" => Ok("audio/opus"),
        other => Err(BulbulError::UnsupportedCodec(other.to_string())),
    }
}

fn estimate_audio_duration_ms(codec: &str, bytes: &[u8], fallback_sr: u32) -> f64 {
    if codec == "wav"
        && let Ok(parsed) = crate::wav::parse_wav(bytes)
    {
        return parsed.duration_sec * 1000.0;
    }
    // Conservative fallback for compressed codecs when frame duration is unavailable.
    let approx_bytes_per_sec = match codec {
        "mp3" | "aac" => 16_000.0,
        "opus" => 6_000.0,
        "flac" => (fallback_sr.max(8000) as f64) * 1.1,
        _ => (fallback_sr.max(8000) as f64) * 2.0,
    };
    (bytes.len() as f64 / approx_bytes_per_sec) * 1000.0
}

#[derive(Clone)]
pub struct BulbulSafeClient {
    http: reqwest::Client,
    config: Arc<ClientConfig>,
    resilience: Arc<ResilienceController>,
}

impl BulbulSafeClient {
    pub fn new(mut config: ClientConfig) -> Result<Self, BulbulError> {
        config.base_url = config.base_url.trim_end_matches('/').to_string();
        let http = reqwest::Client::builder()
            .connect_timeout(config.connect_timeout)
            .read_timeout(config.timeout)
            .timeout(config.timeout)
            .gzip(true)
            .build()?;
        let resilience = Arc::new(ResilienceController::new(&config));
        Ok(Self {
            http,
            config: Arc::new(config),
            resilience,
        })
    }

    pub fn from_env() -> Result<Self, BulbulError> {
        Self::new(ClientConfig::from_env()?)
    }

    pub fn api_key(&self) -> &str {
        &self.config.api_key
    }

    pub fn base_url(&self) -> &str {
        &self.config.base_url
    }

    pub fn max_in_flight(&self) -> usize {
        self.config.max_in_flight
    }

    pub async fn circuit_state(&self) -> CircuitState {
        self.resilience.snapshot().await.1
    }

    pub async fn aimd_limit(&self) -> usize {
        self.resilience.snapshot().await.0
    }

    /// Validate and repair request parameters before sending to the API.
    pub fn prepare_request(&self, text: &str, opts: &SpeakOptions) -> PreparedRequest {
        let mut guards = Vec::new();
        let spec = ModelSpec::for_model(&opts.model);
        let mut language_code = opts.language_code.clone();
        let mut speaker = opts
            .speaker
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| recommended_reader(&language_code).to_string());
        let mut sample_rate = opts.speech_sample_rate;
        let codec = opts.output_audio_codec.to_lowercase();
        let mut loudness = if opts.loudness.is_finite() {
            opts.loudness
        } else {
            guards.push("Non-finite loudness replaced with 1.00".to_string());
            1.0
        };
        let mut pace = if opts.pace.is_finite() {
            opts.pace
        } else {
            guards.push("Non-finite pace replaced with 1.00".to_string());
            1.0
        };
        let mut pitch = if opts.pitch.is_finite() {
            opts.pitch
        } else {
            guards.push("Non-finite pitch replaced with 0.00".to_string());
            0.0
        };

        if spec.routes_assamese_via_bn && language_code == "as-IN" {
            guards.push(
                "Assamese 'as-IN' returns 400 on bulbul:v4-pro; routed via 'bn-IN'".to_string(),
            );
            language_code = "bn-IN".to_string();
        }
        if spec.enforces_pro_speaker_list && !is_valid_pro_speaker(&speaker) {
            let fallback = recommended_reader(&opts.language_code);
            guards.push(format!(
                "Unsupported Pro speaker '{speaker}' replaced with '{fallback}'"
            ));
            speaker = fallback.to_string();
        }

        let valid_rest = [8000u32, 16000, 22050, 24000, 32000, 44100, 48000];
        let valid_stream = [8000u32, 16000, 22050, 24000];
        let valid_opus = [8000u32, 12000, 16000, 24000, 48000];

        if opts.mode == ApiMode::Stream && !valid_stream.contains(&sample_rate) {
            guards.push(format!(
                "HTTP stream caps sample rate at 24000 Hz (clamped from {sample_rate})"
            ));
            sample_rate = 24000;
        } else if opts.mode == ApiMode::Rest && !valid_rest.contains(&sample_rate) {
            guards.push(format!(
                "Invalid REST sample rate {sample_rate}; reset to 22050 Hz"
            ));
            sample_rate = 22050;
        }

        if codec == "opus" && !valid_opus.contains(&sample_rate) {
            guards.push(format!(
                "OPUS fails at {sample_rate} Hz; upgraded sample rate to 24000 Hz"
            ));
            sample_rate = 24000;
        }

        if self.config.clamp_loudness && loudness > self.config.max_safe_loudness {
            guards.push(format!(
                "Loudness {loudness:.2} clamped to {:.2}",
                self.config.max_safe_loudness
            ));
            loudness = self.config.max_safe_loudness;
        }

        let clamped_pace = pace.clamp(0.5, 2.0);
        if (clamped_pace - pace).abs() > f32::EPSILON {
            guards.push(format!("Pace {pace:.2} clamped to {clamped_pace:.2}"));
            pace = clamped_pace;
        }
        let clamped_pitch = pitch.clamp(-0.5, 0.5);
        if (clamped_pitch - pitch).abs() > f32::EPSILON {
            guards.push(format!("Pitch {pitch:.2} clamped to {clamped_pitch:.2}"));
            pitch = clamped_pitch;
        }
        let clamped_loudness = loudness.clamp(0.1, 2.5);
        if (clamped_loudness - loudness).abs() > f32::EPSILON {
            guards.push(format!(
                "Loudness {loudness:.2} clamped to {clamped_loudness:.2}"
            ));
            loudness = clamped_loudness;
        }

        let dict_id = opts.dict_id.as_deref().map(str::trim).and_then(|d| {
            if d.is_empty() {
                None
            } else if re_dict_id().is_match(d) {
                Some(d.to_string())
            } else {
                guards.push(format!(
                    "Dropped malformed dict_id '{d}' (expected ^p_[A-Za-z0-9]{{4,}}$)"
                ));
                None
            }
        });

        let payload = TtsPayload {
            text: text.to_string(),
            language_code,
            model: opts.model.clone(),
            speaker,
            pace,
            pitch,
            loudness,
            speech_sample_rate: sample_rate,
            output_audio_codec: codec,
            output_audio_bitrate: if opts.mode == ApiMode::Stream {
                opts.output_audio_bitrate.clone()
            } else {
                None
            },
            dict_id,
            enable_preprocessing: opts.enable_preprocessing,
        };

        PreparedRequest {
            mode: opts.mode,
            payload,
            guards,
        }
    }

    async fn execute_request_with_callback<F>(
        &self,
        text: &str,
        opts: &SpeakOptions,
        mut on_chunk: Option<&mut F>,
    ) -> Result<(Vec<u8>, ChunkReport, Vec<String>), BulbulError>
    where
        F: FnMut(&[u8]),
    {
        if self.config.api_key.is_empty() {
            return Err(BulbulError::MissingApiKey);
        }
        if !opts.pace.is_finite()
            || !opts.pitch.is_finite()
            || !opts.loudness.is_finite()
            || opts.target_lufs.is_some_and(|l| !l.is_finite())
        {
            return Err(BulbulError::InvalidParameter(
                "pace/pitch/loudness/target_lufs",
            ));
        }
        let codec_lower = opts.output_audio_codec.to_lowercase();
        let _ = codec_mime(&codec_lower)?;

        let prepared = self.prepare_request(text, opts);
        let url = match prepared.mode {
            ApiMode::Rest => format!("{}/text-to-speech", self.config.base_url),
            ApiMode::Stream => format!("{}/text-to-speech/stream", self.config.base_url),
        };
        let overall_t0 = Instant::now();

        for attempt in 0..=self.config.max_retries {
            // Acquire slot, send request, release slot BEFORE sleeping on retry so
            // 429 backoff never causes head-of-line semaphore starvation.
            let attempt_outcome = {
                let guard = self.resilience.acquire().await?;
                let epoch = guard.epoch();
                let req_t0 = Instant::now();
                let resp = self
                    .http
                    .post(&url)
                    .header("api-subscription-key", &self.config.api_key)
                    .json(&prepared.payload)
                    .send()
                    .await;

                match resp {
                    Err(err) => {
                        let transient = err.is_timeout() || err.is_connect();
                        if transient {
                            self.resilience
                                .state
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .record_transient_failure(epoch);
                        }
                        if transient && attempt < self.config.max_retries {
                            Err(Some(jittered_backoff(attempt, 500, 8_000)))
                        } else {
                            return Err(BulbulError::Http(err));
                        }
                    }
                    Ok(resp) => {
                        let status = resp.status().as_u16();
                        let headers_ms = req_t0.elapsed().as_millis() as u64;

                        if matches!(status, 429 | 502 | 503 | 504)
                            && attempt < self.config.max_retries
                        {
                            let wait = resp
                                .headers()
                                .get("retry-after")
                                .and_then(|v| v.to_str().ok())
                                .and_then(parse_retry_after)
                                .unwrap_or_else(|| jittered_backoff(attempt, 500, 10_000));
                            let mut st = self
                                .resilience
                                .state
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            if status == 429 {
                                st.record_rate_limit(wait);
                            } else {
                                st.record_transient_failure(epoch);
                            }
                            Err(Some(wait))
                        } else if !resp.status().is_success() {
                            if status == 429 {
                                self.resilience
                                    .state
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .record_rate_limit(Duration::from_secs(2));
                            } else if status >= 500 {
                                self.resilience
                                    .state
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .record_transient_failure(epoch);
                            }
                            let raw = resp.text().await.unwrap_or_default();
                            let message = serde_json::from_str::<serde_json::Value>(&raw)
                                .ok()
                                .and_then(|v| {
                                    v.get("error")
                                        .and_then(|e| e.get("message"))
                                        .and_then(|m| m.as_str())
                                        .map(str::to_string)
                                })
                                .unwrap_or_else(|| raw.chars().take(260).collect());
                            return Err(BulbulError::Api { status, message });
                        } else {
                            let header_req_id = resp
                                .headers()
                                .get("x-request-id")
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_string);

                            let (audio, streamed_bytes, req_id, warnings, first_chunk_ms) =
                                if prepared.mode == ApiMode::Stream {
                                    let warnings: Vec<String> = resp
                                        .headers()
                                        .get("x-tts-warnings")
                                        .and_then(|v| v.to_str().ok())
                                        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
                                        .unwrap_or_default();
                                    let mut stream = resp.bytes_stream();
                                    let mut audio = Vec::new();
                                    let mut byte_count = 0usize;
                                    let mut ttfb: Option<u64> = None;
                                    while let Some(part) = stream.next().await {
                                        let bytes = match part {
                                            Ok(b) => b,
                                            Err(err) => {
                                                self.resilience
                                                    .state
                                                    .lock()
                                                    .unwrap_or_else(|e| e.into_inner())
                                                    .record_transient_failure(epoch);
                                                return Err(BulbulError::Http(err));
                                            }
                                        };
                                        if ttfb.is_none() {
                                            ttfb = Some(overall_t0.elapsed().as_millis() as u64);
                                        }
                                        byte_count += bytes.len();
                                        if let Some(cb) = on_chunk.as_deref_mut() {
                                            cb(&bytes);
                                        } else {
                                            audio.extend_from_slice(&bytes);
                                        }
                                    }
                                    if byte_count == 0 {
                                        return Err(BulbulError::EmptyAudio);
                                    }
                                    (
                                        audio,
                                        byte_count,
                                        header_req_id,
                                        warnings,
                                        ttfb.unwrap_or(headers_ms),
                                    )
                                } else {
                                    let parsed: RestTtsResponse = resp.json().await?;
                                    let audio_b64 = parsed
                                        .audios
                                        .first()
                                        .filter(|s| !s.trim().is_empty())
                                        .ok_or(BulbulError::EmptyAudio)?;
                                    let audio = base64::engine::general_purpose::STANDARD
                                        .decode(audio_b64)?;
                                    if audio.is_empty() {
                                        return Err(BulbulError::EmptyAudio);
                                    }
                                    let total_ms = overall_t0.elapsed().as_millis() as u64;
                                    let byte_count = audio.len();
                                    (
                                        audio,
                                        byte_count,
                                        parsed.request_id.or(header_req_id),
                                        parsed.warnings.unwrap_or_default(),
                                        total_ms,
                                    )
                                };

                            let latency_ms = overall_t0.elapsed().as_millis() as u64;
                            let rtt_ms = req_t0.elapsed().as_millis() as u64;
                            self.resilience
                                .state
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .record_success(epoch, rtt_ms, self.config.aimd_target_rtt_ms);

                            let dur_ms = if !audio.is_empty() {
                                estimate_audio_duration_ms(
                                    &prepared.payload.output_audio_codec,
                                    &audio,
                                    prepared.payload.speech_sample_rate,
                                )
                            } else {
                                let bps = match prepared.payload.output_audio_codec.as_str() {
                                    "wav" => (prepared.payload.speech_sample_rate as f64) * 2.0,
                                    "mp3" | "aac" | "opus" => 16_000.0,
                                    _ => (prepared.payload.speech_sample_rate as f64) * 1.2,
                                };
                                (streamed_bytes as f64 / bps.max(1.0)) * 1000.0
                            };
                            let rtf = if dur_ms > 1.0 {
                                ((latency_ms as f64 / dur_ms) * 1000.0).round() / 1000.0
                            } else {
                                0.0
                            };

                            let report = ChunkReport {
                                index: 0,
                                text: prepared.payload.text.clone(),
                                chars: prepared.payload.text.chars().count(),
                                emotion: "neutral".to_string(),
                                headers_ms,
                                first_chunk_ms,
                                latency_ms,
                                audio_bytes: streamed_bytes,
                                rtf,
                                request_id: req_id,
                                warnings,
                                retries: attempt,
                                audio_base64: None,
                            };
                            Ok((audio, report, prepared.guards.clone()))
                        }
                    }
                }
            };

            match attempt_outcome {
                Ok(res) => return Ok(res),
                Err(Some(wait)) => tokio::time::sleep(wait).await,
                Err(None) => break,
            }
        }

        Err(BulbulError::Api {
            status: 503,
            message: "exhausted retries".to_string(),
        })
    }

    /// Synthesize a single chunk behind the AIMD limiter and circuit breaker.
    pub async fn synthesize_chunk(
        &self,
        text: &str,
        opts: &SpeakOptions,
    ) -> Result<(Vec<u8>, ChunkReport, Vec<String>), BulbulError> {
        let mut noop: Option<&mut fn(&[u8])> = None;
        self.execute_request_with_callback(text, opts, noop.take())
            .await
    }

    /// Stream a single chunk via `/text-to-speech/stream`, invoking `on_chunk` as bytes arrive.
    pub async fn synthesize_stream_with_callback<F>(
        &self,
        text: &str,
        opts: &SpeakOptions,
        mut on_chunk: F,
    ) -> Result<(ChunkReport, Vec<String>), BulbulError>
    where
        F: FnMut(&[u8]),
    {
        let mut stream_opts = opts.clone();
        stream_opts.mode = ApiMode::Stream;
        let (_, report, guards) = self
            .execute_request_with_callback(text, &stream_opts, Some(&mut on_chunk))
            .await?;
        Ok((report, guards))
    }

    /// Full synthesis pipeline: sanitize/normalize -> Unicode chunk -> AIMD-guarded
    /// `JoinSet` synthesis (cancels siblings on error) -> DSP crossfade stitch ->
    /// BS.1770-4 LUFS / 4x true-peak limiting -> metrics summary.
    pub async fn speak(
        &self,
        long_text: &str,
        opts: &SpeakOptions,
        include_chunk_audio: bool,
    ) -> Result<SpeakResult, BulbulError> {
        let t0 = Instant::now();
        if !opts.pace.is_finite()
            || !opts.pitch.is_finite()
            || !opts.loudness.is_finite()
            || opts.target_lufs.is_some_and(|l| !l.is_finite())
            || !opts.headroom_ceiling_dbfs.is_finite()
            || opts.headroom_ceiling_dbfs <= -96.0
        {
            return Err(BulbulError::InvalidParameter(
                "pace/pitch/loudness/target_lufs/headroom_ceiling_dbfs",
            ));
        }
        let codec_check = opts.output_audio_codec.to_lowercase();
        let _ = codec_mime(&codec_check)?;

        let mut san_opts = opts.sanitize.clone();
        if san_opts.language_code.is_none() {
            san_opts.language_code = Some(opts.language_code.clone());
        }
        let sanitized = sanitize_for_bulbul(long_text, &san_opts);
        if sanitized.text.is_empty() || !sanitized.has_speakable_text {
            return Err(BulbulError::EmptyText);
        }

        let spec = ModelSpec::for_model(&opts.model);
        let chunk_max = spec.effective_chunk_chars(opts.max_chars);
        let chunks = chunk_text(
            &sanitized.text,
            &ChunkOptions {
                max_chars: chunk_max,
                carry_emotion: opts.carry_emotion,
            },
        );
        if chunks.is_empty() {
            return Err(BulbulError::EmptyText);
        }
        if let Some(limit) = opts.max_chunks
            && chunks.len() > limit
        {
            return Err(BulbulError::ChunkLimitExceeded {
                actual: chunks.len(),
                limit,
            });
        }

        let mut chunk_opts = opts.clone();
        let mut repairs = sanitized.repairs;
        if chunks.len() > 1 {
            if !chunk_opts.output_audio_codec.eq_ignore_ascii_case("wav") {
                repairs.push("Multi-chunk synthesis switched to WAV for PCM stitching".to_string());
                chunk_opts.output_audio_codec = "wav".to_string();
            }
            if chunk_opts.mode == ApiMode::Stream {
                repairs.push(
                    "Multi-chunk synthesis switched from stream to REST for stitching".to_string(),
                );
                chunk_opts.mode = ApiMode::Rest;
            }
        }

        let boundaries: Vec<BoundaryKind> = chunks.iter().map(|c| c.boundary).collect();
        let chunk_count = chunks.len();
        let mut set = JoinSet::new();
        for ch in chunks {
            let client = self.clone();
            let o = chunk_opts.clone();
            set.spawn(async move {
                let (audio, mut report, guards) = client.synthesize_chunk(&ch.text, &o).await?;
                report.index = ch.index;
                report.emotion = ch.emotion;
                if include_chunk_audio {
                    report.audio_base64 =
                        Some(base64::engine::general_purpose::STANDARD.encode(&audio));
                }
                Ok::<_, BulbulError>((ch.index, audio, report, guards))
            });
        }

        type CollectedChunk = (Vec<u8>, ChunkReport, Vec<String>);
        let mut collected: Vec<Option<CollectedChunk>> = vec![None; chunk_count];
        while let Some(joined) = set.join_next().await {
            match joined {
                Ok(Ok((idx, audio, report, guards))) => {
                    collected[idx] = Some((audio, report, guards));
                }
                Ok(Err(err)) => {
                    set.abort_all();
                    return Err(err);
                }
                Err(join_err) => {
                    set.abort_all();
                    return Err(BulbulError::TaskJoin(join_err.to_string()));
                }
            }
        }

        let mut audio_parts = Vec::with_capacity(chunk_count);
        let mut reports = Vec::with_capacity(chunk_count);
        let mut warnings = Vec::new();
        let mut request_ids = Vec::new();

        for item in collected.into_iter().flatten() {
            let (audio, report, guards) = item;
            for g in guards {
                if !repairs.contains(&g) {
                    repairs.push(g);
                }
            }
            warnings.extend(report.warnings.iter().cloned());
            if let Some(ref id) = report.request_id {
                request_ids.push(id.clone());
            }
            audio_parts.push(audio);
            reports.push(report);
        }

        let codec = chunk_opts.output_audio_codec.to_lowercase();
        let (audio, clipping, headroom_applied, dsp_repairs) = if codec == "wav" {
            let use_crossfade = chunk_opts.use_crossfade;
            let pause_override = chunk_opts
                .pause_override_sec
                .or(if chunk_opts.pause_sec > 0.0 {
                    Some(chunk_opts.pause_sec)
                } else {
                    None
                });
            let pause_sec = chunk_opts.pause_sec;
            let normalize_headroom = chunk_opts.normalize_headroom;
            let target_lufs = chunk_opts.target_lufs;
            let ceiling = chunk_opts.headroom_ceiling_dbfs;

            // Offload CPU-bound stitching, BS.1770-4 K-weighting, and 4x FIR true-peak off Tokio workers.
            tokio::task::spawn_blocking(move || -> Result<_, BulbulError> {
                let mut audio = if use_crossfade {
                    stitch_pcm_crossfade(
                        &audio_parts,
                        &boundaries,
                        pause_override,
                        &CrossfadeConfig::default(),
                    )?
                } else {
                    stitch_wav_buffers(&audio_parts, pause_sec)?
                };

                let mut extra_repairs = Vec::new();
                let mut headroom_applied = false;
                let clipping = if normalize_headroom || target_lufs.is_some() {
                    if use_crossfade || target_lufs.is_some() {
                        let (processed, applied, before, after) =
                            apply_loudness_and_true_peak(&audio, target_lufs, ceiling)?;
                        if applied {
                            headroom_applied = true;
                            extra_repairs.push(format!(
                                "DSP ceiling/loudness applied (raw {:.2} LUFS / {:.2} dBTP -> {:.2} LUFS / {:.2} dBTP)",
                                before.integrated_lufs,
                                before.true_peak_dbtp,
                                after.integrated_lufs,
                                after.true_peak_dbtp
                            ));
                            audio = processed;
                        }
                        let raw_parsed = &before;
                        let post_parsed = &after;
                        let total_samples = crate::wav::parse_wav(&audio)
                            .map(|p| p.pcm.len() / 2)
                            .unwrap_or(1)
                            .max(1) as f64;
                        Some(crate::wav::ClippingReport {
                            sample_rate: post_parsed.sample_rate,
                            num_channels: post_parsed.num_channels,
                            duration_sec: post_parsed.duration_sec,
                            peak: post_parsed.sample_peak,
                            rms_db: post_parsed.rms_db,
                            clipped_samples: post_parsed.clipped_samples,
                            clip_pct: ((post_parsed.clipped_samples as f64 / total_samples)
                                * 100.0
                                * 1000.0)
                                .round()
                                / 1000.0,
                            raw_peak: raw_parsed.sample_peak,
                            raw_clipped_samples: raw_parsed.clipped_samples,
                            raw_true_peak_dbtp: raw_parsed.true_peak_dbtp,
                            true_peak_dbtp: post_parsed.true_peak_dbtp,
                            raw_lufs: raw_parsed.integrated_lufs,
                            lufs: post_parsed.integrated_lufs,
                            dc_offset: post_parsed.dc_offset,
                            active_speech_ratio: post_parsed.active_speech_ratio,
                            spectral_hf_ratio: post_parsed.spectral_hf_ratio,
                        })
                    } else {
                        let raw_clipping = inspect_wav_clipping(&audio).ok();
                        let (limited, applied) = apply_headroom_ceiling(&audio, ceiling)?;
                        if applied {
                            headroom_applied = true;
                            let raw_clipped = raw_clipping
                                .as_ref()
                                .map(|c| c.clipped_samples)
                                .unwrap_or(0);
                            extra_repairs.push(format!(
                                "Applied {ceiling:.1} dBFS ceiling (raw_clipped={raw_clipped})"
                            ));
                            audio = limited;
                            inspect_wav_clipping(&audio).ok().map(|mut post| {
                                if let Some(ref raw) = raw_clipping {
                                    post.raw_peak = raw.peak;
                                    post.raw_clipped_samples = raw.clipped_samples;
                                    post.raw_true_peak_dbtp = raw.true_peak_dbtp;
                                    post.raw_lufs = raw.lufs;
                                }
                                post
                            })
                        } else {
                            raw_clipping
                        }
                    }
                } else {
                    inspect_wav_clipping(&audio).ok()
                };

                Ok((audio, clipping, headroom_applied, extra_repairs))
            })
            .await
            .map_err(|e| BulbulError::TaskJoin(e.to_string()))??
        } else {
            (
                audio_parts.into_iter().flatten().collect(),
                None,
                false,
                Vec::new(),
            )
        };
        repairs.extend(dsp_repairs);

        let total_chunks = reports.len();
        let total_chars: usize = reports.iter().map(|r| r.chars).sum();
        let total_retries: usize = reports.iter().map(|r| r.retries).sum();
        let total_audio_bytes = audio.len();
        let mut lats: Vec<f64> = reports.iter().map(|r| r.latency_ms as f64).collect();
        lats.sort_by(f64::total_cmp);
        let mut ttfbs: Vec<f64> = reports.iter().map(|r| r.first_chunk_ms as f64).collect();
        ttfbs.sort_by(f64::total_cmp);
        let mut rtfs: Vec<f64> = reports.iter().map(|r| r.rtf).collect();
        rtfs.sort_by(f64::total_cmp);

        let avg_chunk_ms = if total_chunks > 0 {
            reports.iter().map(|r| r.latency_ms).sum::<u64>() / total_chunks as u64
        } else {
            0
        };
        let (aimd_final_limit, circuit_state) = self.resilience.snapshot().await;

        let telemetry = TelemetrySummary {
            total_chars,
            total_chunks,
            total_retries,
            total_audio_bytes,
            max_in_flight: self.config.max_in_flight,
            aimd_final_limit,
            circuit_state,
            avg_chunk_ms,
            p50_ms: percentile(&lats, 0.50),
            p95_ms: percentile(&lats, 0.95),
            p99_ms: percentile(&lats, 0.99),
            ttfb_p50_ms: percentile(&ttfbs, 0.50),
            ttfb_p95_ms: percentile(&ttfbs, 0.95),
            rtf_p50: percentile(&rtfs, 0.50),
            rtf_p95: percentile(&rtfs, 0.95),
            headroom_applied,
        };

        let mime_type = codec_mime(&codec)?.to_string();

        Ok(SpeakResult {
            audio,
            mime_type,
            sanitized_text: sanitized.text,
            repairs,
            warnings,
            request_ids,
            clipping,
            telemetry,
            total_ms: t0.elapsed().as_millis() as u64,
            chunks: reports,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_clipping_opus_stream_rate_and_assamese_routing() {
        let client = BulbulSafeClient::new(ClientConfig::new("test_key")).unwrap();
        let opts = SpeakOptions {
            model: "bulbul:v4-pro".into(),
            mode: ApiMode::Stream,
            language_code: "as-IN".into(),
            speaker: Some("nonexistent_voice".into()),
            loudness: 2.5,
            speech_sample_rate: 48000,
            output_audio_codec: "opus".into(),
            ..Default::default()
        };
        let prep = client.prepare_request("hello", &opts);
        assert_eq!(prep.payload.language_code, "bn-IN");
        assert!(is_valid_pro_speaker(&prep.payload.speaker));
        assert_eq!(prep.payload.speech_sample_rate, 24000);
        assert!((prep.payload.loudness - 1.5).abs() < 1e-5);
        assert!(prep.guards.len() >= 4);
    }

    #[test]
    fn assamese_default_speaker_selects_kangkana_before_bn_routing() {
        let client = BulbulSafeClient::new(ClientConfig::new("test_key")).unwrap();
        let opts = SpeakOptions {
            model: "bulbul:v4-pro".into(),
            language_code: "as-IN".into(),
            speaker: None,
            ..Default::default()
        };
        let prep = client.prepare_request("নমস্কাৰ", &opts);
        assert_eq!(prep.payload.language_code, "bn-IN");
        assert_eq!(prep.payload.speaker, "kangkana_as_conversational");
    }

    #[test]
    fn validates_dict_id_codec_nan_and_tag_only_input() {
        let mut cfg = ClientConfig::new("test_key");
        cfg.base_url = "https://example.com/".to_string();
        let client = BulbulSafeClient::new(cfg).unwrap();
        assert_eq!(client.base_url(), "https://example.com");

        let client = BulbulSafeClient::new(ClientConfig::new("test_key")).unwrap();
        let bad = SpeakOptions {
            dict_id: Some("bad-dict-id".into()),
            ..Default::default()
        };
        let prep_bad = client.prepare_request("hello", &bad);
        assert!(prep_bad.payload.dict_id.is_none());
        assert!(prep_bad.guards.iter().any(|g| g.contains("dict_id")));

        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt.block_on(client.speak(
            "<happy>   </happy> [LAUGH]",
            &SpeakOptions::default(),
            false,
        ));
        assert!(matches!(err, Err(BulbulError::EmptyText)));

        let bad_codec = SpeakOptions {
            output_audio_codec: "ogg".into(),
            ..Default::default()
        };
        let err = rt.block_on(client.speak("hello", &bad_codec, false));
        assert!(matches!(err, Err(BulbulError::UnsupportedCodec(_))));

        let nan_pace = SpeakOptions {
            pace: f32::NAN,
            ..Default::default()
        };
        let err = rt.block_on(client.synthesize_chunk("hello", &nan_pace));
        assert!(matches!(err, Err(BulbulError::InvalidParameter(_))));
    }

    #[test]
    fn parses_retry_after_seconds_and_http_date() {
        assert_eq!(parse_retry_after("2"), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after("0.5"), Some(Duration::from_millis(500)));
        assert!(parse_retry_after("Fri, 26 Dec 2026 00:00:00 GMT").is_some());
        assert_eq!(parse_retry_after("nonsense"), None);
        assert_eq!(
            parse_retry_after("Fri, 26 Dec 500000000000000000 00:00:00 GMT"),
            None
        );
        assert_eq!(
            parse_retry_after("Fri, 26 Dec 2026 999999999999999999:00:00 GMT"),
            None
        );
    }

    #[test]
    fn redacts_api_key_in_debug_and_produces_varied_jitter() {
        let cfg = ClientConfig::new("sk_super_secret_value_12345");
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("sk_super_secret_value_12345"));
        assert!(dbg.contains("[REDACTED]"));

        let distinct: std::collections::HashSet<u128> = (0..24)
            .map(|_| jittered_backoff(2, 500, 8_000).as_millis())
            .collect();
        assert!(
            distinct.len() >= 6,
            "expected varied jitter on Windows, got {distinct:?}"
        );
    }
}
