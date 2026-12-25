# Sarvam AI `bulbul:v4-pro` — Live Pre-GA Engineering Audit

Empirical field notes gathered during the **Sarvam Year-End Hackathon (Dec 2026)** directly against `https://api.sarvam.ai/text-to-speech` and `/text-to-speech/stream` (`model="bulbul:v4-pro"`), verified via raw 16-bit PCM inspection and `saaras:v3` round-trip transcription.

Every failure below motivated a specific safeguard in **`bulbul-safe`**.

---

## 1. Summary of Verified Findings

| # | Category | Finding | Evidence / Repro | Safeguard in `bulbul-safe` |
|---|---|---|---|---|
| 1 | **Rate Limits** | **Undocumented in-flight concurrency cap = 4** on `bulbul:v4-pro`. Firing 5 parallel requests immediately returns `429 rate_limit_exceeded_error` (`"Too many model='bulbul:v4-pro' requests in flight for this subscription"`). | 5 parallel requests → `[200, 200, 429, 200, 200]` (`20261225_9ed6813d-7528-4cb7-8150-45ee9f23d...`) | Built-in `tokio::sync::Semaphore::new(4)` + exponential backoff on `429`/`503`/`504` |
| 2 | **Neural Hallucination** | **Unsupported `[BRACKET]` sound tags trigger garbled neural gibberish** instead of clean stripping or `400` errors. | `A [CHUCKLE] B [SOB] C [WEEP] D [GASP] E [YAWN] F.` → `"A chocolate B C W V D S"` (`20261225_b05280da...`). `[SNEEZE]..[CLEARS THROAT]` → `"A ski, P.S.N.I.F.C. grown, D.M.B.R.E.A. fuel gum, Shoji."` (`20261225_be45350e...`) | `sanitizer.rs` maps common aliases (`[CHUCKLE]`→`[LAUGH]`) and strips all unsupported `[BRACKET]` tags |
| 3 | **Markup Leakage** | **HTML, SSML, and unknown `<angle>` tags are spoken verbatim** with **`warnings: null`**. | `<b>bold text</b> <break time='1s'/>` → `"Less than B greater than bold text less than by B greater than..."`; `<joy>` → `"less than joy, greater than"` (`20261225_4566094f...`, `20261225_e2f79125...`) | `sanitizer.rs` strips HTML/SSML/Markdown and maps or strips unknown `<angle>` tags |
| 4 | **Audio Clipping** | **Hard PCM clipping occurs on `<shout>` starting even at default `loudness=1.0`**, scaling steeply toward `2.5` — always with `warnings: null`. | Raw 16-bit PCM on `ashwin_en_sports_energetic`: `loudness=1.0` (`2` clipped), `1.8` (`10`), `2.1` (`36`), `2.5` (`133` clipped samples, `peak=1.0000`, `rms=-9.13 dB`) | `client.rs` clamps `loudness <= 1.5` by default + `wav::inspect_wav_clipping` reports peak & clipped samples |
| 5 | **Speaker Catalog & Assamese Bug** | API validator exposes **224 Pro speakers** (`hi:116`, `en:62`, `enhi:13`, `mr:9`, `kn:4`, `pa:4`, `ta:4`, `te:4`, `bn:3`, `gu:3`, `as:2`, `ml:0`, `od:0`). Passing `as-IN` with `kangkana_as_conversational` fails with `400`, **yet** passing `bn-IN` succeeds (`200 OK`) and speaks Assamese script cleanly. | `as-IN` → `400` (`20261225_ab16712a...`); `bn-IN` + `kangkana_as_conversational` → `200 OK` (`20261225_0159dda1...`); Gujarati `pooja_gu_customer` → `200 OK` (`20261225_5b965d20...`) | `voices.rs` ships all 224 verified speakers; `client.rs` routes `as-IN`→`bn-IN` and falls back invalid voices cleanly |
| 6 | **500-Char Limit & QA-Skip Warning** | Limit is **Unicode characters** (`500` Devanagari chars / `1,358` UTF-8 bytes → `200`; `501` → `400`). Clean 473–490 char prose (`35–37s`) returns `warnings: null`, whereas ultra-short clips (`"Ok."`, `0.56s`) and anomalous/repetitive generations return `"Some of the audio could not be quality-checked, so it may contain mistakes."` | `"Ok."` (`20261225_d6eca766...`), 490-char EN prose (`20261225_a8eab832...`), 473-char HI prose (`20261225_022b8501...`) | `chunker.rs` counts Unicode chars (`chars().count()`), splits on `.!?।॥`, caps at 440 chars |
| 7 | **Emotion Decay** | `<whisper>` measurably rises in RMS energy over multi-sentence paragraphs. | `rustom_en_suspense`: Neutral `-15.73 dB` (`10.32s`) vs `<whisper>` `-15.15 dB` (`13.20s`), End − Start drift **`+3.71 dB`** (`+0.47 dB/s`, `20261225_eb5b1ba3...`, `20261224_106a68cc...`) | `chunker.rs` re-injects active emotion tags onto continuation chunks |
| 8 | **Codec / Docs Mismatch** | `opus` error lists `12000 Hz` as supported (`8000, 12000, 16000, 24000, 48000 Hz`), which is omitted from the preview docs; HTTP streaming strictly caps at `24000 Hz`. | `opus @ 22050 Hz` → `400`; `stream @ 32000 Hz` → `400` (`20261225_a5fc8e14...`) | `client.rs` upgrades `opus` rate to `24000 Hz` and clamps stream sample rates to `<= 24000 Hz` |
| 9 | **Hidden Auto-Aliases (Positive)** | API already resolves a few aliases & conflicts cleanly via `warnings[]`: `<excited>`→`<happy>`, `[GIGGLE]`→`[LAUGH]`, `<angry><whisper>`→`<angry>`, duplicate `[LAUGH]` merged. | `20261225_4566094f...`, `20261225_...` | Preserved and extended across common aliases in `sanitizer.rs` |
| 10 | **Streaming Latency (Cold Check)** | HTTP Streaming (`mp3`) delivers audio ~2–3× faster to first sound than REST with zero end truncation. | Cold fresh text: **`577 ms`** headers, **`611 ms`** first audio chunk, **`1,371 ms`** total (`160.9 KB`); REST MP3 parity: `1,520 ms` headers / `2,021 ms` total | Supported natively via `ApiMode::Stream` in `client.rs` |
| 11 | **Tech Jargon & Mixed Commas** | Developer tokens (`kubectl` → `"CMPCR"`, `async/await SDK v4.2.1-beta` → `"Sint by await SKV4 2.1 beta"`) and `GST incl.` (`"GST incla"`) mispronounce silently. Standalone `$1,234,567` passed 2/2 times; in one mixed-comma sentence (`₹12,34,567` + `$1,234,567`), round-trip STT heard `1,23,567` (`20261225_6811da76...`, warrants manual audio review to isolate TTS vs STT). | Logged with `request_id`s for Sarvam speech team inspection | `sanitizer.rs` expands common STEM symbols (`x^2`, `≥`, `°C`, `√`) |

