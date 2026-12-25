# `bulbul-safe`

> **Community-built on Sarvam AI (unofficial).** Production reliability **Rust SDK, CLI, zero-dependency Python companion SDK**, and authoritative **224-voice catalog** for Sarvam AI `bulbul:v4-pro` TTS — plus [`DrishtiBook`](./examples/drishtibook/), an accessible PDF/photo/text textbook reader.

Built for the **Sarvam Year-End Hackathon (Dec 2026)** · **Beta Testers (`bulbul:v4-pro`) Track**.

---

## Part 1 — `bulbul-safe` (`v0.3.0` Rust Crate, CLI & Python SDK)

### Real `bulbul:v4-pro` Failure Modes Caught & Guarded
All 10 live Pre-GA probes — with **full, un-truncated `request_id`s** — are committed in [`audit-evidence.json`](./audit-evidence.json) and summarized in [`BULBUL_V4_PRO_AUDIT.md`](./BULBUL_V4_PRO_AUDIT.md):

- **Undocumented concurrency cap (`4` in-flight):** 5 parallel requests return `4/5` HTTP `200` + `1` HTTP `429`. -> Shared `tokio::sync::Semaphore(4)` (`asyncio.Semaphore(4)` in Python) + exponential backoff (`Retry-After` capped at 10s).
- **Silent literal/garbled `[BRACKET]` tags:** `A [CHUCKLE] B [YAWN] C.` is heard as `"A chuckle, B, I."` with `warnings: []`. -> Maps known aliases and strips unsupported bracket tokens.
- **HTML / SSML / Markdown leakage:** `<b>bold text</b> check.` is read aloud as `"less than B, greater than bold text, less than by B, greater than check."` with `warnings: []`. -> Strips comments, `<!DOCTYPE>`, `<script>`/`<style>`, unsupported `<angle>` tags, and Markdown; decodes HTML math entities (`&deg;`, `&le;`, `&ge;`) before STEM expansion and `&lt;`, `&gt;`, numeric entities afterward.
- **Hard PCM clipping on `<shout>`:** At `loudness=2.5`, `ashwin_en_sports_energetic` hard-clipped **`70` samples** (`peak=1.0`, `warnings: []`). -> Clamps `loudness <= 1.5` **before** synthesis to prevent clipping, records **pre-attenuation** `raw_peak` and `raw_clipped_samples` honestly, and applies an optional `-0.8 dBFS` output headroom ceiling to protect downstream playback (uniform attenuation does not reconstruct already flat-topped waveforms).
- **500 Unicode-character limit & emotion carry-over:** `500` Devanagari chars (`1,288` UTF-8 bytes) return `200`; `501` chars (`1,291` bytes) return `400`. -> Unicode-safe Indic sentence/clause chunker (`।` / `॥`) capped at `440` chars with active emotion tag carry-over across chunks.
- **224 verified Pro voices & Assamese `400` workaround:** Ships all 224 API-validated speakers. Raw `as-IN` returns `400`, while `kangkana_as_conversational` routed with `bn-IN` returns `200 OK`. -> Resolves `as-IN` default speaker **before** rewriting `as-IN` -> `bn-IN`. Also auto-upgrades OPUS `22050 Hz` -> `24000 Hz`, clamps stream rates to `<= 24000 Hz`, and switches multi-chunk non-WAV requests to WAV for clean PCM stitching.

### Quickstart

```bash
cp .env.example .env
# Set SARVAM_API_KEY=your_key_here inside .env
cargo test --all-targets
python -m unittest discover -s sdk/python -v
```

### Rust Library Usage

```rust
use bulbul_safe::{
    BulbulSafeClient, SanitizeOptions, SpeakOptions, chunk_text, list_voices, sanitize_for_bulbul,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 1. Discover verified bulbul:v4-pro voices (all 224)
    let gu_voices = list_voices(Some("gu-IN"), None, None);
    println!("Gujarati voices: {}", gu_voices.len());

    // 2. Sanitize & chunk without hitting the network
    let clean = sanitize_for_bulbul(
        "<b>Note:</b> [YAWN] (whispering) x^2 >= 4 at 100&deg;C",
        &SanitizeOptions::default(),
    );
    let _chunks = chunk_text(&clean.text, &Default::default());

    // 3. Safe multi-chunk narration (shared Semaphore(4), backoff, honest clipping QA, stitched WAV)
    let client = BulbulSafeClient::from_env()?;
    let result = client
        .speak(
            "<b>Chapter 1:</b> When x^2 >= 4 at 0°C... [YAWN] (whispering) Listen carefully.",
            &SpeakOptions {
                language_code: "as-IN".into(), // auto-picks kangkana_as_conversational, routes via bn-IN
                loudness: 2.2,                 // clamped to safe ceiling (1.5)
                ..Default::default()
            },
            false,
        )
        .await?;
    std::fs::write("chapter.wav", &result.audio)?;
    println!("Request IDs: {:?} | Clipping: {:?}", result.request_ids, result.clipping);
    Ok(())
}
```

### Python Companion SDK (Zero Dependencies)

For the majority of developers building in Python, [`sdk/python/bulbul_safe.py`](./sdk/python/bulbul_safe.py) mirrors the exact same 224-voice catalog, sanitizer, Indic chunker, `asyncio.Semaphore(4)`, `as-IN` -> `bn-IN` routing, `loudness <= 1.5` clamp, WAV stitcher, and honest raw-vs-ceiling clipping telemetry using only Python stdlib (`5/5` tests passing). See [`sdk/python/README.md`](./sdk/python/README.md).

