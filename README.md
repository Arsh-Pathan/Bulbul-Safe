# `bulbul-safe` (Rust) + DrishtiBook

> **Production reliability SDK, CLI, and 224-voice catalog for Sarvam AI `bulbul:v4-pro` in Rust — bundled with `DrishtiBook`, an accessible regional-language textbook & book reader for India's print-disabled and college students.**

Built for the **Sarvam Year-End Hackathon (Dec 2026)** · **Beta Testers (`bulbul:v4-pro`) Track**.

---

## Why This Exists

### 1. The Developer Problem (`bulbul-safe`)
During live Pre-GA stress-testing of `bulbul:v4-pro` (documented with exact `request_id`s in [`BULBUL_V4_PRO_AUDIT.md`](./BULBUL_V4_PRO_AUDIT.md)), we found concrete production failure modes that any developer integrating the model will hit:
- **Undocumented concurrency cap (`4` in-flight):** Firing 5 parallel requests triggers `429 rate_limit_exceeded_error`.
- **Silent neural gibberish on unknown `[BRACKET]` tags:** `[CHUCKLE]` is spoken as `"chocolate"`, and `[SNEEZE]..[CLEARS THROAT]` hallucinates `"fuel gum, Shoji"`.
- **HTML / SSML literal read-out:** `<b>Hello</b>` is read aloud as `"less than B greater than Hello..."` with `warnings: null`.
- **Hard PCM clipping on `<shout>`:** Even default `loudness=1.0` clips (`2` samples), climbing to `133` clipped samples at `2.5` (`warnings: null`).
- **500 Unicode-character hard limit & emotion decay:** Long chapters fail with `400`, and `<whisper>` drifts `+3.71 dB` louder across a 13-second paragraph.
- **Undocumented Pro voices:** The API accepts **224 speakers** (including 3 Gujarati voices, `shubh_en_audiobook`, `ritu_hi_medical`, and 2 Assamese voices whose `as-IN` language code returns `400` unless routed via `bn-IN`).

**`bulbul-safe`** is a lean, idiomatic Rust crate + CLI that guards against every one of these failure modes automatically.

### 2. The Societal Impact Example App (`DrishtiBook`)
India has **5M+ visually impaired** citizens (Census) and an estimated **12–15M print-disabled** individuals, yet **< 1–5% of books** exist in accessible formats, with regional-language NCERT and college textbooks lagging months behind syllabus updates.

**`DrishtiBook`** (`examples/drishtibook/`) is built directly on top of **`bulbul-safe`** and uses **4 live Sarvam AI products**:
1. **`bulbul:v4-pro`** (via `bulbul-safe`) — Fatigue-free narration across **11 Indian languages** & all **224 verified Pro voices**, stitched into offline-downloadable WAV chapters with live PCM clip verification.
2. **`sarvam-translate:v1`** — One-click translation of English/Hindi chapters into Hindi, Marathi, Tamil, Telugu, Kannada, Bengali, Gujarati, Punjabi, Malayalam, or Odia.
3. **`sarvam-105b-conversations`** — Concise chapter summaries, active-recall flashcards, and grounded doubt explanations.
4. **`saaras:v3`** — Push-to-talk **Voice Doubt** Q&A in your native language.

Built accessibility-first: full keyboard navigation (`Space` Play/Pause, `J`/`L` Prev/Next section, `M` Voice Doubt, `H` High Contrast), adjustable font size (`A-`/`A+`), ARIA live announcements, and STEM math normalization (`x²`, `≥`, `°C`, `√`).

---

## Architecture

```text
bulbul-safe/
├── src/
│   ├── lib.rs          # Public Rust crate API
│   ├── voices.rs       # Authoritative 224-speaker bulbul:v4-pro catalog & recommender
│   ├── sanitizer.rs    # HTML/SSML/Markdown/unknown-[BRACKET] & STEM formula sanitizer
│   ├── chunker.rs      # Unicode-safe (<500 chars) Indic sentence chunker w/ emotion carry-over
│   ├── wav.rs          # Pure-Rust 16-bit PCM WAV parser, stitcher & hard-clipping detector
│   ├── client.rs       # Guarded async BulbulSafeClient (Semaphore(4), backoff, REST + Stream)
│   ├── sarvam.rs       # Companion clients: sarvam-translate:v1, sarvam-105b, saaras:v3
│   └── bin/
│       └── bulbul-safe.rs  # CLI binary (speak, voices, sanitize)
├── examples/
│   └── drishtibook/    # Axum web server + WCAG keyboard-first accessible textbook reader
└── BULBUL_V4_PRO_AUDIT.md  # Full empirical Pre-GA audit with exact request_ids
```

