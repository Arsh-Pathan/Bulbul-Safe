# Sarvam AI `bulbul:v4-pro` — Live Pre-GA Audit

Field notes recorded against `https://api.sarvam.ai/text-to-speech` and `/text-to-speech/stream` (`model="bulbul:v4-pro"`), verified with raw 16-bit PCM inspection and `saaras:v3` round-trip transcription.

Full probe JSON with unmodified `request_id` values is stored in [`audit-evidence.json`](./audit-evidence.json) (`timestamp_unix: 1798207603`). Re-run at any time with:

> **Snapshot Provenance:** `audit-evidence.json` is preserved verbatim from the `2026-12-25` pre-GA live capture (keeping every original `request_id` intact). Running `bulbul-safe audit` on `v0.4.1` extends Probe 4 to a 4-point loudness sweep (`1.0, 1.5, 2.0, 2.5` with BS.1770-4 LUFS and 4x true-peak `dBTP`), adds `wer` fields on Probes 2–3, and records `whisper_spectral_hf` (`>2.5 kHz` ratio) on Probe 10.

```bash
cargo run --bin bulbul-safe -- audit --out audit-evidence.json
```

---

## 1. 10-Probe Summary

| # | Probe | Observed Behavior | Full `request_id` Evidence | Guard in `bulbul-safe` |
|---|---|---|---|---|
| 1 | `concurrency_5x` | 5 parallel requests return `4/5` HTTP `200` and `1` HTTP `429` (`"Too many model='bulbul:v4-pro' requests in flight..."`). | `200`: `20261225_25ad8276-4efe-4871-922a-8acf32a711bf`, `20261225_3804484c-1abc-4686-ab80-db382b70382d`, `20261225_d0603381-8dbb-46a7-9e38-65d4c0db6788`, `20261225_4a3e6a8b-2b80-4fb2-8ff4-6b6e201e4d85` (`429` had `request_id: null`) | AIMD concurrency limiter (cap `4`), shared cooldown outside the permit slot, RFC 9110 `Retry-After` parsing, full-jitter backoff |
| 2 | `unsupported_brackets` | Input `"A [CHUCKLE] B [YAWN] C."` transcribed via `saaras:v3` as `"A chuckle, B, I."` with `warnings: []`. | `20261225_36685623-f11d-4f22-ac07-5895932face3` | Maps known aliases (`[CHUCKLE]` -> `[LAUGH]`), removes unknown vocal cues, preserves `[sic]` / `[Note]` / `[1]` |
| 3 | `html_literal_readout` | Input `"<b>bold text</b> check."` transcribed via `saaras:v3` as `"less than B, greater than bold text, less than by B, greater than check."` with `warnings: []`. | `20261225_9340b5be-5696-457a-aa77-1d35cae45ea9` | Allowlist HTML/SSML stripping, entity decoding before strip, `&lt;emotion&gt;` neutralization, preserves `x<y` / `vector<int>` |
| 4 | `loudness_clipping` | `<shout>` on `ashwin_en_sports_energetic`: `loudness=1.0` peaked at `0.9793` (`0` clipped, `rms=-13.78 dB`); `loudness=2.5` clipped `70` samples (`0.113%`, `peak=1.0`, `rms=-9.23 dB`), both with `warnings: []`. | `1.0`: `20261225_8e313bd5-d53c-4393-bc1a-79e4d70848cf`; `2.5`: `20261225_4e691a29-264e-4567-9114-6a0e92b5ca5f` | Clamps `loudness <= 1.5` before synthesis; reports pre-attenuation `raw_peak`, `raw_clipped_samples`, `raw_true_peak_dbtp`, and applies optional ceiling |
| 5 | `cold_http_stream` | Streaming `mp3` returned headers in `206 ms`, first audio chunk in `216 ms`, and `203,128` bytes in `1,514 ms` (`warnings: []`). | `20261225_7d337506-0233-493a-bc5f-cf4984ca5cd4` | Streaming in Rust (`synthesize_stream_with_callback`) and `/text-to-speech/stream` mode in Python (`SpeakOptions(mode="stream")`, buffered body) |
| 6 | `regional_and_hidden_voices` | Catalog validates `224` speakers (`hi:116`, `en:62`, `enhi:13`, `mr:9`, `kn:4`, `pa:4`, `ta:4`, `te:4`, `bn:3`, `gu:3`, `as:2`, `ml:0`, `od:0`). Raw `as-IN` fails `HTTP 400`, while routing `kangkana_as_conversational` via `bn-IN` returns `200 OK`. `gu-IN`, `ml-IN` fallback, and `od-IN` fallback return `200 OK`. | `gu-IN`: `20261225_869fe57c-61cb-4d89-9715-811144827091`; `as-IN` `400`: `20261225_5840b18f-662c-4997-bef1-1173e3bef7a6`; `as-IN` via `bn-IN` `200`: `20261225_a292810b-59b9-47dd-8f8a-5074579831bc`; `ml-IN`: `20261225_8976fe57-ae39-4e97-a100-f2c534146303`; `od-IN`: `20261225_2e8bea55-175e-4663-80c3-0ee01fcb1627` | Resolves `as-IN` default speaker before rewriting `language_code` to `bn-IN`; exports all `224` speakers in Rust and Python |
| 7 | `opus_22050_error` | `opus @ 22050 Hz` returns `HTTP 400` listing `8000, 12000, 16000, 24000, 48000 Hz` (`12000 Hz` undocumented). | `20261225_3394f734-d471-4bcd-833a-db99fbec5c95` | Upgrades invalid OPUS rates (such as `22050 Hz`) to `24000 Hz` |
| 8 | `stream_32000_cap` | HTTP streaming at `32000 Hz` returns `HTTP 400` (`"Speech sample rate can only be 8000, 16000, 22050, 24000 Hz"`). | `20261225_29519eb7-d352-4060-8c44-d7c8b8bc4246` | Clamps streaming sample rates to `<= 24000 Hz` |
| 9 | `unicode_500_vs_501_limit` | `500` Devanagari chars (`1,288` bytes) -> `200 OK`; `501` chars (`1,291` bytes) -> `HTTP 400`. | `500`: `20261225_2efa46c4-72d7-4d01-9736-6af225fa7073`; `501`: `20261225_913c588e-d7da-4dea-8e50-a243c9958299` | Unicode scalar chunker (`440` for `v4-pro`, `2450` for `v4-flash`) |
| 10 | `whisper_rms_drift` | On the 3-sentence `rustom_en_suspense` test: neutral (`17.12s`, `-15.47 dB`, `end - start = +0.34 dB`) vs `<whisper>` (`18.48s`, `-15.51 dB`, `end - start = -0.10 dB`). Drift is prompt-dependent rather than monotonic. | neutral: `20261225_c86a4e9d-a9df-4bdd-a452-0c28d168f008`; `<whisper>`: `20261225_2caed56a-9a70-472b-bc06-22998af273c2` | Carries active emotion tags across chunk boundaries for stylistic continuity |

