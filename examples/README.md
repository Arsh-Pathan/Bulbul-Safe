# Examples Built on `bulbul-safe`

`bulbul-safe` is the core SDK, DSP stitcher, and CI evaluation harness. The examples below show how different Sarvam AI applications use it to avoid real raw-TTS failure modes (markup readouts, broken Indic chunking, `₹`/date/OTP misreads, HTTP 429 stalls, clipping, and `as-IN` routing errors).

| Example | Use Case | Offline Default | Live Synthesis |
|---|---|---|---|
| `upi_finance_alerts` | UPI, banking, scam-shield, and expense alerts (`₹`, dates, OTPs, `RS232` safety) | `cargo run --example upi_finance_alerts` | `-- --live` |
| `voice_agent_guard` | Voice agents, coding mentors, and LLM tutors (Markdown/code/injection stripping + `/stream`) | `cargo run --example voice_agent_guard` | `-- --live` |
| `story_podcast_master` | Story, explainer, and dubbing pipelines (Indic grapheme chunking, Hann crossfade, `-16 LUFS` mastering) | `cargo run --example story_podcast_master` | `-- --live` |
| `multilingual_router` | 12-language voice switching, `as-IN -> bn-IN` routing, OPUS/stream rate clamps, 224-voice catalog | `cargo run --example multilingual_router` | Offline only |
| [`drishtibook`](./drishtibook) | Full accessible textbook reader web app wiring 8 Sarvam products (`bulbul:v4-pro`, `sarvam-prism`, Token Factory RAG, `dictate-v1`, Document AI, `mayura:v1`, `sarvam-105b-conversations`, `saaras:v3`) | `cargo run --example drishtibook` | Uses `SARVAM_API_KEY` or session key |