---

## Quickstart

### Prerequisites
- **Rust** (`cargo` / `rustc` 1.85+ — edition 2024)
- A **Sarvam AI API key** with `bulbul:v4-pro` access ([Indus Key Management](https://indus.sarvam.ai/key-management))

### 1. Configure Environment
```bash
cp .env.example .env
# Add SARVAM_API_KEY=your_key_here inside .env
```

### 2. Run Unit Tests
```bash
cargo test
```

### 3. Use the `bulbul-safe` CLI
```bash
# Search all 224 verified bulbul:v4-pro voices (including undocumented Gujarati/Audiobook voices)
cargo run --bin bulbul-safe -- voices --lang gu
cargo run --bin bulbul-safe -- voices --domain audiobook

# Preview tag, HTML, and STEM formula sanitization
cargo run --bin bulbul-safe -- sanitize "<b>Chapter 1</b> [YAWN] (whispering) If x^2 ≥ 4"

# Narrate any long .txt, .md, or .html chapter directly into a stitched, clip-checked WAV
cargo run --bin bulbul-safe -- speak chapter.txt --out chapter.wav --lang hi-IN --speaker shruti_hi_edtech

# Batch-convert an entire folder of chapters into WAVs + batch-report.json
cargo run --bin bulbul-safe -- batch ./chapters --out ./audio_out --lang hi-IN

# Run the live Pre-GA diagnostic audit suite (saves full JSON with request_ids)
cargo run --bin bulbul-safe -- audit --out audit-run.json
```

### 4. Launch the `DrishtiBook` Accessible Reader Example App
```bash
cargo run --example drishtibook
# Open http://localhost:3000
```
Features:
- **224-voice live preview** (`🔊 Preview`) before narrating a whole chapter
- **`.txt`, `.md`, and `.html` uploads** (automatically strips `<script>`/`<style>` & code fences)
- **Offline Study Pack export (`.html`)** with embedded base64 audio, chapter text, and flashcards
- **`localStorage` persistence** for chapter text, languages, font scale, and High Contrast mode
- **Live `bulbul-safe` Protection Log** with telemetry pills & one-click **Copy Bug Report**

---

## 2-Day Testing & Bug-Hunting Checklist

Use `bulbul-safe audit` and `DrishtiBook` over the next 2 days to capture fresh empirical findings for Sarvam's speech team:
- [ ] Run `cargo run --bin bulbul-safe -- audit --out audit-day2.json` daily and diff warnings/latencies.
- [ ] Test all 11 languages with `batch` on real NCERT/regional prose (especially **Malayalam**, **Odia**, **Gujarati**, **Assamese via `bn-IN`**).
- [ ] Stress-test `dict_id` pronunciation overrides and check `REST` (`404`) vs `Stream` (`500`) behavior.
- [ ] Listen by ear to mixed Indian/US comma numbers (`₹12,34,567` vs `$1,234,567`) to isolate TTS vs `saaras:v3` STT errors.
- [ ] Submit new verified `request_id`s to [`BULBUL_V4_PRO_AUDIT.md`](./BULBUL_V4_PRO_AUDIT.md) and Sarvam's Tally feedback form.

---

## CI & Quality Checks
GitHub Actions ([`.github/workflows/ci.yml`](./.github/workflows/ci.yml)) runs:
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --all-targets` (unit + mock-HTTP integration tests)
- `cargo build --release --bin bulbul-safe`

---

## Using `bulbul-safe` in Rust

```rust
use bulbul_safe::{BulbulSafeClient, SpeakOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = BulbulSafeClient::from_env()?;
    let result = client
        .speak(
            "<b>Chapter 1:</b> When x^2 ≥ 4 at 0°C... [YAWN] (whispering) Listen carefully.",
            &SpeakOptions {
                language_code: "en-IN".into(),
                loudness: 2.2, // Automatically clamped to safe ceiling (1.5)
                ..Default::default()
            },
            false,
        )
        .await?;

    std::fs::write("chapter.wav", &result.audio)?;
    println!("Repairs: {:?}", result.repairs);
    println!("Clipping: {:?}", result.clipping);
    Ok(())
}
```

---

## Sarvam AI Products Used
- **Bulbul (`bulbul:v4-pro`)** — Expressive Indian-language TTS (REST + HTTP Streaming)
- **Sarvam Translate (`sarvam-translate:v1`)** — Regional Indian language chapter translation
- **Sarvam 105B (`sarvam-105b-conversations`)** — Summaries, flashcards & grounded doubt clearing
- **Saaras (`saaras:v3`)** — Voice doubt speech-to-text transcription

## License
MIT — see [`LICENSE`](./LICENSE).
