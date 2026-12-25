//! `bulbul-safe` — Production reliability SDK for Sarvam AI `bulbul:v4-pro` TTS.
//!
//! Guards against live-verified Pre-GA failure modes including undocumented
//! in-flight concurrency limits (`4`), HTML/SSML literal read-out, neural
//! gibberish on unsupported `[BRACKET]` tags, 500-character Indic Unicode
//! chunking limits, emotion decay across long texts, and hard PCM clipping.

pub mod chunker;
pub mod client;
pub mod sanitizer;
pub mod sarvam;
pub mod voices;
pub mod wav;

pub use chunker::{ChunkOptions, TextChunk, chunk_text};
pub use client::{
    ApiMode, BulbulError, BulbulSafeClient, ChunkReport, ClientConfig, SpeakOptions, SpeakResult,
    TelemetrySummary,
};
pub use sanitizer::{SanitizeOptions, SanitizedText, sanitize_for_bulbul, strip_bulbul_tags};
pub use sarvam::{DocumentParseResult, SarvamCompanionClient, TranscribeResult, TranslateStyle};
pub use voices::{
    PRO_SPEAKERS, SUPPORTED_LANGUAGES, VoiceInfo, is_valid_pro_speaker, list_voices,
    recommended_reader,
};
pub use wav::{ClippingReport, apply_headroom_ceiling, inspect_wav_clipping, stitch_wav_buffers};
