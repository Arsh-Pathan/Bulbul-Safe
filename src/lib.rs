//! `bulbul-safe` — Production reliability SDK for Sarvam AI `bulbul:v4-pro` TTS.
//!
//! Guards against live-verified Pre-GA failure modes including undocumented
//! in-flight concurrency limits (`4`), HTML/SSML literal read-out, neural
//! gibberish on unsupported `[BRACKET]` tags, 500-character Indic Unicode
//! chunking limits, emotion decay across long texts, and hard PCM clipping.

pub mod chunker;
pub mod sanitizer;
pub mod voices;
pub mod wav;
