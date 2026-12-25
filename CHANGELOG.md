# Changelog

## v0.4.0 — 2026-12-26

Production hardening release focused on DSP fidelity, transport resilience, CI evaluation, and Rust/Python parity.

### Added
- `src/normalizer.rs`: Indian 2-2-3 lakh/crore number parser, INR currency, percentages, strict `DD/MM/YYYY` dates, abbreviations, OTP/PIN digit spacing, URLs/emails, smart quotes, Devanagari danda normalization, and Bulbul tag masking.
- `src/dsp.rs`: Arbitrary-sample-rate ITU-R BS.1770-4 K-weighting and gated integrated LUFS, 48-tap 4x Kaiser-sinc polyphase FIR true-peak (`dBTP`), `-52 dBFS` edge-silence trim, zero-crossing alignment, 15 ms Hann crossfade stitching, TPDF-dithered loudness normalization, `spectral_hf_ratio`, and `active_speech_ratio`.
- `src/eval.rs`: Wagner-Fischer `compute_wer_cer`, 3-gram repetition loop detector, Modified Z-score duration anomaly detector, `EvalSuite` / `EvalReport`, baseline regression diffing, JUnit XML and Markdown emitters, and percentile helpers (`p50`/`p95`/`p99`).
- `tests/golden_suite.json`: 12 evaluation cases across safety, Indic text normalization, code-mix, chunking, routing, multilingual, and acoustic checks.
- `fixtures/parity.json`: Shared cross-language test fixture executed by both Rust (`tests/integration.rs`) and Python (`sdk/python/test_bulbul_safe.py`).
- `bulbul-safe` CLI commands: `eval`, `bench`, `sync-voices`, plus `--dry-run`, `--json`, `--target-lufs`, `--no-crossfade`, `--no-normalize`, `--no-sanitize`, and stdin (`-`) support on `speak`.
- `sdk/python/pyproject.toml`: Stdlib-only Python packaging metadata matching `v0.4.0`.
- `docs/` engineering documentation: `architecture.md`, `dsp-and-eval.md`, `rust-sdk.md`, `python-sdk.md`, `cli-and-ci.md`.
- DrishtiBook routes `/docs` (documentation, live `POST /api/sandbox` inspector, and `GET /api/audit-evidence` explorer) and `/demo` (inline walkthrough video player).
- Optional Cargo feature `companion` (`default = ["companion"]`) so core TTS users can compile with `--no-default-features` without `multipart`.

### Changed
- `src/sanitizer.rs`: Structured `SanitizeEvent` output, entity decoding before HTML stripping with `&lt;emotion&gt;` neutralization, allowlist-based HTML/SSML stripping (preserves `x<y`, `vector<int>`, `a || b`, `[sic]`, `[Note]`, `[1]`).
- `src/chunker.rs`: `BoundaryKind` metadata, model-aware limits (`440` for `v4-pro`, `2450` for `v4-flash`), token-safe splitting that keeps embedded `<emotion>` and `[SOUND]` tags intact, top-active-emotion carry-over so nested stacks stay within `max_chars`, orphan closing tag suppression, Urdu full-stop (`۔`) handling, and abbreviation/decimal/list guards.
- `src/client.rs`: AIMD adaptive concurrency limiter with shared cooldown outside the permit slot, RFC 9110 `Retry-After` (seconds and HTTP-date), full-jitter backoff on `429|502|503|504`, 3-state circuit breaker (`BulbulError::CircuitOpen`), `JoinSet` sibling cancellation, finite/codec/empty-audio validation, and `TelemetrySummary` percentiles (`ttfb_p50`/`p95`, `rtf_p50`/`p95`).
- `src/wav.rs`: Strict `wFormatTag == 1`, non-zero rate/channel checks, `bits_per_sample == 16` verification across all chunks, odd-PCM rejection, and expanded `ClippingReport` (`raw_true_peak_dbtp`, `true_peak_dbtp`, `raw_lufs`, `lufs`, `dc_offset`, `active_speech_ratio`, `spectral_hf_ratio`).
- `src/sarvam.rs`: Unified retry helper honoring `Retry-After`, sticky `mayura:v1` -> `sarvam-translate:v1` fallback on `400|422`, and Document AI running header/footer/page-number skipping.
- `sdk/python/bulbul_safe.py`: Parity with `v0.4.0` for the 224-voice catalog, entity/math-safe sanitizer, Indic normalizer, Unicode chunker, `http.client` pooling, `/text-to-speech/stream` mode, typed errors, AIMD + circuit breaker, finite-number validation, ungated K-weighted LUFS + Hann crossfade, and `compute_wer_cer`. (Full BS.1770-4 gated LUFS, 4x true-peak `dBTP`, edge-silence trim, zero-crossing alignment, and TPDF dithering run in Rust.)
- `examples/drishtibook/main.rs`: Bounded FIFO `SessionCache`, aligned `10 MiB` upload / `15 MiB` body limits, upstream HTTP status forwarding, no double-sanitization before translation, and neutral raw-mode default speaker.
- `Dockerfile`: Builds both `bulbul-safe` CLI and `drishtibook`, copies `audit-evidence.json`, runs as non-root `appuser`, and defines a `/api/health` check.
- `.github/workflows/ci.yml`: Runs `cargo fmt --check`, `--no-default-features`, `clippy -D warnings`, `cargo test --all-targets`, release CLI build, and Python `unittest`.

### Fixed
- Escaped HTML entities (`&lt;angry&gt;`) could previously turn into live emotion tags after unescaping.
- Chunker token splitting could previously bisect embedded closing tags such as `</whisper>`.
- Word-error-rate alignment now strips HTML tags before computing edit distance.
- DrishtiBook session cache no longer clears all active users when exceeding 64 keys.
