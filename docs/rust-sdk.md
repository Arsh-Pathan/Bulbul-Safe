# Rust SDK Guide

`bulbul-safe` (`v0.4.0`) requires Rust `1.88+`.

## Cargo Dependency

Default build (includes optional Sarvam companion APIs: `Document AI`, `Mayura`, `Sarvam Translate`, `Sarvam 105B`, `Saaras`):

```toml
[dependencies]
bulbul-safe = { git = "https://github.com/Arsh-Pathan/Bulbul-Safe", tag = "v0.4.0" }
```

Core-only TTS build (omits `reqwest/multipart` and `src/sarvam.rs`):

```toml
[dependencies]
bulbul-safe = { git = "https://github.com/Arsh-Pathan/Bulbul-Safe", tag = "v0.4.0", default-features = false }
```

## Main Entry Points

- `BulbulSafeClient::from_env()` / `BulbulSafeClient::new(ClientConfig)`
- `client.speak(text, &SpeakOptions, include_chunk_audio)` — full pipeline with sanitize, normalize, chunk, AIMD transport, stitching, and acoustic report
- `client.synthesize_stream_with_callback(...)` — incremental streaming via `/text-to-speech/stream`
- `sanitize_for_bulbul(text, &SanitizeOptions)` — offline sanitization returning `SanitizedText` (`text`, `events`, `repairs`, `char_count`, `has_speakable_text`)
- `normalize_indic_text(text)` — Indian 2-2-3 numbers, INR, dates, OTPs, URLs, Devanagari danda
- `chunk_text(text, &ChunkOptions)` — Unicode scalar chunking with `BoundaryKind` and emotion stack
- `list_voices(lang, domain, query)` / `recommended_reader(lang)` — 224 API-validated `bulbul:v4-pro` speakers
- `inspect_wav_clipping(&bytes)` — standalone PCM16 acoustic analysis (peak, clipping, LUFS, true-peak dBTP, DC offset, active speech ratio, HF ratio)

## Client Configuration (`ClientConfig`)

- `api_key`: Sarvam subscription key (also read from `SARVAM_API_KEY`)
- `base_url`: Defaults to `https://api.sarvam.ai` (trailing slashes trimmed automatically)
- `max_in_flight`: Defaults to `4` for `bulbul:v4-pro`
- `connect_timeout` / `read_timeout`: Explicit HTTP timeouts
- Circuit breaker thresholds and cooldown duration

## Typed Errors (`BulbulError`)

- `MissingApiKey`
- `EmptyText`
- `UnsupportedCodec(String)`
- `InvalidParameter(&'static str)`
- `CircuitOpen { retry_after_ms }`
- `Api { status, message }`
- `Wav(WavError)`
- `Http(reqwest::Error)`

## Streaming Example

```rust
use bulbul_safe::{ApiMode, BulbulSafeClient, SpeakOptions};

let client = BulbulSafeClient::from_env()?;
let mut total_bytes = 0usize;
let res = client
    .synthesize_stream_with_callback(
        "Hello from streaming bulbul-safe.",
        &SpeakOptions {
            mode: ApiMode::Stream,
            language_code: "en-IN".into(),
            speech_sample_rate: 24_000, // stream cap enforced <= 24000 Hz
            output_audio_codec: "mp3".into(),
            ..Default::default()
        },
        0,
        |chunk| total_bytes += chunk.len(),
    )
    .await?;
```
