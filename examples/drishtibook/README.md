# DrishtiBook (Reference Demo Built on `bulbul-safe`)

An accessible regional-language textbook and book reader built with the [`bulbul-safe`](../../README.md) Rust crate and Axum.

It converts PDFs, scanned textbook photos, `.txt`, `.md`, and `.html` chapters into stitched audio across 11 Indian languages + English, and also hosts the interactive `/docs` sandbox and `/demo` walkthrough page.

## Run Locally

From the repository root (set `SARVAM_API_KEY` in `.env` or enter it through the **API Key** button in the UI):

```bash
cargo run --example drishtibook
# Demo App:   http://localhost:3000/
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
- **Voice & Text Doubt Q&A (`POST /api/doubt`):** Push-to-talk recording (`saaras:v3`) or typed question answered from the chapter (`sarvam-105b`) and spoken back.
- **Keyboard Shortcuts:** `Space` (Play/Pause), `J`/`L` (Prev/Next page), `M` (Voice Doubt mic), `H` (High Contrast).
- **Operational Safeguards:** Shared `BulbulSafeClient` with bounded FIFO `SessionCache` (64 keys), aligned `10 MiB` upload / `15 MiB` body limits, upstream HTTP status forwarding, and a `12,000`-character chapter cap.

## Routes
- `/` — DrishtiBook reader
- `/docs` — `bulbul-safe` documentation, live `POST /api/sandbox` inspector, and `GET /api/audit-evidence` 10-probe explorer
- `/demo` — Inline 1080p walkthrough video streaming from GitHub Release `v0.4.0`
- `/api/health`, `/api/voices`, `/api/sandbox`, `/api/audit-evidence`, `/api/parse-document`, `/api/preview-voice`, `/api/narrate`, `/api/study-aid`, `/api/doubt`
