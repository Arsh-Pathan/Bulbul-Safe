//! Guarded async client for Sarvam AI `bulbul:v4-pro` TTS.
//!
//! Enforces the live-verified `max_in_flight = 4` semaphore, retries `429`/`503`/`504`
//! with exponential backoff (`Retry-After` aware), validates codec/sample-rate/speaker
//! rules up front, clamps loudness to prevent verified hard PCM clipping, and stitches
//! multi-chunk book/chapter narration into a single 16-bit PCM WAV buffer.

use crate::chunker::{ChunkOptions, chunk_text};
use crate::sanitizer::{SanitizeOptions, sanitize_for_bulbul};
use crate::voices::{is_valid_pro_speaker, recommended_reader};
use crate::wav::{ClippingReport, WavError, inspect_wav_clipping, stitch_wav_buffers};
use base64::Engine;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Semaphore;

pub const DEFAULT_BASE_URL: &str = "https://api.sarvam.ai";

#[derive(Debug, Error)]
pub enum BulbulError {
    #[error("missing SARVAM_API_KEY")]
    MissingApiKey,
    #[error("input text is empty after sanitization")]
    EmptyText,
    #[error("HTTP {status}: {message}")]
    Api { status: u16, message: String },
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("WAV error: {0}")]
    Wav(#[from] WavError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiMode {
    Rest,
    Stream,
}

#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub api_key: String,
    pub base_url: String,
    /// Verified `bulbul:v4-pro` in-flight concurrency cap (default: 4).
    pub max_in_flight: usize,
    pub max_retries: usize,
    /// Docs recommend >60s timeout for `bulbul:v4-pro` (default: 90s).
    pub timeout: Duration,
    /// Clamps `loudness` above this ceiling to avoid hard PCM clipping (default: 1.5).
    pub max_safe_loudness: f32,
    pub clamp_loudness: bool,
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
            max_retries: 3,
            timeout: Duration::from_secs(90),
            max_safe_loudness: 1.5,
            clamp_loudness: true,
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
    pub pause_sec: f64,
    pub max_chars: usize,
    pub sanitize: SanitizeOptions,
    pub carry_emotion: bool,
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
            pause_sec: 0.25,
            max_chars: 440,
            sanitize: SanitizeOptions::default(),
            carry_emotion: true,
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
    pub request_id: Option<String>,
    pub warnings: Vec<String>,
    pub retries: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_base64: Option<String>,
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
    pub total_ms: u64,
    pub chunks: Vec<ChunkReport>,
}

#[derive(Deserialize)]
struct RestTtsResponse {
    request_id: Option<String>,
    audios: Vec<String>,
    warnings: Option<Vec<String>>,
}

#[derive(Clone)]
pub struct BulbulSafeClient {
    http: reqwest::Client,
    config: Arc<ClientConfig>,
    semaphore: Arc<Semaphore>,
}

