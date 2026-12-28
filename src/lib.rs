//! `bulbul-safe`: unofficial Rust SDK, DSP stitcher, and evaluation harness for
//! Sarvam AI `bulbul:v4-pro` (and `bulbul:v4-flash`) TTS.
//!
//! Guards against live-probed pre-GA behaviors:
//! - In-flight concurrency cap (`4` concurrent requests before HTTP 429)
//! - Literal read-out of HTML/SSML tags and mispronounced `[BRACKET]` directives
//! - 500-character Indic Unicode chunking limit on `bulbul:v4-pro`
//! - `as-IN` HTTP 400 routing requirement (`bn-IN` with Assamese speakers)
//! - Inter-sample and hard PCM clipping with `warnings: []`

pub mod chunker;
pub mod client;
pub mod dsp;
pub mod eval;
pub mod normalizer;
pub mod refiner;
pub mod sanitizer;
#[cfg(feature = "companion")]
pub mod sarvam;
pub mod voices;
pub mod wav;

pub use chunker::{BoundaryKind, ChunkOptions, TextChunk, chunk_text};
pub use client::{
    ApiMode, BulbulError, BulbulSafeClient, ChunkReport, CircuitState, ClientConfig, ModelSpec,
    SpeakOptions, SpeakResult, TelemetrySummary,
};
pub use dsp::{
    AudioMetrics, CrossfadeConfig, apply_loudness_and_true_peak, measure_audio_metrics,
    spectral_hf_ratio, stitch_pcm_crossfade,
};
pub use eval::{
    DurationAnomaly, EvalCase, EvalCaseResult, EvalReport, EvalSuite, RegressionDiff,
    WerCerMetrics, check_duration_anomaly, compare_reports, compute_wer_cer,
    detect_repetition_loops,
};
pub use normalizer::{
    NormalizeEvent, NormalizeResult, normalize_indic_text, normalize_indic_text_for_lang,
};
pub use refiner::{
    RefineMode, RefineOptions, RefineResult, RefinementViolation, build_refine_system_prompt,
    verify_refinement,
};
pub use sanitizer::{
    SanitizeEvent, SanitizeOptions, SanitizedText, sanitize_for_bulbul, strip_bulbul_tags,
};
#[cfg(feature = "companion")]
pub use sarvam::{
    DictateResult, DocumentParseResult, PrismTtsAnalysis, RetrievedPassage, SarvamCompanionClient,
    TranscribeResult, TranslateStyle,
};
pub use voices::{
    PRO_SPEAKERS, SUPPORTED_LANGUAGES, VoiceInfo, is_valid_pro_speaker, list_voices,
    recommended_reader,
};
pub use wav::{ClippingReport, apply_headroom_ceiling, inspect_wav_clipping, stitch_wav_buffers};
