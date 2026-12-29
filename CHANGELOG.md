# Changelog

## v0.4.1 — 2026-12-28

> Hardening update (2026-12-29): closed final-audit gaps across Rust/Python/DrishtiBook (escaped `&lsqb;`/`&rsqb;` & Markdown-obfuscated tag neutralization, `</tag>` sentence split & nested closing-tag loop, `MAX_STITCH_SAMPLES` / WAV headroom guards, `effective_chunk_chars` & `max_chunks` enforcement, proxy-aware rate limiting + per-route `DefaultBodyLimit` + CSP/Referrer-Policy, `eval --compare --json` regression flags), expanded `tests/golden_suite.json` to 18 golden cases, upgraded all 9 examples & UI presets, and fixed LLM UI/a11y/state issues with zero look-wise changes.

### Added
- `src/refiner.rs`: Optional LLM raw-text refinement layer (`sarvam-105b-conversations` at `temperature: 0.0`) with 4 modes (`clean-ocr`, `spoken`, `hinglish`, `table-to-prose`) and deterministic zero-hallucination/zero-tag-injection guardrails (`verify_refinement`), automatic fallback to `sanitize_for_bulbul`, CLI subcommand `bulbul-safe refine`, `POST /api/refine`, and optional `refine`/`refine_mode` on `/api/narrate`.
- `sdk/python/bulbul_safe.py`: Stdlib parity for `verify_refinement` and `RefinementViolation`, plus explicit vocal/stage-direction allowlist and `&amp;` query-URL handling.
- Interactive `/demos/` A/B workbench (`web/src/app/demos/page.tsx`) with 6 live workloads, editable input + Reset, one-click `Run A/B`, `Run Sarvam Prism`, `Refine (LLM)`, and expected raw HTTP 400 explanations.
- 5 new runnable examples (`examples/prescription_care_voice.rs`, `examples/ci_eval_gate.rs`, `examples/prism_director_pipeline.rs`, `sdk/python/examples/voice_agent_quickstart.py`, `sdk/python/examples/batch_upi_alerts.py`) bringing the repo to 10 examples total.
- Reader `Refine (LLM)` button and mode selector in `web/src/app/page.tsx`.
- Integration test in `tests/integration.rs` covering out-of-order `embeddinggemma-2` index sorting, valid LLM refinement acceptance, deterministic fallback on altered numbers + injected tags, `sarvam-prism` ranked regional voice fallback (`bn-IN`), and `saaras:v3` `mode` multipart forwarding.
- Language-aware normalization (`normalize_indic_text_for_lang`, `SanitizeOptions::language_code`) across Rust & Python: native Hindi words (`रुपये`, `लाख`, `करोड़`, `प्रतिशत`, `डिग्री सेल्सियस`, `डॉक्टर`), regional-script passthrough (no English spliced into Tamil/Telugu/Bengali/Marathi/Assamese), and Bengali/Gurmukhi/Odia danda repair.
- `SpeakOptions.pause_override_sec` (`Some(0.0)` directly triggers 15 ms Hann overlap-add crossfade) and `SpeakOptions.enable_preprocessing`.
- `SarvamCompanionClient::transcribe_with_mode` (`verbatim` / `codemix`) wired into `bulbul-safe eval --asr-verify` and `audit`.
- Per-IP rate limiting (30 req/min on default server key) and raw-mode semaphore cap (`4`) in `examples/drishtibook/main.rs`.
- Inline YouTube privacy-enhanced video player on `/demo/` with chapter jumping and MP4 download link.
- Compact Prism risk & confidence readout with 1-click **Run Guarded Refine** action when `hazard == 2` on `/`.

