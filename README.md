# `bulbul-safe`

> **Production reliability Rust SDK, CLI, and authoritative 224-voice catalog for Sarvam AI `bulbul:v4-pro` TTS.**

Built for the **Sarvam Year-End Hackathon (Dec 2026)** · **Beta Testers (`bulbul:v4-pro`) Track**.

---

## Part 1 — `bulbul-safe` (Primary SDK & CLI)

### Real `bulbul:v4-pro` Failure Modes Solved
During live Pre-GA stress-testing of `bulbul:v4-pro` (documented with exact `request_id`s in [`BULBUL_V4_PRO_AUDIT.md`](./BULBUL_V4_PRO_AUDIT.md)), we uncovered concrete production failure modes that any developer integrating the model will hit:

- **Undocumented concurrency cap (`4` in-flight):** Firing 5 parallel requests triggers `429 rate_limit_exceeded_error`. → Guarded with `tokio::sync::Semaphore::new(4)` + exponential backoff on `429`/`503`/`504`.
- **Silent neural gibberish on unknown `[BRACKET]` tags:** `[CHUCKLE]` is spoken as `"chocolate"`, and `[SNEEZE]..[CLEARS THROAT]` hallucinates `"fuel gum, Shoji"`. → `sanitizer.rs` maps common aliases and strips all unsupported bracket tokens.
- **HTML / SSML literal read-out:** `<b>Hello</b>` is read aloud as `"less than B greater than Hello..."` with `warnings: null`. → Strips HTML/SSML/Markdown/`<script>`/`<style>` blocks and decodes HTML entities.
- **Hard PCM clipping on `<shout>`:** Even default `loudness=1.0` clips (`2` samples), climbing to `133` clipped samples at `2.5` (`warnings: null`). → Clamps `loudness <= 1.5` and applies a `-0.8 dBFS` WAV headroom ceiling.
- **500 Unicode-character limit & emotion decay:** Long chapters fail with `400`, and `<whisper>` drifts `+3.71 dB` louder across a 13-second paragraph. → Unicode-safe Indic sentence/clause chunker (`।` / `॥`) with active emotion tag carry-over.
- **Undocumented Pro voices & Assamese bug:** The API accepts **224 speakers** (including 3 Gujarati voices, `shubh_en_audiobook`, `ritu_hi_medical`, and 2 Assamese voices whose `as-IN` code returns `400` unless routed via `bn-IN`). → Full catalog + automatic `as-IN` → `bn-IN` routing and invalid `dict_id` guard.

### Quickstart

```bash
cp .env.example .env
# Set SARVAM_API_KEY=your_key_here inside .env
cargo test --all-targets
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
        "<b>Note:</b> [YAWN] (whispering) x^2 ≥ 4",
        &SanitizeOptions::default(),
    );
    let _chunks = chunk_text(&clean.text, &Default::default());

    // 3. Safe multi-chunk narration (Semaphore(4), backoff, headroom limiter, stitched WAV)
    let client = BulbulSafeClient::from_env()?;
    let result = client
        .speak(
            "<b>Chapter 1:</b> When x^2 ≥ 4 at 0°C... [YAWN] (whispering) Listen carefully.",
            &SpeakOptions {
                language_code: "en-IN".into(),
                loudness: 2.2, // Clamped to safe ceiling (1.5)
                ..Default::default()
            },
            false,
        )
        .await?;
    std::fs::write("chapter.wav", &result.audio)?;
    println!("Telemetry: {:?} | Clipping: {:?}", result.telemetry, result.clipping);

    // 4. Incremental HTTP streaming with callback (~611–886 ms cold first chunk)
    let (stream_report, _guards) = client
        .synthesize_stream_with_callback("Streaming hello.", &SpeakOptions::default(), |bytes| {
            println!("received {} audio bytes", bytes.len());
        })
        .await?;
    println!("Request ID: {:?}", stream_report.request_id);
    Ok(())
}
```

### CLI Reference

```bash
# Search all 224 verified bulbul:v4-pro voices
cargo run --bin bulbul-safe -- voices --lang gu
cargo run --bin bulbul-safe -- voices --domain audiobook

# Preview HTML/tag/STEM formula sanitization
cargo run --bin bulbul-safe -- sanitize "<b>Chapter 1</b> [YAWN] (whispering) If x^2 ≥ 4"

# Narrate a single .txt, .md, or .html file into a stitched, clip-checked WAV
cargo run --bin bulbul-safe -- speak chapter.txt --out chapter.wav --lang hi-IN --speaker shruti_hi_edtech

# Batch-convert a folder of chapters into WAVs + batch-report.json
cargo run --bin bulbul-safe -- batch ./chapters --out ./audio_out --lang hi-IN

# Run the 6-probe live Pre-GA diagnostic audit suite (saves JSON with request_ids)
cargo run --bin bulbul-safe -- audit --out audit-run.json
```