impl BulbulSafeClient {
    pub fn new(config: ClientConfig) -> Result<Self, BulbulError> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .build()?;
        let semaphore = Arc::new(Semaphore::new(config.max_in_flight.max(1)));
        Ok(Self {
            http,
            config: Arc::new(config),
            semaphore,
        })
    }

    pub fn from_env() -> Result<Self, BulbulError> {
        Self::new(ClientConfig::from_env()?)
    }

    pub fn api_key(&self) -> &str {
        &self.config.api_key
    }

    pub fn max_in_flight(&self) -> usize {
        self.config.max_in_flight
    }

    /// Validate and auto-repair request parameters before hitting the network.
    pub fn prepare_request(&self, text: &str, opts: &SpeakOptions) -> PreparedRequest {
        let mut guards = Vec::new();
        let mut language_code = opts.language_code.clone();
        let mut speaker = opts
            .speaker
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| recommended_reader(&language_code).to_string());
        let mut sample_rate = opts.speech_sample_rate;
        let codec = opts.output_audio_codec.to_lowercase();
        let mut loudness = opts.loudness;

        if opts.model == "bulbul:v4-pro" {
            if language_code == "as-IN" {
                guards.push(
                    "Assamese 'as-IN' returns 400 on bulbul:v4-pro; routed via 'bn-IN'".to_string(),
                );
                language_code = "bn-IN".to_string();
            }
            if !is_valid_pro_speaker(&speaker) {
                let fallback = recommended_reader(&language_code);
                guards.push(format!(
                    "Unsupported Pro speaker '{speaker}' replaced with '{fallback}'"
                ));
                speaker = fallback.to_string();
            }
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
                "Loudness {loudness:.2} clamped to {:.2} to prevent verified PCM clipping",
                self.config.max_safe_loudness
            ));
            loudness = self.config.max_safe_loudness;
        }

        let payload = TtsPayload {
            text: text.to_string(),
            language_code,
            model: opts.model.clone(),
            speaker,
            pace: opts.pace.clamp(0.5, 2.0),
            pitch: opts.pitch.clamp(-0.5, 0.5),
            loudness: loudness.clamp(0.1, 2.5),
            speech_sample_rate: sample_rate,
            output_audio_codec: codec,
            output_audio_bitrate: if opts.mode == ApiMode::Stream {
                opts.output_audio_bitrate.clone()
            } else {
                None
            },
        };

        PreparedRequest {
            mode: opts.mode,
            payload,
            guards,
        }
    }

    /// Synthesize a single `<= 500`-char chunk behind the `max_in_flight` semaphore.
    pub async fn synthesize_chunk(
        &self,
        text: &str,
        opts: &SpeakOptions,
    ) -> Result<(Vec<u8>, ChunkReport, Vec<String>), BulbulError> {
        if self.config.api_key.is_empty() {
            return Err(BulbulError::MissingApiKey);
        }
        let prepared = self.prepare_request(text, opts);
        let url = match prepared.mode {
            ApiMode::Rest => format!("{}/text-to-speech", self.config.base_url),
            ApiMode::Stream => format!("{}/text-to-speech/stream", self.config.base_url),
        };

        let _permit = self
            .semaphore
            .acquire()
            .await
            .expect("semaphore never closed");

        for attempt in 0..=self.config.max_retries {
            let t0 = Instant::now();
            let resp = self
                .http
                .post(&url)
                .header("api-subscription-key", &self.config.api_key)
                .json(&prepared.payload)
                .send()
                .await;

            let resp = match resp {
                Ok(r) => r,
                Err(err) if attempt < self.config.max_retries && (err.is_timeout() || err.is_connect()) => {
                    tokio::time::sleep(Duration::from_millis(750 * (1u64 << attempt))).await;
                    continue;
                }
                Err(err) => return Err(BulbulError::Http(err)),
            };

            let status = resp.status().as_u16();
            let headers_ms = t0.elapsed().as_millis() as u64;

            if matches!(status, 429 | 503 | 504) && attempt < self.config.max_retries {
                let wait_ms = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .map(|secs| secs * 1000)
                    .unwrap_or_else(|| 750 * (1u64 << attempt));
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                continue;
            }

            if !resp.status().is_success() {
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
            }

            let header_req_id = resp
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);

            if prepared.mode == ApiMode::Stream {
                let warnings: Vec<String> = resp
                    .headers()
                    .get("x-tts-warnings")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
                    .unwrap_or_default();

                let mut stream = resp.bytes_stream();
                let mut audio = Vec::new();
                let mut first_chunk_ms: Option<u64> = None;
                while let Some(part) = stream.next().await {
                    let bytes = part?;
                    if first_chunk_ms.is_none() {
                        first_chunk_ms = Some(t0.elapsed().as_millis() as u64);
                    }
                    audio.extend_from_slice(&bytes);
                }
                let latency_ms = t0.elapsed().as_millis() as u64;
                let report = ChunkReport {
                    index: 0,
                    text: prepared.payload.text.clone(),
                    chars: prepared.payload.text.chars().count(),
                    emotion: "neutral".to_string(),
                    headers_ms,
                    first_chunk_ms: first_chunk_ms.unwrap_or(headers_ms),
                    latency_ms,
                    request_id: header_req_id,
                    warnings,
                    retries: attempt,
                    audio_base64: None,
                };
                return Ok((audio, report, prepared.guards));
            }

            let parsed: RestTtsResponse = resp.json().await?;
            let audio_b64 = parsed.audios.first().cloned().unwrap_or_default();
            let audio = base64::engine::general_purpose::STANDARD.decode(&audio_b64)?;
            let latency_ms = t0.elapsed().as_millis() as u64;
            let report = ChunkReport {
                index: 0,
                text: prepared.payload.text.clone(),
                chars: prepared.payload.text.chars().count(),
                emotion: "neutral".to_string(),
                headers_ms,
                first_chunk_ms: latency_ms,
                latency_ms,
                request_id: parsed.request_id.or(header_req_id),
                warnings: parsed.warnings.unwrap_or_default(),
                retries: attempt,
                audio_base64: None,
            };
            return Ok((audio, report, prepared.guards));
        }

        Err(BulbulError::Api {
            status: 503,
            message: "exhausted retries".to_string(),
        })
    }

    /// High-level narration pipeline for long chapters or books:
    /// sanitize -> Unicode chunk (<500 chars) -> semaphore-bounded parallel TTS -> stitch WAV -> clip audit.
    pub async fn speak(
        &self,
        long_text: &str,
        opts: &SpeakOptions,
        include_chunk_audio: bool,
    ) -> Result<SpeakResult, BulbulError> {
        let t0 = Instant::now();
        let sanitized = sanitize_for_bulbul(long_text, &opts.sanitize);
        if sanitized.text.is_empty() {
            return Err(BulbulError::EmptyText);
        }

        let chunks = chunk_text(
            &sanitized.text,
            &ChunkOptions {
                max_chars: opts.max_chars,
                carry_emotion: opts.carry_emotion,
            },
        );

        let mut chunk_opts = opts.clone();
        if chunks.len() > 1 && chunk_opts.output_audio_codec == "wav" {
            chunk_opts.mode = ApiMode::Rest;
        }

        let mut handles = Vec::with_capacity(chunks.len());
        for ch in chunks {
            let client = self.clone();
            let o = chunk_opts.clone();
            handles.push(tokio::spawn(async move {
                let (audio, mut report, guards) = client.synthesize_chunk(&ch.text, &o).await?;
                report.index = ch.index;
                report.emotion = ch.emotion;
                if include_chunk_audio {
                    report.audio_base64 =
                        Some(base64::engine::general_purpose::STANDARD.encode(&audio));
                }
                Ok::<_, BulbulError>((audio, report, guards))
            }));
        }

        let mut audio_parts = Vec::with_capacity(handles.len());
        let mut reports = Vec::with_capacity(handles.len());
        let mut repairs = sanitized.repairs;
        let mut warnings = Vec::new();
        let mut request_ids = Vec::new();

        for handle in handles {
            let (audio, report, guards) = handle.await.expect("task join failed")?;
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
        let audio = if codec == "wav" {
            stitch_wav_buffers(&audio_parts, chunk_opts.pause_sec)?
        } else {
            audio_parts.into_iter().flatten().collect()
        };

        let clipping = if codec == "wav" {
            inspect_wav_clipping(&audio).ok()
        } else {
            None
        };

        let mime_type = match codec.as_str() {
            "mp3" => "audio/mpeg",
            "flac" => "audio/flac",
            "aac" => "audio/aac",
            "opus" => "audio/opus",
            _ => "audio/wav",
        }
        .to_string();

        Ok(SpeakResult {
            audio,
            mime_type,
            sanitized_text: sanitized.text,
            repairs,
            warnings,
            request_ids,
            clipping,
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
}