### Fixed
- `src/sanitizer.rs` & `sdk/python/bulbul_safe.py`: Added `SanitizeOptions::enabled` so `--no-sanitize` genuinely bypasses sanitization; replaced catch-all `[ALL_CAPS]` stripping with an explicit vocal allowlist so `[NCERT]`, `[UPI]`, and `[CBSE]` survive; decoded `&amp;` inside query URLs as `&` before converting prose `&amp;` to `" and "`; collapsed stray spaces before punctuation.
- `src/normalizer.rs`: Preserved trailing sentence punctuation after query URLs and expanded dots in email local parts (`first.last@sarvam.ai`).
- `src/sarvam.rs`: Added `chat_with_options` (caller-controlled temperature + JSON mode), capped `Retry-After` at 30s with jitter, retained response body context on decode errors, sorted `embeddinggemma-2` vectors by `index`, and masked/restored Bulbul prosody tags around translation.
- `src/client.rs`: Rejected empty 0-byte HTTP 200 streams with `BulbulError::EmptyAudio`.
- `src/eval.rs` & `src/bin/bulbul-safe.rs`: Folded Indic digits (`०-९`, etc.) to ASCII before WER/CER alignment and fixed `eval` exit-code handling with `--compare` / `--fail-on-regression`.
- `web/src/`: Plain-English first-load intros and one-click `Try Raw OFF vs Guarded ON` CTA on `/` and `/docs/`; opaque black High Contrast Display popover with route-auto-close; `Carry emotion` preset in `/sandbox/`; stale-state reset and post-DSP clipping badge on `/`; fixed High Contrast `<select>`/navbar readability, red `bulbul-safe: OFF` styling, removed initial fade-in blank flash, and surfaced the compact Guard Summary directly inside the `Listen` tab.
- `tests/cli.rs`: End-to-end CLI integration tests covering `sanitize --lang`, `speak --dry-run --json`, `voices --json`, and strict exit code `2` validation.
- `src/dsp.rs`, `src/wav.rs`, `src/client.rs`: Cached 4x Kaiser-sinc FIR filter banks in `OnceLock`, offloaded WAV stitching + BS.1770-4 LUFS/4x dBTP mastering via `tokio::task::spawn_blocking` (removing redundant FIR passes), added leading Hann fade-in to the final chunk after silence gaps, fixed `trim_edge_silence` search window, handled 0-length streaming WAV data chunks, pinned/enabled `Notify::notified()` before unlocking in `ResilienceController::acquire`, and validated `headroom_ceiling_dbfs` up front.
- `src/sanitizer.rs`, `src/normalizer.rs`, `src/refiner.rs`, `src/chunker.rs` & Python parity: Neutralized escaped sound-tag & mixed-delimiter/paren entities (`&#91;LAUGH]`, `&lt;angry>`, `&#40;whispering&#41;`), made entity decoding & code-fence placeholders language-aware (`and`/`और`/`&`), preserved quoted URL boundaries and Indian comma grouping in Hindi currency, separated 11-char Indian IFSC codes, balanced carried `<emotion>...</emotion>` tags across chunks without stray spaces, fixed `re_number_tokens` so comma-separated lists never merge and minus signs stay intact, fixed Python streaming `data_len == 0` WAV parsing & `_HttpPool` socket closing, and expanded `fixtures/parity.json`.
- `src/sarvam.rs`: Replaced brittle single-keyword `sarvam-prism` speaker lookup with ranked style fallbacks per domain (`conversational` -> `conversation`/`companion`, `audiobook` -> `stories`/`narration`, etc.).
- `src/bin/bulbul-safe.rs`, `Cargo.toml`, `Dockerfile.source`, `.github/workflows/ci.yml`: Fixed `sanitize --lang` flag parsing and `--json` handling, reported `eval` write errors, wired explicit `--pause-sec 0` to `pause_override_sec`, fixed `refine` `.env` loading & strict `--mode` validation, fixed `sync-voices` regex filtering, wired `--model` & routing into `speak --dry-run`, fixed `eval` resolved speaker logging, strictly validated `bench` flags & exit code, added `required-features = ["companion"]` to `[[bin]]` and `prism_director_pipeline`, fixed `Dockerfile.source` copying `examples/`, removed unused `tokio/signal`, and added `--no-default-features`, `--doc`, and CLI smoke tests to CI.
- `examples/drishtibook/main.rs`: Applied per-IP rate limiting (30 req/min on default server key) across all 8 paid endpoints, switched `study_aid` to `json_mode: true`, avoided baking English expansions into pre-translation text when `refine && translate`, and cleaned up `/api/health` product naming.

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
- `Dockerfile`: Note that `Dockerfile` deploys the SHA-256 verified prebuilt Linux `x86_64` binary while `Dockerfile.source` builds both `bulbul-safe` CLI and `drishtibook` from source with `/api/health` `HEALTHCHECK`.
- `.github/workflows/ci.yml`: Runs `cargo fmt --check`, `--no-default-features`, `clippy -D warnings`, `cargo test --all-targets`, release CLI build, and Python `unittest`.

### Fixed
- Escaped HTML entities (`&lt;angry&gt;`) could previously turn into live emotion tags after unescaping.
- Chunker token splitting could previously bisect embedded closing tags such as `</whisper>`.
- Word-error-rate alignment now strips HTML tags before computing edit distance.
- DrishtiBook session cache no longer clears all active users when exceeding 64 keys.