### Architecture & Testing

```text
bulbul-safe/
├── src/
│   ├── lib.rs              # Public Rust crate API
│   ├── voices.rs           # Authoritative 224-speaker catalog & recommender
│   ├── sanitizer.rs        # HTML/SSML/Markdown/unknown-[BRACKET] & STEM sanitizer
│   ├── chunker.rs          # Unicode-safe Indic sentence/clause chunker w/ emotion carry-over
│   ├── wav.rs              # Pure-Rust 16-bit PCM WAV stitcher, headroom limiter & clip detector
│   ├── client.rs           # Guarded async BulbulSafeClient (Semaphore(4), backoff, REST + Stream)
│   ├── sarvam.rs           # Companion clients: sarvam-translate:v1, sarvam-105b, saaras:v3
│   └── bin/bulbul-safe.rs  # CLI (voices, sanitize, speak, batch, audit)
├── tests/integration.rs    # Deterministic mock-HTTP integration tests
├── examples/drishtibook/   # Example app built on top of bulbul-safe
├── .github/workflows/ci.yml
└── BULBUL_V4_PRO_AUDIT.md  # Verified Pre-GA audit report with exact request_ids
```

GitHub Actions ([`.github/workflows/ci.yml`](./.github/workflows/ci.yml)) runs:
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --all-targets` (`15` unit + `4` mock-HTTP integration tests)
- `cargo build --release --bin bulbul-safe`

---

## Part 2 — Example App Built With `bulbul-safe`: `DrishtiBook`

[`examples/drishtibook/`](./examples/drishtibook/) is a standalone reference application demonstrating how to build a real societal-impact product on top of `bulbul-safe`: an **accessible regional-language textbook & book reader** addressing India's 12–15M print-disabled book gap.

- **Live Demo:** [`https://bulbul-safe.code-host.online`](https://bulbul-safe.code-host.online)
- **Launch Locally:** `cargo run --example drishtibook` → open `http://localhost:3000`
- **Demo Showcase Page Source:** [`examples/drishtibook-demo/`](./examples/drishtibook-demo/) (local static demo-video showcase template supporting YouTube/Loom/Vimeo/MP4 embeds, local drop-in playback, 4-scene 60s storyboard, Presenter Mode `P`, High Contrast `H`).
- **Docs:** See [`examples/drishtibook/README.md`](./examples/drishtibook/README.md) for features, accessibility shortcuts, and the 4 Sarvam AI products integrated.

---

## 2-Day Testing & Bug-Hunting Checklist

- [ ] Run `cargo run --bin bulbul-safe -- audit --out audit-day2.json` daily and diff warnings/latencies.
- [ ] Test all 11 languages with `batch` on real NCERT/regional prose (especially **Malayalam**, **Odia**, **Gujarati**, **Assamese via `bn-IN`**).
- [ ] Stress-test `dict_id` pronunciation overrides and check `REST` (`404`) vs `Stream` (`500`) behavior.
- [ ] Listen by ear to mixed Indian/US comma numbers (`₹12,34,567` vs `$1,234,567`) to isolate TTS vs `saaras:v3` STT errors.
- [ ] Add retry backoff to `SarvamCompanionClient::translate` after observing one transient connection error.
- [ ] Submit new verified `request_id`s to [`BULBUL_V4_PRO_AUDIT.md`](./BULBUL_V4_PRO_AUDIT.md) and Sarvam's Tally feedback form.

---

## Sarvam AI Products Used
- **Bulbul (`bulbul:v4-pro`)** — Expressive Indian-language TTS (REST + HTTP Streaming)
- **Sarvam Translate (`sarvam-translate:v1`)** — Regional Indian language translation (used by `sarvam.rs` & `DrishtiBook`)
- **Sarvam 105B (`sarvam-105b-conversations`)** — Summaries, flashcards & grounded doubt clearing (used by `DrishtiBook`)
- **Saaras (`saaras:v3`)** — Round-trip audit verification & voice-doubt STT

## License
MIT — see [`LICENSE`](./LICENSE).
