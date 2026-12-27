# `Bulbul Safe` (`bulbul-safe`)

Unofficial reliability SDK, broadcast DSP stitcher, strict CLI, CI evaluation harness, and stdlib-only Python companion for Sarvam AI `bulbul:v4-pro` (and `bulbul:v4-flash`) text-to-speech.

Ships with **10 runnable examples** (8 Rust + 2 stdlib Python) tailored to real Sarvam hackathon use cases — from UPI/finance voice alerts, prescription reminders, and LLM voice-agent guards to CI eval gates, `sarvam-prism` auto-direction, `-16 LUFS` story mastering, multilingual routing, and [`DrishtiBook`](./examples/drishtibook/) (wiring **8 live Sarvam AI products** end-to-end).

- **Interactive Demos Showcase:** [`https://bulbul-safe.code-host.online/demos`](https://bulbul-safe.code-host.online/demos)
- **Docs & 10-Probe Audit:** [`https://bulbul-safe.code-host.online/docs`](https://bulbul-safe.code-host.online/docs)
- **Live Sanitizer & Chunker Sandbox:** [`https://bulbul-safe.code-host.online/sandbox`](https://bulbul-safe.code-host.online/sandbox)
- **DrishtiBook Reference App:** [`https://bulbul-safe.code-host.online`](https://bulbul-safe.code-host.online)
- **Demo Video (1080p):** [`https://bulbul-safe.code-host.online/demo`](https://bulbul-safe.code-host.online/demo)

---

## Why This Exists

Live testing against `POST /text-to-speech` and `/text-to-speech/stream` (`model="bulbul:v4-pro"`) turned up several failure modes that fail silently (`warnings: []`) or reject valid requests. Full probe outputs and unmodified `request_id` values are recorded in [`audit-evidence.json`](./audit-evidence.json) and summarized in [`BULBUL_V4_PRO_AUDIT.md`](./BULBUL_V4_PRO_AUDIT.md).

| Finding | Live Behavior | What `bulbul-safe` Does |
|---|---|---|
| In-flight concurrency cap | 5 parallel requests return 4 HTTP `200` and 1 HTTP `429` | AIMD concurrency limiter (cap `4`), shared cooldown outside the permit slot, RFC 9110 `Retry-After`, full-jitter backoff, and 3-state circuit breaker |
| HTML & SSML readout | `<b>bold text</b> check.` speaks `"less than B, greater than..."` (`warnings: []`) | Entity-safe allowlist stripper preserving `x<y`, `vector<int>`, and `a \|\| b`; neutralizes `&lt;angry&gt;` so escaped input cannot inject prosody |
| Unknown bracket tags | `A [CHUCKLE] B [YAWN] C.` transcribes as `"A chuckle, B, I."` (`warnings: []`) | Maps known aliases (`[CHUCKLE]` -> `[LAUGH]`), removes explicit vocal cues while preserving acronyms (`[NCERT]`, `[UPI]`, `[CBSE]`) and editorial brackets (`[sic]`, `[Note]`, `[1]`) |
| Guarded LLM refinement | Messy OCR, ambiguous `St.`/`no.`, and tables break regex-only pipelines | Optional `bulbul-safe refine` / `POST /api/refine` via `sarvam-105b-conversations` (`temperature: 0.0`) with deterministic number/tag/length/preamble guardrails and automatic fallback |
| Hard PCM clipping | `<shout>` at `loudness=2.5` clipped `70` samples (`peak=1.0`, `warnings: []`) | Clamps `loudness <= 1.5` before synthesis, records raw peak / clipped count / 4x true-peak (`dBTP`), applies optional TPDF-dithered ceiling |
| Unicode char ceiling | `500` Devanagari chars -> `200`; `501` chars -> `400` | Unicode scalar chunker with danda (`।`, `॥`), Urdu (`۔`), abbreviation, decimal, and tag-boundary guards (`440` pro / `2450` flash) |
| Assamese routing | Raw `as-IN` returns `400` on `bulbul:v4-pro`; routing via `bn-IN` returns `200` | Resolves `kangkana_as_conversational` before rewriting `language_code` to `bn-IN` |
| OPUS & stream sample rates | OPUS rejects `22050 Hz`; HTTP streaming rejects `32000 Hz` | Upgrades invalid OPUS rates to `24000 Hz` and clamps stream requests to `<= 24000 Hz` |

---

## Quickstart

### Prerequisites
- Rust `1.88+` (for the crate, CLI, and DrishtiBook demo)
- Python `3.9+` (optional, zero external dependencies for `sdk/python/bulbul_safe.py`)
- A Sarvam AI API key in `SARVAM_API_KEY` (needed only for live API calls; unit tests, mock integration tests, and `--dry-run` run offline)

```bash
cp .env.example .env
# Edit .env and set SARVAM_API_KEY=sk_...

cargo test --all-targets
cargo clippy --all-targets -- -D warnings
python -m unittest discover -s sdk/python -v
# 59+ tests green (43+ Rust unit, 8 Rust integration, 8 Python parity)
```

### Rust Library (`v0.4.0`)

```rust
use bulbul_safe::{BulbulSafeClient, SpeakOptions, list_voices};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let as_voices = list_voices(Some("as-IN"), None, None);
    println!("Assamese speakers: {}", as_voices.len());

    let client = BulbulSafeClient::from_env()?;
    let res = client
        .speak(
            "<b>Receipt:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN] <shout>Paid!</shout>",
            &SpeakOptions {
                language_code: "as-IN".into(), // selects kangkana_as_conversational, routes via bn-IN
                loudness: 2.2,                 // clamped <= 1.5 before synthesis
                use_crossfade: true,           // -52 dBFS trim + zero-crossing + 15 ms Hann fade
                target_lufs: Some(-16.0),      // BS.1770-4 gated loudness + 4x true-peak ceiling
                ..Default::default()
            },
            false,
        )
        .await?;

    std::fs::write("out.wav", &res.audio)?;
    println!(
        "LUFS={:?} dBTP={:?} p95={}ms circuit={:?}",
        res.clipping.as_ref().map(|c| c.lufs),
        res.clipping.as_ref().map(|c| c.true_peak_dbtp),
        res.telemetry.p95_ms,
        res.telemetry.circuit_state,
    );
    Ok(())
}
```

Core-only builds without multipart companion APIs (`Document AI`, `Mayura`, `Saaras`, `Sarvam 105B`):

```toml
bulbul-safe = { version = "0.4.0", default-features = false }
```

### Python Companion SDK (Stdlib Only)

[`sdk/python/bulbul_safe.py`](./sdk/python/bulbul_safe.py) implements the 224-voice catalog, sanitizer, Indic normalizer, chunker, AIMD limiter, circuit breaker, `/text-to-speech/stream` mode, ungated K-weighted LUFS estimate + Hann crossfade stitching, and `compute_wer_cer`, verified against the shared [`fixtures/parity.json`](./fixtures/parity.json). Full BS.1770-4 gated loudness, 4x oversampled true-peak (`dBTP`), `-52 dBFS` edge-silence trimming, zero-crossing alignment, and TPDF dithering run in the Rust crate. See [`docs/python-sdk.md`](./docs/python-sdk.md).

### CLI & CI Harness

```bash
# Inspect sanitization, Indic normalization, and chunking without calling the API
cargo run --bin bulbul-safe -- speak --text "<b>Tip:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026." --dry-run --json

# Synthesize from stdin with loudness normalization and Hann crossfade
echo "Namaste dosto, aaj hum physics padhenge." | cargo run --bin bulbul-safe -- speak - --out lesson.wav --target-lufs -16

# Run golden evaluation suite (emits report.json, report.junit.xml, and report.md in ./eval-out)
cargo run --bin bulbul-safe -- eval --suite tests/golden_suite.json --out-dir ./eval-out

# Compare against a saved baseline (exits non-zero on regression)
cargo run --bin bulbul-safe -- eval --suite tests/golden_suite.json --compare ./baseline/report.json --fail-on-regression --out-dir ./eval-out

# Benchmark TTFB, RTF, and chunk latency percentiles
cargo run --bin bulbul-safe -- bench --runs 12 --concurrency 4 --json

# Run all 10 live pre-GA API probes
cargo run --bin bulbul-safe -- audit --out audit-evidence.json
```

---

## Examples Built on `bulbul-safe`

`bulbul-safe` is the core product. Try the interactive showcase at [`/demos`](https://bulbul-safe.code-host.online/demos) or see [`examples/README.md`](./examples/README.md) for all **10 runnable examples** (8 Rust + 2 stdlib Python):

| Example | Language | Use Case | Run Offline | Live Mode |
|---|---|---|---|---|
| `upi_finance_alerts` | Rust | UPI, banking, scam-shield & ledger alerts (`₹`, dates, OTPs, `RS232` safety) | `cargo run --example upi_finance_alerts` | `-- --live` |
| `voice_agent_guard` | Rust | Voice agents & dev mentors (Markdown/code/injection stripping + `/stream`) | `cargo run --example voice_agent_guard` | `-- --live` |
| `prescription_care_voice` | Rust | Health & elder-care reminders (`Dr.`, `mg/dl`, Hindi `<whisper>`, lab URLs) | `cargo run --example prescription_care_voice` | `-- --live` |
| `story_podcast_master` | Rust | Story/explainer narration (Indic grapheme chunking, Hann crossfade, `-16 LUFS`) | `cargo run --example story_podcast_master` | `-- --live` |
| `multilingual_router` | Rust | 12-language routing (`as-IN -> bn-IN`), OPUS/stream clamps, 224-voice table | `cargo run --example multilingual_router` | Offline only |
| `ci_eval_gate` | Rust | CI audio QA gate: WER/CER, Z-score anomaly, loop detection & JUnit XML | `cargo run --example ci_eval_gate` | Offline only |
| `prism_director_pipeline` | Rust | Multi-product pipeline: `sarvam-prism` -> `bulbul-safe` -> `bulbul:v4-pro` | `cargo run --example prism_director_pipeline` | `-- --live` |
| [`drishtibook`](./examples/drishtibook/) | Rust + Next.js | Full accessible textbook reader web app wiring **8 Sarvam products** (`bulbul:v4-pro`, `sarvam-prism`, Token Factory `embeddinggemma-2` RAG + v2 chat, `dictate-v1`, Document AI, `mayura:v1`/`sarvam-translate:v1`, `sarvam-105b-conversations`, `saaras:v3`) | `cargo run --example drishtibook` | Env or session key |
| `voice_agent_quickstart.py` | Python | Stdlib-only voice-agent guard, WER/CER, duration anomaly & `/stream` MP3 | `python sdk/python/examples/voice_agent_quickstart.py` | `--live` |
| `batch_upi_alerts.py` | Python | Stdlib-only UPI/OTP/date normalizer & `as-IN -> bn-IN` / OPUS guards | `python sdk/python/examples/batch_upi_alerts.py` | `--live` |

### Reference Web App: `DrishtiBook`

[`examples/drishtibook/`](./examples/drishtibook/) is an accessible regional-language textbook reader built on top of `bulbul-safe`, Axum, and a statically exported Next.js 15 frontend (`web/`). It accepts PDFs, scanned textbook photos, `.txt`, `.md`, and `.html` files across 11 Indian languages + English, provides a live `bulbul-safe: ON / OFF` comparison toggle, `sarvam-prism` Auto-Director, `dictate-v1` voice dictation, Token Factory `embeddinggemma-2` RAG Q&A, and serves `/docs`, `/sandbox`, and `/demo`.

```bash
cargo run --example drishtibook
# App:  http://localhost:3000/
# Docs: http://localhost:3000/docs
# Demo: http://localhost:3000/demo
```

Sarvam AI products integrated in the repository:
1. **Bulbul (`bulbul:v4-pro`)** — REST and HTTP streaming TTS guarded by `bulbul-safe`
2. **Document AI (`/doc-ai/v1/job/parse`)** — PDF and scanned textbook photo extraction (skips running headers, footers, and page numbers)
3. **Mayura & Sarvam Translate (`mayura:v1` / `sarvam-translate:v1`)** — Hinglish, colloquial, and formal translation with sticky fallback
4. **Sarvam 105B (`sarvam-105b-conversations`)** — Chapter summaries, flashcards, and grounded Q&A
5. **Saaras (`saaras:v3`)** — Voice-doubt transcription and round-trip evaluation WER/CER checks

---

## Documentation

- [`docs/architecture.md`](./docs/architecture.md) — Request pipeline, transport state machine, and module layout
- [`docs/dsp-and-eval.md`](./docs/dsp-and-eval.md) — BS.1770-4 LUFS, 4x true-peak FIR, Hann crossfade, WER/CER, and Modified Z-score
- [`docs/rust-sdk.md`](./docs/rust-sdk.md) — Crate API, Cargo features, error types, and streaming
- [`docs/python-sdk.md`](./docs/python-sdk.md) — Stdlib-only Python SDK parity guide
- [`docs/cli-and-ci.md`](./docs/cli-and-ci.md) — CLI subcommands, exit codes, and GitHub Actions integration
- [`BULBUL_V4_PRO_AUDIT.md`](./BULBUL_V4_PRO_AUDIT.md) — 10-probe empirical field notes with full `request_id`s
- [`CHANGELOG.md`](./CHANGELOG.md) — Release history

---

## Repository Layout

```text
bulbul-safe/
├── src/
│   ├── lib.rs              # Public crate exports and feature gates
│   ├── normalizer.rs       # Indian 2-2-3 numbers, INR, dates, OTP, URLs, danda
│   ├── sanitizer.rs        # Entity-safe HTML/SSML/bracket/STEM sanitizer
│   ├── chunker.rs          # Unicode Indic chunker with BoundaryKind & emotion stack
│   ├── dsp.rs              # BS.1770-4 LUFS, 4x dBTP FIR, Hann crossfade, TPDF dither
│   ├── wav.rs              # Strict PCM16 WAV parser, stitcher & acoustic report
│   ├── eval.rs             # WER/CER, 3-gram loop check, Modified Z-score, JUnit/MD
│   ├── client.rs           # AIMD limiter, circuit breaker, Retry-After, REST + Stream
│   ├── voices.rs           # 224 API-validated Pro speakers & language router
│   ├── sarvam.rs           # Optional companion APIs (feature = "companion")
│   └── bin/bulbul-safe.rs  # CLI (voices, sanitize, parse, speak, batch, eval, bench, audit, sync-voices)
├── sdk/python/             # Stdlib-only Python SDK, pyproject.toml & parity tests
├── fixtures/parity.json    # Shared Rust/Python sanitizer, chunker & WER/CER fixture
├── tests/
│   ├── golden_suite.json   # 12 evaluation cases
│   └── integration.rs      # 7 deterministic mock-HTTP & parity integration tests
├── docs/                   # Engineering reference docs
├── examples/drishtibook/   # Axum reference app, /docs sandbox & /demo page
├── audit-evidence.json     # Full 10-probe live JSON evidence
└── .github/workflows/ci.yml
```

## License
MIT — see [`LICENSE`](./LICENSE).