---

## 2. Additional Live Checks

- **Textbook A/B capture (`aparna_en_companion`):** Input `"<b>Exam Tip:</b> Water boils at 100&deg;C. [YAWN]"` — raw took `13.79s` (`20261225_63e73175`); sanitized guarded run took `3.89s` (`20261225_adaefd29`), `3.5x` shorter with `raw_clipped_samples=0`.
- **Parameter aliases:** Both `language_code` (`20261225_ac689e95-455c-460b-8be0-fa6973ce4239`) and `target_language_code` (`20261225_25bfc6ae-ca5e-4edb-a1d6-4f950a53ff0e`) return `200 OK`. `bulbul-safe` sends `language_code` across all paths.
- **Document AI (`POST /doc-ai/v1/job/parse`):** Verified on PDF uploads (`01a2ad7e-e107-7ece-a8c9-565276fef47e`, `01a2ad8e-2673-7c5b-a323-d84cbf037a7e`). `/results` returns gzip when negotiated, so `reqwest` enables `gzip`.
- **Cross-voice fallback (`ml-IN`, `od-IN`):** Translate + TTS return `200 OK` using `roopa_hi_narration` as fallback until native Malayalam and Odia `v4-pro` speakers ship.

---

## 3. GA Recommendations

1. Document the `4` in-flight concurrency limit and return `Retry-After` and `request_id` on `429` responses.
2. Strip or warn on unrecognized `[BRACKET]` tokens before acoustic synthesis.
3. Add an upstream soft limiter before PCM quantization to avoid silent clipping on `<shout>` at high `loudness`.
4. Enable `as-IN` directly for `kangkana_as_conversational` / `mouchumi_as_conversational` or document `bn-IN` routing; add native `ml-IN` and `od-IN` voices; list `12000 Hz` in the OPUS rate table.
