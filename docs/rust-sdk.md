# Rust SDK Guide

`bulbul-safe` (`v0.4.1`) requires Rust `1.88+`.

## Cargo Dependency

Default build (includes optional Sarvam companion APIs: `Document AI`, `Mayura`, `Sarvam Translate`, `Sarvam 105B`, `Sarvam Prism`, `Dictate`, `Token Factory`, `Saaras`):

```toml
[dependencies]
bulbul-safe = { git = "https://github.com/Arsh-Pathan/Bulbul-Safe" }
```

Core-only TTS build (omits `reqwest/multipart` and `src/sarvam.rs`):

```toml
[dependencies]
bulbul-safe = { git = "https://github.com/Arsh-Pathan/Bulbul-Safe", default-features = false }
```

## Main Entry Points

- `BulbulSafeClient::from_env()` / `BulbulSafeClient::new(ClientConfig)`
- `client.speak(text, &SpeakOptions, include_chunk_audio)` — full pipeline with language-aware sanitize/normalize, chunk, AIMD transport, `spawn_blocking` DSP stitching, and acoustic report
- `client.synthesize_stream_with_callback(text, &SpeakOptions, on_chunk)` — incremental streaming via `/text-to-speech/stream`
- `SarvamCompanionClient` (`feature = "companion"`) — `refine_for_tts`, `prism_analyze_tts`, `embed`, `dictate`, `transcribe_with_mode`, `translate_with_style`, `parse_document`, `chat_with_options`
- `sanitize_for_bulbul(text, &SanitizeOptions)` — offline sanitization with optional `language_code` returning `SanitizedText`
- `normalize_indic_text_for_lang(text, Option<&str>)` — language-aware Indian numbering, INR, dates, OTPs, URLs, and multi-script danda (plus `normalize_indic_text(text)` defaulting to English)
- `verify_refinement(orig, cand, &RefineOptions)` — deterministic zero-hallucination/zero-tag-injection guardrail for LLM-refined text (`RefineMode`: `CleanOcr`, `Spoken`, `Hinglish`, `TableToProse`)
- `chunk_text(text, &ChunkOptions)` — Unicode scalar chunking with `BoundaryKind` and emotion stack
- `list_voices(lang, domain, query)` / `recommended_reader(lang)` — 224 API-validated `bulbul:v4-pro` speakers
- `inspect_wav_clipping(&bytes)` — standalone PCM16 acoustic analysis (peak, clipping, LUFS, true-peak dBTP, DC offset, active speech ratio, HF ratio)

## Client & Speak Configuration (`ClientConfig`, `SpeakOptions`)

- `api_key`: Sarvam subscription key (also read from `SARVAM_API_KEY`)
- `base_url`: Defaults to `https://api.sarvam.ai` (trailing slashes trimmed automatically)
- `max_in_flight`: Defaults to `4` for `bulbul:v4-pro`
- `connect_timeout` / `timeout`: Explicit HTTP timeouts
- `SpeakOptions.pause_override_sec`: `Some(0.0)` triggers direct 15 ms Hann overlap-add crossfade; `None` uses punctuation-aware pauses (or legacy `pause_sec > 0.0`)
- `SpeakOptions.enable_preprocessing`: Optional pass-through for Sarvam's server-side preprocessing flag
- Circuit breaker thresholds and cooldown duration

## Typed Errors (`BulbulError`)

- `MissingApiKey`
- `EmptyText`
- `EmptyAudio`
- `UnsupportedCodec(String)`
- `InvalidParameter(&'static str)`
- `CircuitOpen { retry_after_ms }`
- `Api { status, message }`
- `Wav(WavError)`
- `Http(reqwest::Error)`
- `Base64(base64::DecodeError)`
- `TaskJoin(String)`

## Streaming Example

```rust
use bulbul_safe::{ApiMode, BulbulSafeClient, SpeakOptions};

let client = BulbulSafeClient::from_env()?;
let mut total_bytes = 0usize;
let (report, _guards) = client
    .synthesize_stream_with_callback(
        "Hello from streaming bulbul-safe.",
        &SpeakOptions {
            mode: ApiMode::Stream,
            language_code: "en-IN".into(),
            speech_sample_rate: 24_000, // stream cap enforced <= 24000 Hz
            output_audio_codec: "mp3".into(),
            ..Default::default()
        },
        |chunk| total_bytes += chunk.len(),
    )
    .await?;
```
