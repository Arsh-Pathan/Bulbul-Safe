# Architecture

`bulbul-safe` sits between application code and Sarvam AI's TTS endpoints as a deterministic pre-flight, transport, DSP, and evaluation pipeline.

```text
Raw text / HTML / Markdown / PDF
        |
        v
[0] Optional Guarded LLM Refiner (src/refiner.rs core verifier + src/sarvam.rs feature = "companion")
    - sarvam-105b-conversations proposal at temperature 0.0
    - Deterministic Indic-digit-folded numeric, tag-injection, length & preamble verification
    - Automatic fallback to deterministic sanitize_for_bulbul on any violation
        |
        v
[1] Sanitizer (src/sanitizer.rs)
    - Neutralizes escaped &lt;emotion&gt; &amp; &#91;SOUND&#93; tags before entity decode
    - Strips comments, DOCTYPE, script/style, allowlisted HTML/SSML, attributed emotion tags
    - Preserves math comparisons (x<y), 2 * 3 * 4, __init__, vector<int>, a || b, [sic]/[NCERT]
    - Maps vocal cue aliases, drops unknown [BRACKET] directives
    - Emits structured SanitizeEvent records
        |
        v
[2] Language-Aware Indic Text Normalizer (src/normalizer.rs)
    - Masks Bulbul <emotion> / [SOUND] tags during rewrites
    - en-IN: Indian 2-2-3 lakh/crore numbers, INR, %, DD/MM/YYYY dates, URLs/emails
    - hi-IN: Hindi currency (रुपये/लाख/करोड़), %, डॉक्टर, STEM terms
    - Other Indic scripts: punctuation/OTP/URL cleanup only (never splices English words)
    - Supports Devanagari, Bengali/Assamese, Gurmukhi, and Odia danda repair
        |
        v
[3] Unicode Chunker (src/chunker.rs)
    - Scalar character counting (440 pro / 2450 flash)
    - Guards abbreviations (Dr., Rs., Fig.), decimals (3.14), list prefixes
    - Handles Indic danda (।, ॥), Urdu full stop (۔), and quoted endings
    - Emotion tag stack carries active tone; suppresses orphan closing-tag chunks
    - Never bisects embedded <tag> or [TAG] tokens during long-run splits
        |
        v
[4] Adaptive Transport (src/client.rs)
    - Resolves as-IN default speaker before rewriting language_code -> bn-IN
    - Clamps loudness <= 1.5, upgrades OPUS 22050 Hz -> 24000 Hz, clamps stream <= 24000 Hz
    - AIMD concurrency limiter (max 4 in-flight) with shared cooldown outside slot
    - RFC 9110 Retry-After (seconds + HTTP-date) + full-jitter backoff (429/502/503/504)
    - 3-state circuit breaker (Closed -> Open -> Half-Open)
    - JoinSet sibling cancellation on fatal chunk error
        |
        v
[5] Pure-Rust DSP & WAV Stitcher (src/wav.rs, src/dsp.rs)
    - Strict PCM16 validation (wFormatTag == 1, non-zero rate/ch, 16-bit across all chunks)
    - Trims excess edge silence (-52 dBFS) + zero-crossing align + 15 ms Hann crossfade
    - Punctuation-aware inter-chunk pauses (clause / sentence / paragraph)
    - BS.1770-4 gated integrated LUFS + 48-tap 4x Kaiser-sinc true-peak dBTP
    - TPDF-dithered loudness normalization & ceiling
        |
        v
[6] Evaluation Harness (src/eval.rs, src/bin/bulbul-safe.rs)
    - Wagner-Fischer WER/CER (HTML-stripped & Indic-digit-folded alignment)
    - 3-gram repetition loop detection
    - Modified Z-score duration anomaly check
    - JSON, JUnit XML, Markdown outputs & baseline diffing
```

## Concurrency & Failure Handling

- **AIMD Limiter:** Starts within the configured ceiling (`<= 4`). Successful requests increment the window additively after a clean streak; HTTP `429` cuts the window multiplicatively and records a shared `cooldown_until` timestamp outside the semaphore permit so sleeping tasks do not starve active slots (`503` retries with backoff).
- **Circuit Breaker:** Tracks the failure rate over a sliding window of recent outcomes. When the threshold trips, calls fail fast with `BulbulError::CircuitOpen` until the cooldown elapses, then two consecutive half-open probe successes close the breaker (a failure re-opens it).
- **Sibling Cancellation:** Multi-chunk `speak()` runs chunks on a `tokio::task::JoinSet`. On any error escaping `synthesize_chunk`, `set.abort_all()` cancels remaining in-flight tasks immediately to avoid wasted quota.

## Feature Flags

- `default = ["companion"]` — Enables `src/sarvam.rs` (`Document AI`, `mayura:v1`, `sarvam-translate:v1`, `sarvam-105b-conversations`, `sarvam-prism`, `dictate-v1`, `embeddinggemma-2`, `saaras:v3`) and `reqwest/multipart`.
- `--no-default-features` — Compiles only the core `bulbul:v4-pro` / `v4-flash` TTS client, sanitizer, normalizer, chunker, DSP, and eval harness.

## Parity Strategy

Both Rust (`tests/integration.rs`) and Python (`sdk/python/test_bulbul_safe.py`) execute the exact same test cases from [`fixtures/parity.json`](../fixtures/parity.json) covering sanitization, math/code preservation, Indic normalization, chunking, `verify_refinement`, `detect_repetition_loops`, and WER/CER calculation.
