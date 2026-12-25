# Changelog

## [0.3.0] — 2026-12-25

### Added
- **Sarvam Document AI (`/doc-ai/v1/job/parse`) integration:** New `SarvamCompanionClient::parse_document` (with polling and page/reading-order block sorting), CLI `parse` subcommand, PDF/image support in `bulbul-safe speak`, and `POST /api/parse-document` + **Upload PDF / Photo / Text** in DrishtiBook (`v0.5.0`).
- **Zero-dependency Python companion SDK (`sdk/python/`):** Stdlib-only `bulbul_safe.py` mirroring the 224-speaker catalog, sanitizer, Indic chunker, `asyncio.Semaphore(4)`, `as-IN` -> `bn-IN` routing, WAV stitcher, and honest clipping telemetry (`5/5` unit tests).
- **Assamese (`as-IN`) language support:** Added `as-IN` (`অসমীয়া`) to `SUPPORTED_LANGUAGES` (12 total: English + 11 Indian languages) and `recommended_reader("as-IN") == "kangkana_as_conversational"`.
- **10-probe live audit (`audit-evidence.json`):** Expanded `bulbul-safe audit` with `opus_22050_error`, `stream_32000_cap`, `unicode_500_vs_501_limit`, and `whisper_rms_drift`, recording full un-truncated `request_id`s.
- **CLI flags:** Exposed `--mode`, `--codec`, `--pitch`, `--dict-id`, and `--translate` on `speak`, printed `request_id`s, and fixed `batch` stem collisions.

### Fixed
- **Shared `Semaphore(4)` in DrishtiBook:** Moved `BulbulSafeClient` and `SarvamCompanionClient` into `AppState` (plus bounded per-key session cache and `12,000`-char chapter limit) so concurrent requests cannot bypass the 4 in-flight cap.
- **Honest DSP clipping telemetry:** `speak()` now inspects raw upstream WAV peaks **before** applying the `-0.8 dBFS` output headroom ceiling and preserves `raw_peak` and `raw_clipped_samples` on `ClippingReport`; added `bits_per_sample == 16` check (`WavError::UnsupportedBitDepth`).
- **Raw A/B bypass fairness:** Uses `"language_code"`, sends `pitch: 0.0` and `speech_sample_rate: 22050`, forwards real API `warnings`, and bypasses retry/chunking helpers on translate.
- **Assamese default voice bug:** Resolved `recommended_reader("as-IN")` before rewriting `as-IN` -> `bn-IN`.
- **Multi-chunk non-WAV concat:** Switches multi-chunk synthesis to WAV instead of raw-concatenating MP3/OPUS headers.
- **Sanitizer edge cases:** Strips HTML comments and `<!DOCTYPE>`, replaces `|` only on table lines, decodes `&deg;`/`&le;`/`&ge;` before STEM normalization and `&lt;`/`&gt;`/numeric entities after tag stripping, and preserves prose adjectives like `(soft)`.
- **Companion retries & `Retry-After` cap:** Added `[400, 900]` ms retries to `chat()` and `transcribe()`, `॥` + char-boundary fallback splitting in `translate_with_style()`, and capped `Retry-After` sleeps at `10s`.
- **DrishtiBook UI & reproducibility:** Fixed `/api/preview-voice` `"speaker"` response, Spacebar resume tracking, Safari `MediaRecorder` MIME negotiation, `URL.revokeObjectURL` cleanup, stale `#voiceSearch` clearing on sample clicks, bumped `max_tokens` for Indic JSON, added explicit `"Community-built on Sarvam AI (unofficial)"` attribution, committed `Cargo.lock`, switched `Dockerfile` to `--release`, and removed the unused `examples/drishtibook-demo/` shell.

## [0.2.0] — 2026-12-25

### Added
- Authoritative 224-speaker catalog for `bulbul:v4-pro` (`src/voices.rs`).
- Unicode-safe Indic sentence/clause chunker with active emotion tag carry-over (`src/chunker.rs`).
- Pure-Rust 16-bit PCM WAV stitcher, headroom ceiling, and clipping inspector (`src/wav.rs`).
- `mayura:v1` (`code-mixed` Hinglish / `modern-colloquial`) and `sarvam-translate:v1` translation helper (`src/sarvam.rs`).
- DrishtiBook open-book web UI with live `bulbul-safe: ON/OFF` toggle, Warm Paper mode, High Contrast mode, and Sarvam.ai flagship light theme.
- GitHub Actions CI (`fmt`, `clippy -D warnings`, `test`, release build).
