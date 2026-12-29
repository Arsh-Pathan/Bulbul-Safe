# Examples Built on `bulbul-safe`

`bulbul-safe` is the core SDK, DSP stitcher, and CI evaluation harness. The **10 runnable examples** below (8 Rust + 2 stdlib Python) show how real Sarvam AI applications avoid raw-TTS failure modes (markup readouts, broken Indic chunking, `₹`/date/OTP misreads, HTTP 429 stalls, clipping, and `as-IN` routing errors).

Interactive browser showcase: [`https://bulbul-safe.code-host.online/demos`](https://bulbul-safe.code-host.online/demos)

| Example | Language | Use Case | Offline Default | Live Mode |
|---|---|---|---|---|
| `upi_finance_alerts` | Rust | UPI, banking, scam-shield, and expense alerts (`₹`, dates, OTPs, `RS232` safety) | `cargo run --example upi_finance_alerts` | `-- --live` |
| `voice_agent_guard` | Rust | Voice agents, coding mentors, and LLM tutors (Markdown/code/injection stripping + `/stream`) | `cargo run --example voice_agent_guard` | `-- --live` |
| `prescription_care_voice` | Rust | Health & elder-care medication reminders (`Dr.`, `mg/dl`, gentle Hindi `<whisper>`, lab URLs) | `cargo run --example prescription_care_voice` | `-- --live` |
| `story_podcast_master` | Rust | Story, explainer, and dubbing pipelines (Indic grapheme chunking, Hann crossfade, `-16 LUFS` mastering) | `cargo run --example story_podcast_master` | `-- --live` |
| `multilingual_router` | Rust | 12-language voice switching, `as-IN -> bn-IN` routing, OPUS/stream rate clamps, 224-voice catalog | `cargo run --example multilingual_router` | Offline only |
| `ci_eval_gate` | Rust | CI audio QA gate: WER/CER, Modified Z-score duration anomaly, repetition loops, baseline diff & JUnit XML | `cargo run --example ci_eval_gate` | Offline only |
| `prism_director_pipeline` | Rust | Multi-product pipeline: `sarvam-prism` auto-director (`output_tokens: 0`) -> `bulbul-safe` -> `bulbul:v4-pro` | `cargo run --example prism_director_pipeline` | `-- --live` |
| [`drishtibook`](./drishtibook) | Rust + Next.js | Full accessible textbook reader web app wiring **8 Sarvam products** (`bulbul:v4-pro`, `sarvam-prism`, Token Factory RAG, `dictate-v1`, Document AI, `mayura:v1`, `sarvam-105b-conversations`, `saaras:v3`) | `cargo run --example drishtibook` | Env or session key |
| `voice_agent_quickstart.py` | Python (stdlib) | LLM voice-agent guard, chunking, WER/CER, duration anomaly check & `/stream` MP3 | `python sdk/python/examples/voice_agent_quickstart.py` | `--live` |
| `batch_upi_alerts.py` | Python (stdlib) | Indian UPI/OTP/date normalization + `as-IN -> bn-IN` & OPUS pre-flight guards | `python sdk/python/examples/batch_upi_alerts.py` | `--live` |

## Run All Offline Examples (No API Key Required)

> Note: `prism_director_pipeline` and `drishtibook` require the default `companion` feature flag.

```bash
for ex in upi_finance_alerts voice_agent_guard prescription_care_voice story_podcast_master multilingual_router ci_eval_gate prism_director_pipeline; do
  cargo run --example "$ex"
done
python sdk/python/examples/voice_agent_quickstart.py
python sdk/python/examples/batch_upi_alerts.py
```