### CLI Reference

```bash
# Search all 224 verified bulbul:v4-pro voices
cargo run --bin bulbul-safe -- voices --lang gu
cargo run --bin bulbul-safe -- voices --domain audiobook

# Extract reading-order text from a PDF or scanned textbook photo via Sarvam Document AI
cargo run --bin bulbul-safe -- parse textbook.pdf --lang hi-IN --out chapter.txt

# Preview HTML/comment/tag/STEM formula sanitization
cargo run --bin bulbul-safe -- sanitize "<!-- c --><b>Ch 1</b> [YAWN] (whispering) 100&deg;C &amp; (soft) cloth"

# Narrate .txt, .md, .html, .pdf, or image (supports --mode, --codec, --pitch, --dict-id, --translate)
cargo run --bin bulbul-safe -- speak chapter.pdf --out chapter.wav --lang en-IN --translate hi-IN --speaker shruti_hi_edtech

# Batch-convert a folder of chapters into WAVs + batch-report.json (stem-collision safe)
cargo run --bin bulbul-safe -- batch ./chapters --out ./audio_out --lang hi-IN

# Run all 10 live Pre-GA diagnostic probes and save full un-truncated request_ids
cargo run --bin bulbul-safe -- audit --out audit-evidence.json
```

### Architecture & Verification

```text
bulbul-safe/
├── src/
│   ├── lib.rs              # Public Rust crate API
│   ├── voices.rs           # 224-speaker catalog & 12-language recommender (incl. as-IN)
│   ├── sanitizer.rs        # Comments/HTML/SSML/Markdown/bracket & STEM sanitizer
│   ├── chunker.rs          # Unicode-safe Indic chunker w/ emotion carry-over
│   ├── wav.rs              # Pure-Rust 16-bit PCM WAV stitcher, headroom ceiling & raw/post clip QA
│   ├── client.rs           # Shared async BulbulSafeClient (Semaphore(4), Retry-After cap, REST + Stream)
│   ├── sarvam.rs           # Document AI, mayura:v1 + sarvam-translate:v1, sarvam-105b, saaras:v3
│   └── bin/bulbul-safe.rs  # CLI (voices, sanitize, parse, speak, batch, audit)
├── sdk/python/             # Zero-dependency stdlib Python companion SDK + 5 unit tests
├── tests/integration.rs    # 5 deterministic mock-HTTP integration tests (incl. Document AI)
├── examples/drishtibook/   # Example app built on top of bulbul-safe (shared AppState Semaphore(4))
├── .github/workflows/ci.yml
├── audit-evidence.json     # Full 10-probe live JSON with un-truncated request_ids
└── BULBUL_V4_PRO_AUDIT.md  # Verified Pre-GA audit report
```

Checks currently passing:
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --all-targets` (**`24/24` passing**: `19` unit + `5` mock-HTTP integration tests)
- `python -m unittest discover -s sdk/python -v` (**`5/5` passing**)

---

## Part 2 — Example App Built With `bulbul-safe`: `DrishtiBook`

[`examples/drishtibook/`](./examples/drishtibook/) is a standalone accessible textbook and book reader demonstrating `bulbul-safe` end-to-end across **5 Sarvam AI products** and **11 Indian languages + English** (9 Indian languages with native Pro voices including auto-routed Assamese, plus Malayalam and Odia via verified cross-voice fallback).

- **Live Demo:** [`https://bulbul-safe.code-host.online`](https://bulbul-safe.code-host.online)
- **Launch Locally:** `cargo run --example drishtibook` -> open `http://localhost:3000`
- **Docs:** See [`examples/drishtibook/README.md`](./examples/drishtibook/README.md) for features, accessibility shortcuts, and limitations.

---

## 5 Sarvam AI Products Integrated
1. **Bulbul (`bulbul:v4-pro`)** — Expressive Indic TTS (REST + HTTP Streaming) guarded by `bulbul-safe`
2. **Document AI (`/doc-ai/v1/job/parse`)** — Asynchronous PDF and scanned textbook image OCR in reading order
3. **Mayura & Sarvam Translate (`mayura:v1` + `sarvam-translate:v1`)** — Everyday Hinglish / colloquial translation with automatic formal fallback across 11 Indian languages
4. **Sarvam 105B (`sarvam-105b-conversations`)** — Grounded doubt clearing, summaries, and active-recall flashcards
5. **Saaras (`saaras:v3`)** — Push-to-talk voice doubts and round-trip audit verification

## Remaining Manual Pre-Submission Checklist
- [ ] Flip `Arsh-Pathan/Bulbul-Safe` from private to public on GitHub before final submission.
- [ ] Record a 60–90s demo video showcasing live Raw (`OFF`) vs Safe (`ON`) comparison and PDF upload via Document AI, then add the link to the hackathon update form.
- [ ] Submit detailed feedback (linking `audit-evidence.json`) on Sarvam's participant feedback Tally form.
- [ ] Manually listen to `ml-IN` and `od-IN` Hindi-fallback narration plus mixed comma numbers (`₹12,34,567` vs `$1,234,567`) to log qualitative pronunciation notes.

## License
MIT — see [`LICENSE`](./LICENSE).
