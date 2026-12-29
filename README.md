# `Bulbul Safe` (`bulbul-safe`)

[![CI](https://github.com/Arsh-Pathan/Bulbul-Safe/actions/workflows/ci.yml/badge.svg)](https://github.com/Arsh-Pathan/Bulbul-Safe/actions/workflows/ci.yml)
![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-orange)
![Python 3.9+ stdlib](https://img.shields.io/badge/python-3.9%2B%20stdlib-blue)
![Tests](https://img.shields.io/badge/offline%20tests-81%20passing-brightgreen)
![License: MIT](https://img.shields.io/badge/license-MIT-lightgrey)

Unofficial reliability SDK (`v0.4.1`), pure-Rust broadcast DSP stitcher, strict CLI, CI evaluation harness, and stdlib-only Python companion for Sarvam AI `bulbul:v4-pro` (and `bulbul:v4-flash`) text-to-speech.

**Live Proof (same input, `aparna_en_companion`):** `<b>Exam Tip:</b> Water boils at 100&deg;C. [YAWN]` — Raw API: **13.79 s** (request prefix `20261225_63e73175`) vs. `bulbul-safe`: **3.89 s** (**3.5x shorter, 0 clipped**, prefix `20261225_adaefd29`).

- **Interactive A/B Demos (Start Here):** [`https://bulbul-safe.code-host.online/demos`](https://bulbul-safe.code-host.online/demos)
- **Live Sanitizer & Chunker Sandbox:** [`https://bulbul-safe.code-host.online/sandbox`](https://bulbul-safe.code-host.online/sandbox)
- **Docs & 10-Probe Audit:** [`https://bulbul-safe.code-host.online/docs`](https://bulbul-safe.code-host.online/docs)
- **DrishtiBook Reference App:** [`https://bulbul-safe.code-host.online`](https://bulbul-safe.code-host.online)
- **Demo Video (1080p):** [`https://bulbul-safe.code-host.online/demo`](https://bulbul-safe.code-host.online/demo) · [YouTube](https://youtu.be/OGd7jzOX5xQ)

[![Bulbul Safe 97s Demo — Watch on YouTube](https://img.youtube.com/vi/OGd7jzOX5xQ/maxresdefault.jpg)](https://youtu.be/OGd7jzOX5xQ)

## Judge's 60-Second Verification Checklist (No API Key Required)

```bash
# 1. Run all Rust unit, mock-HTTP integration, core-only, and Python parity tests
cargo test --all-targets && cargo test --no-default-features
python -m unittest discover -s sdk/python -v

# 2. Inspect sanitization, language-aware Indic normalization, routing, and chunking offline
cargo run --bin bulbul-safe -- speak --text "<b>Tip:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN]" --dry-run --json

# 3. Verify Tamil/Indic text does NOT get English words ("rupees", "Celsius") injected
cargo run --bin bulbul-safe -- sanitize --text "வெப்பநிலை 100°C, விலை ₹500." --lang ta-IN
```

## Architecture Pipeline

```mermaid
flowchart LR
    A["Raw Text / HTML / Markdown / PDF"] --> B["Optional Guarded LLM Refine<br/>sarvam-105b + verify_refinement"]
    B --> C["Sanitizer + Language-Aware<br/>Indic Normalizer"]
    C --> D["Unicode Scalar Chunker<br/>440 pro / up to 2450 flash"]
    D --> E["AIMD Limiter (<=4)<br/>+ Circuit Breaker + Routing"]
    E --> F["Pure-Rust DSP Stitcher<br/>Hann Crossfade + BS.1770-4 LUFS + 4x dBTP"]
    F --> G["WAV / Audio + QA Report"]
```

Ships with **10 runnable examples** (8 Rust + 2 stdlib Python) — including UPI/finance alerts, prescription reminders, LLM voice-agent guards, CI eval gates, `sarvam-prism` auto-direction, `-16 LUFS` story mastering, multilingual routing, and [`DrishtiBook`](./examples/drishtibook/).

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
| Unicode char ceiling | `500` Devanagari chars -> `200`; `501` chars -> `400` | Unicode scalar chunker with danda (`।`, `॥`), Urdu (`۔`), abbreviation, initial, decimal, and tag-boundary guards (`440` pro / up to `2450` flash) |
| Assamese routing | Raw `as-IN` returns `400` on `bulbul:v4-pro`; routing via `bn-IN` returns `200` | Resolves `kangkana_as_conversational` before rewriting `language_code` to `bn-IN` |
| OPUS & stream sample rates | OPUS rejects `22050 Hz`; HTTP streaming rejects `32000 Hz` | Upgrades invalid OPUS rates to `24000 Hz` and clamps stream requests to `<= 24000 Hz` |

---

## Quickstart

### Verify Offline in 30s (No API Key)

Prerequisites: Rust `1.88+` (and optional Python `3.9+` with zero external packages for `sdk/python/bulbul_safe.py`).

```bash
cargo test --all-targets
cargo test --no-default-features
cargo clippy --all-targets -- -D warnings
cargo test --doc
python -m unittest discover -s sdk/python -v
# 81 tests green (50 Rust unit, 11 Rust integration, 7 CLI integration, 3 doc-tests, 10 Python parity; core-only subset verified separately)
```

### Run Live (With `SARVAM_API_KEY`)

```bash
cp .env.example .env
# Edit .env and set SARVAM_API_KEY=sk_...
cargo run --bin bulbul-safe -- audit --out audit-evidence.json
```

### Rust Library (`v0.4.1`)

```toml
# Cargo.toml
[dependencies]
bulbul-safe = { git = "https://github.com/Arsh-Pathan/Bulbul-Safe" }
```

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
                language_code: "en-IN".into(), // language-aware INR/date/STEM expansion
                loudness: 2.2,                 // clamped <= 1.5 before synthesis
                use_crossfade: true,           // -52 dBFS trim + zero-crossing + Hann fades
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

Core-only builds without multipart companion APIs (`Document AI`, `Mayura`, `Saaras`, `Sarvam 105B`, `Prism`, `Dictate`, `Token Factory`):

```toml
bulbul-safe = { git = "https://github.com/Arsh-Pathan/Bulbul-Safe", default-features = false }
```

### Python Companion SDK (Stdlib Only)

[`sdk/python/bulbul_safe.py`](./sdk/python/bulbul_safe.py) implements the 224-voice catalog, sanitizer, Indic normalizer, chunker, AIMD limiter, circuit breaker, incremental `/text-to-speech/stream` (`on_chunk` callback), `verify_refinement`, `detect_repetition_loops`, ungated K-weighted LUFS estimate + Hann crossfade stitching, and `compute_wer_cer`, verified against the shared [`fixtures/parity.json`](./fixtures/parity.json). Full BS.1770-4 gated loudness, 4x oversampled true-peak (`dBTP`), `-52 dBFS` edge-silence trimming, zero-crossing alignment, and TPDF dithering run in the Rust crate. See [`docs/python-sdk.md`](./docs/python-sdk.md).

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

[`examples/drishtibook/`](./examples/drishtibook/) is an accessible regional-language textbook reader built on top of `bulbul-safe`, Axum, and a statically exported Next.js 15 frontend (`web/`). It accepts PDFs, scanned textbook photos, `.txt`, `.md`, and `.html` files across 11 Indian languages + English, provides a live `bulbul-safe: ON / OFF` comparison toggle, `sarvam-prism` Auto-Director, `dictate-v1` voice dictation, Token Factory `embeddinggemma-2` RAG Q&A, and serves `/demos`, `/sandbox`, `/docs`, and `/demo`.

```bash
cargo run --example drishtibook
# App:     http://localhost:3000/
# Demos:   http://localhost:3000/demos
# Sandbox: http://localhost:3000/sandbox
# Docs:    http://localhost:3000/docs
# Demo:    http://localhost:3000/demo
```

Sarvam AI products integrated in the repository:
1. **Bulbul (`bulbul:v4-pro` / `bulbul:v4-flash`)** — REST and HTTP streaming TTS guarded by `bulbul-safe`
2. **Sarvam Prism (`sarvam-prism`)** — System-1 domain, STEM, and TTS-hazard scoring with ranked regional voice fallback
3. **Token Factory (`embeddinggemma-2`)** — Embeddings-backed chapter paragraph retrieval in DrishtiBook Q&A
4. **Dictate (`dictate-v1`)** — Voice-to-clean-text input in DrishtiBook with cleanup count feedback
5. **Document AI (`/doc-ai/v1/job/parse`)** — PDF and scanned textbook photo extraction (skips running headers, footers, and page numbers)
6. **Mayura & Sarvam Translate (`mayura:v1` / `sarvam-translate:v1`)** — Hinglish, colloquial, and formal translation with sticky fallback and prosody-tag masking
7. **Sarvam 105B (`sarvam-105b-conversations`)** — Guarded TTS text refinement (`bulbul-safe refine` / `/api/refine`), summaries, flashcards, and grounded Q&A
8. **Saaras (`saaras:v3`)** — Voice-doubt transcription and round-trip evaluation (`mode="verbatim"` / `"codemix"`) WER/CER checks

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
│   ├── normalizer.rs       # Language-aware Indic/INR/date/OTP/URL/danda normalizer
│   ├── sanitizer.rs        # Entity-safe HTML/SSML/bracket/STEM sanitizer (lang-aware)
│   ├── refiner.rs          # Guarded sarvam-105b text refiner & deterministic verifier
│   ├── chunker.rs          # Unicode Indic chunker with BoundaryKind & emotion stack
│   ├── dsp.rs              # Cached 4x dBTP FIR, BS.1770-4 LUFS, Hann fades, TPDF dither
│   ├── wav.rs              # Strict PCM16 WAV parser (incl. streaming 0-len), stitcher & QA
│   ├── eval.rs             # Indic-digit-folded WER/CER, 3-gram loop check, Z-score, JUnit/MD
│   ├── client.rs           # AIMD limiter, circuit breaker, Retry-After, spawn_blocking DSP
│   ├── voices.rs           # 224 API-validated Pro speakers & language router
│   ├── sarvam.rs           # Companion APIs (feature = "companion")
│   └── bin/bulbul-safe.rs  # CLI (voices, sanitize, refine, parse, speak, batch, eval, bench, audit, sync-voices)
├── sdk/python/             # Stdlib-only Python SDK, examples, pyproject.toml & parity tests
├── fixtures/parity.json    # Shared Rust/Python sanitizer, chunker, refiner, loop & WER/CER fixture
├── tests/
│   ├── golden_suite.json   # 18 evaluation cases across 12 Indian languages
│   ├── integration.rs      # 11 deterministic mock-HTTP & parity integration tests
│   └── cli.rs              # 7 end-to-end CLI integration tests
├── docs/                   # Engineering reference docs
├── examples/               # 8 Rust examples incl. drishtibook/ (Axum + static Next.js)
├── web/                    # Next.js 15 frontend exported to examples/drishtibook/static/
├── audit-evidence.json     # Full 10-probe live JSON evidence
├── Dockerfile              # Prebuilt Linux x86_64 fast-deploy image (SHA-256 verified)
├── Dockerfile.source       # Multi-arch source build image (CLI + DrishtiBook + HEALTHCHECK)
└── .github/workflows/ci.yml
```

## License
MIT — see [`LICENSE`](./LICENSE).
