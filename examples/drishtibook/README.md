# DrishtiBook (Example App Built With `bulbul-safe`)

> **Community-built on Sarvam AI (unofficial).** An accessible regional-language textbook and book reader built on top of the [`bulbul-safe`](../../README.md) Rust SDK + Axum.

## Why This Example Exists
India has millions of visually impaired and print-disabled readers (low vision, dyslexia, motor disabilities) facing a severe shortage of accessible regional-language textbooks.

DrishtiBook demonstrates how `bulbul-safe` turns **PDFs, scanned textbook photos, `.txt`, `.md`, and `.html` chapters** (including STEM formulas, HTML markup, and long multi-paragraph prose) into clean, accessible, offline-ready audio across **11 Indian languages + English** (`hi`, `mr`, `ta`, `te`, `kn`, `bn`, `as` auto-routed via `bn-IN`, `gu`, `pa`, plus `ml` and `od` via verified cross-voice fallback).

## Run

From the repository root (with `SARVAM_API_KEY` set in `.env` or entered via the UI **API Key** button):

```bash
cargo run --example drishtibook
# Open http://localhost:3000
```

Live demo: [`https://bulbul-safe.code-host.online`](https://bulbul-safe.code-host.online)

## Features
- **PDF & Textbook Photo Upload (Sarvam Document AI):** Extracts reading-order text from `.pdf`, `.png`, `.jpg`, `.jpeg`, and `.webp` files via `POST /api/parse-document`.
- **Live `bulbul-safe: ON / OFF` Toggle:** Compare protected narration (sanitized, chunked, shared `Semaphore(4)`, clamped loudness, honest pre/post clipping telemetry) side-by-side against a direct raw `POST /text-to-speech` call (no hidden translate retries, forwards real API `warnings`).
- **Everyday Hinglish, Casual Spoken & Formal Styles:** Uses `mayura:v1` (`code-mixed` / `modern-colloquial`) with automatic fallback to `sarvam-translate:v1` (`formal`).
- **224-Voice Live Preview:** Audition any verified `bulbul:v4-pro` speaker before converting a full chapter (`POST /api/preview-voice`).
- **Warm Paper & High Contrast Modes:** Crisp light default inspired by Sarvam's flagship aesthetic, optional **Warm Paper** ivory reading pages, and **High Contrast (H)** pure `#000`/`#fff`/`#facc15` mode.
- **Offline Study Pack Export (`.html`):** Generates a single self-contained HTML bundle with embedded WAV audio, sanitized chapter text, and any generated summary/flashcards. *(Note: WAV keeps lossless 16-bit PCM QA intact; future versions can add framed MP3/OPUS export for smaller mobile packs.)*
- **Voice & Text Doubt Q&A:** Push-to-talk mic (with Safari/iOS `audio/mp4` + Chrome `audio/webm` fallback) or typed question answered strictly from the chapter and spoken back.
- **Keyboard Shortcuts:**
  - `Space` — Play / Pause (resumes whichever player was last active)
  - `J` / `L` — Previous / Next page
  - `M` — Toggle Voice Doubt mic
  - `H` — Toggle High Contrast mode
- **Display Popover Controls:** `A-` / `A+` text scale buttons, High Contrast toggle, and shortcut reference.
- **Shared Production State:** Single shared `BulbulSafeClient` (`Semaphore(4)` + pooled HTTP client) per API key and a `12,000`-character chapter guard to prevent runaway API spend.

## 5 Sarvam AI Products Used
1. **`bulbul:v4-pro`** (via `bulbul-safe`) — Expressive narration & voice preview
2. **Document AI (`/doc-ai/v1/job/parse`)** — PDF & scanned textbook OCR in reading order
3. **`mayura:v1` & `sarvam-translate:v1`** — Hinglish / colloquial & formal translation across 11 Indian languages
4. **`sarvam-105b-conversations`** — Summaries, active-recall flashcards & grounded Q&A
5. **`saaras:v3`** — Voice-doubt speech-to-text transcription
