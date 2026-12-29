# Python Companion SDK Guide

[`sdk/python/bulbul_safe.py`](../sdk/python/bulbul_safe.py) is a single-file, zero-dependency implementation using only the Python standard library (`http.client`, `asyncio`, `re`, `wave`, `struct`, `math`, `threading`, `urllib.parse`).

## Installation

```bash
pip install ./sdk/python
```

Or vendor `sdk/python/bulbul_safe.py` directly into your project.

## Parity With Rust `v0.4.1`

| Area | Status |
|---|---|
| 224-speaker catalog & `as-IN` -> `bn-IN` routing | Matching |
| Entity-safe sanitizer & `&lt;emotion&gt;` / `&#91;SOUND&#93;` neutralization | Matching (`fixtures/parity.json`) |
| Math (`x<y`, `2 * 3 * 4`, `__init__`, `vector<int>`, `a \|\| b`) & `[sic]`/`[NCERT]` | Matching (`fixtures/parity.json`) |
| Language-aware Indic normalizer (`en-IN`, `hi-IN`, regional passthrough, 4 danda scripts) | Matching |
| Guarded LLM refinement verifier (`verify_refinement`, `RefinementViolation`) | Matching |
| Unicode chunker (`440` pro / `2450` flash, `tag_reserve`, emotion stack) | Matching (`fixtures/parity.json`) |
| Punctuation-aware pauses, `pause_override_sec`, AIMD limiter, RFC 9110 `Retry-After` | Matching |
| 3-state circuit breaker (`CircuitOpenError`), lazy `asyncio.Lock`/`Condition` (Python 3.9+) | Matching |
| Indic-digit-folded `compute_wer_cer` | Matching (`fixtures/parity.json`) |
| Persistent `http.client` pooling, `enable_preprocessing`, `detect_repetition_loops`, RTT-gated AIMD, and incremental streaming (`synthesize_stream_with_callback`) | Matching |
| Acoustic DSP (`check_duration_anomaly`, Hann crossfade, LUFS) | Partial: Python computes ungated K-weighted LUFS and skips 4x dBTP, `-52 dBFS` trim, zero-crossing alignment, TPDF dither, and `active_speech_ratio` checks (full pipeline lives in Rust) |

## Typed Exceptions

- `BulbulError` — base error class
- `BulbulAPIError(status, message)` — HTTP error responses from Sarvam
- `CircuitOpenError(retry_after_ms)` — circuit breaker open fail-fast

## Example

```python
import asyncio
from bulbul_safe import BulbulSafeClient, SpeakOptions, list_voices, compute_wer_cer

async def main():
    voices = list_voices(language="as-IN")
    print("Assamese speakers:", [v.id for v in voices])

    client = BulbulSafeClient()  # Reads SARVAM_API_KEY
    res = await client.speak(
        "<b>Note:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN] Water boils at 100&deg;C.",
        SpeakOptions(
            language_code="en-IN",
            loudness=2.2,
            use_crossfade=True,
            target_lufs=-16.0,
        ),
    )
    with open("out.wav", "wb") as f:
        f.write(res.audio)

    sres = await client.speak(
        "Streaming audio check.",
        SpeakOptions(mode="stream", language_code="en-IN", output_audio_codec="mp3"),
    )
    print("stream bytes:", len(sres.audio))

    metrics = compute_wer_cer("<b>Hello</b> world", "hello world")
    print(f"WER={metrics.wer:.2f} CER={metrics.cer:.2f}")

asyncio.run(main())
```

## Running Tests

```bash
python -m unittest discover -s sdk/python -v
```

Tests run offline against `fixtures/parity.json` and an ephemeral local `HTTPServer` covering `429` retries, streaming, and circuit breaker recovery.
