# Changelog

All notable changes to `bulbul-safe` are documented in this file.

## [0.2.0] - 2026-12-25

### Added
- **WAV headroom ceiling limiter (`apply_headroom_ceiling`):** Attenuates 16-bit PCM peaks above `-0.8 dBFS` automatically so `<shout>` and loud segments never hard-clip.
- **Format mismatch validation** in `stitch_wav_buffers` (`WavError::FormatMismatch`).
- **HTML/Markdown hardening:** Strips `<script>`/`<style>` blocks, replaces fenced code blocks with spoken placeholders, strips Markdown table separators, decodes `&#x27;`, `&mdash;`, `&ndash;`, `&hellip;`, and detects tag-only inputs via `strip_bulbul_tags` / `has_speakable_text`.
- **Clause-level chunking** (`,`, `;`, `:`, `—`) before word splits for natural long-sentence pauses.
- **`dict_id` format validation** (`^p_[A-Za-z0-9]{4,}$`), **incremental streaming callback** (`synthesize_stream_with_callback`), and **`TelemetrySummary`** on `SpeakResult`.
- **Schema-leak guard** in `SarvamCompanionClient::translate`.
- **Mock-HTTP integration test suite** (`tests/integration.rs`) proving `Semaphore(4)` capping, `429`/`503` retries, headroom limiting, and streaming warning headers.
- **CLI subcommands:** `bulbul-safe batch <in_dir> --out <out_dir>` and `bulbul-safe audit [--out audit.json]`.
- **`DrishtiBook` upgrades:** 224-voice preview (`POST /api/preview-voice`), `.html` uploads, `localStorage` reading persistence, self-contained **Export Offline Study Pack (.html)**, 16 MiB body limit, telemetry pills, and Copy Bug Report button.
- **GitHub Actions CI** running `cargo fmt`, `cargo clippy -D warnings`, `cargo test --all-targets`, and release build.

## [0.1.0] - 2026-12-25
- Initial Rust SDK (`voices`, `sanitizer`, `chunker`, `wav`, `client`, `sarvam`), CLI (`voices`, `sanitize`, `speak`), `DrishtiBook` example app, and verified `BULBUL_V4_PRO_AUDIT.md`.
