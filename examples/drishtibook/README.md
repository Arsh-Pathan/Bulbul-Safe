# DrishtiBook (Example App Built With `bulbul-safe`)

An accessible regional-language textbook and book reader built on top of the [`bulbul-safe`](../../README.md) Rust SDK + Axum.

## Why This Example Exists
India has **5M+ visually impaired** citizens (Census) and an estimated **12–15M print-disabled** individuals (low vision, dyslexia, motor disabilities), yet **less than 1–5% of books** exist in accessible formats — with regional-language NCERT and college textbooks often lagging months behind syllabus updates.

DrishtiBook demonstrates how `bulbul-safe` turns raw `.txt`, `.md`, or `.html` chapters (including STEM formulas, HTML markup, and long multi-paragraph prose) into clean, clip-free, offline-ready accessible audio across 11 Indian languages.

## Run

From the repository root (with `SARVAM_API_KEY` set in `.env` or entered via the UI):

```bash
cargo run --example drishtibook
# Open http://localhost:3000
```

Demo video showcase page: [`https://drishtibook-demo.code-host.online`](https://drishtibook-demo.code-host.online) ([source](../drishtibook-demo/)).

## Features
- **224-Voice Live Preview (`🔊 Preview`):** Audition any verified `bulbul:v4-pro` speaker before converting a full chapter (`POST /api/preview-voice`).
- **`.txt`, `.md`, and `.html` Uploads:** Automatically strips `<script>`/`<style>` blocks, code fences, Markdown tables, unsupported tags, and normalizes math/science notation (`x²`, `≥`, `°C`, `√`).
- **Offline Study Pack Export (`.html`):** Generates a single self-contained, accessible HTML bundle containing embedded base64 WAV audio, sanitized chapter text, and any generated summary/flashcards.
- **Voice & Text Doubt Q&A:** Push-to-talk mic or typed question answered strictly from the chapter and spoken back in the target language (`16 MiB` upload body limit).
- **Keyboard-First Accessibility:**
  - `Space` — Play / Pause
  - `J` / `L` — Previous / Next section
  - `M` — Toggle Voice Doubt mic
  - `H` — Toggle High Contrast mode
  - `A-` / `A+` — Adjust text scale
  - ARIA live-region announcements and `localStorage` persistence across reloads.
- **Live `bulbul-safe` Protection Log:** Displays peak/clipping QA, chunk/retry/limiter telemetry, automatic repairs, API `request_id`s, and a one-click **Copy Bug Report** button.

## Sarvam AI Products Used
1. **`bulbul:v4-pro`** (via `bulbul-safe`) — Expressive narration & voice preview
2. **`sarvam-translate:v1`** — Chapter translation across Indian languages
3. **`sarvam-105b-conversations`** — Summaries, active-recall flashcards & grounded Q&A
4. **`saaras:v3`** — Voice-doubt speech-to-text transcription