---

## 2. Notable Strengths Verified

- **Indic phonetics:** Hindi tongue-twisters (`चंदू के चाचा... कच्चा पापड़ पक्का पापड़`) and Tamil retroflex `ழ` (`வாழைப்பழம் வழுக்கி விழுந்தது...`) transcribed with **0% error**.
- **Degenerate input safety:** Punctuation-only (`... ???`), emoji-only (`🔥😂🙏✨`), and tag-only (`<happy>   </happy>`) inputs cleanly return structured `400` errors rather than hallucinating speech.
- **Unicode & symbols:** Zero-width characters (`\u200B`, `\u200D`, `\uFEFF`), unclosed `<whisper>` at EOF, stray `</angry>`, Roman numerals (`World War II`, `King Henry VIII`), fractions (`3/4`), negative temperatures (`-5°C`), and `2 + 2 = 4` all synthesized accurately.

---

## 3. Concrete Recommendations for GA Launch

1. **Document the `4` in-flight concurrency limit** on the Rate Limits page and return a `Retry-After` header on `429` responses.
2. **Reject or strip unrecognized `[BRACKET]` tokens** before acoustic synthesis so typos like `[CHUCKLE]` or `[SNEEZE]` never produce gibberish audio.
3. **Add a soft limiter (e.g. `-0.5 dBFS` ceiling)** before PCM quantization so `<shout>` at `loudness >= 1.0` does not hard-clip.
4. **Reconcile the 224-voice catalog with the preview docs** — either enable `as-IN` for `kangkana_as_conversational` / `mouchumi_as_conversational` or remove them from the Pro validator, and document the 3 working Gujarati (`gu`) and specialized `numbers` / `audiobook` / `medical` / `kyc` voices.
