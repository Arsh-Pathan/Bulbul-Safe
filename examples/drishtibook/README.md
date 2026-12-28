# DrishtiBook (Reference Demo Built on `bulbul-safe`)

An accessible regional-language textbook and book reader built with the [`bulbul-safe`](../../README.md) Rust crate and Axum.

It converts PDFs, scanned textbook photos, `.txt`, `.md`, and `.html` chapters into stitched audio across 11 Indian languages + English, and hosts the interactive `/demos`, `/sandbox`, `/docs`, and `/demo` pages.

## Run Locally

From the repository root (set `SARVAM_API_KEY` in `.env` or enter it through the **API Key** button in the UI):

```bash
cargo run --example drishtibook
# Demo App:   http://localhost:3000/
# Demos A/B:  http://localhost:3000/demos
# Sandbox:    http://localhost:3000/sandbox
# Docs:       http://localhost:3000/docs
# Demo Video: http://localhost:3000/demo
```

Live deployment: [`https://bulbul-safe.code-host.online`](https://bulbul-safe.code-host.online)

## Features
- **PDF and Photo Upload (`POST /api/parse-document`):** Uses Sarvam Document AI to extract reading-order text while skipping running headers, footers, and page numbers (up to 10 MiB).
- **`bulbul-safe: ON / OFF` Toggle:** Compare sanitized, chunked, AIMD-guarded narration side-by-side with a raw `POST /text-to-speech` call.
- **Everyday Hinglish, Casual Spoken & Formal Styles:** Calls `mayura:v1` (`code-mixed` / `modern-colloquial`) with sticky fallback to `sarvam-translate:v1` (`formal`).
- **224-Voice Preview (`POST /api/preview-voice`):** Audition any validated `bulbul:v4-pro` speaker before synthesizing a full chapter.
- **Warm Paper & High Contrast Modes:** Optional ivory reading pages, adjustable text size (`A-` / `A+`), and `#000`/`#fff`/`#facc15` high-contrast mode.
- **Offline Study Pack (`.html`):** Exports a single self-contained HTML file with embedded WAV audio, sanitized text, and generated notes/flashcards.
- **Voice & Text Doubt Q&A (`POST /api/doubt`):** Push-to-talk recording (`saaras:v3`) or typed question with Token Factory `embeddinggemma-2` paragraph retrieval, answered from the chapter (`sarvam-105b`) and spoken back.
- **Sarvam Prism Auto-Director (`POST /api/prism-analyze`):** Classifies domain, STEM density, and TTS hazard risk (with ranked regional voice fallback and 1-click **Run Guarded Refine** on high risk).
- **Voice Dictation (`POST /api/dictate`):** Appends cleaned speech directly into the chapter editor via `dictate-v1`.
- **Guarded LLM Refine (`POST /api/refine`):** Optional `sarvam-105b-conversations` pre-flight cleanup gated by deterministic numeric/tag/length verification.
- **Per-IP Rate Limiting & Safeguards:** Shared `BulbulSafeClient`, bounded FIFO `SessionCache` (64 keys), 30 req/min rate limit across all paid endpoints on the default server key, raw-mode semaphore cap (`4`), aligned `10 MiB` upload / `15 MiB` body limits, and a `12,000`-character chapter cap.

## Routes
- `/` — Bulbul Safe hero & DrishtiBook reader
- `/demos` — Interactive Raw OFF vs Guarded ON showcase (6 workloads)
- `/sandbox` — Live zero-key sanitizer, Indic normalizer, and Unicode chunker inspector
- `/docs` — `bulbul-safe` documentation and `GET /api/audit-evidence` 10-probe explorer
- `/demo` — Inline YouTube walkthrough player with MP4 download link
- `/api/health`, `/api/voices`, `/api/sandbox`, `/api/audit-evidence`, `/api/parse-document`, `/api/preview-voice`, `/api/narrate`, `/api/study-aid`, `/api/doubt`, `/api/prism-analyze`, `/api/dictate`, `/api/refine`

## Rebuilding Frontend Assets
```bash
cd web && npm ci && npm run build
rm -rf ../examples/drishtibook/static/*
cp -r out/* ../examples/drishtibook/static/
```
