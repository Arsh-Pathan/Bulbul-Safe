# `bulbul-safe` Python Companion SDK

Stdlib-only Python implementation mirroring the `bulbul-safe v0.4.0` Rust crate. Verified against the shared [`fixtures/parity.json`](../../fixtures/parity.json).

## Features
- 224 API-validated `bulbul:v4-pro` speakers with `as-IN` -> `bn-IN` routing
- Entity-safe HTML/SSML/bracket sanitizer with `&lt;emotion&gt;` neutralization and math/code preservation
- Indic text normalizer (Indian 2-2-3 numbers, INR, dates, OTPs, URLs, danda)
- Unicode scalar chunker (`440` pro / `2450` flash) with emotion stack and tag-safe splitting
- Persistent `http.client` pooling, `/text-to-speech/stream` endpoint mode (`SpeakOptions(mode="stream")`), AIMD concurrency limiter, cooldown outside the permit slot, RFC 9110 `Retry-After`, and 3-state circuit breaker
- Ungated K-weighted LUFS estimate, Hann crossfade stitching, `compute_wer_cer`, and `check_duration_anomaly` (full BS.1770-4 gated LUFS, 4x true-peak `dBTP`, edge-silence trim, zero-crossing alignment, and TPDF dithering live in the Rust crate)

## Quickstart

Install locally (or copy `bulbul_safe.py` into your project):

```bash
pip install ./sdk/python
```

```python
import asyncio
from bulbul_safe import BulbulSafeClient, SpeakOptions, compute_wer_cer, list_voices

async def main():
    print("Gujarati voices:", len(list_voices(language="gu-IN")))

    client = BulbulSafeClient()  # Reads SARVAM_API_KEY
    res = await client.speak(
        "<b>Note:</b> Dr. Rao paid ₹1,25,000 on 14/08/2026. [YAWN] Water boils at 100&deg;C.",
        SpeakOptions(language_code="as-IN", loudness=2.2, use_crossfade=True, target_lufs=-16.0),
    )
    with open("out.wav", "wb") as f:
        f.write(res.audio)

    sres = await client.speak(
        "Hello from bulbul-safe.",
        SpeakOptions(mode="stream", language_code="en-IN", output_audio_codec="mp3"),
    )
    print("stream bytes:", len(sres.audio))

    metrics = compute_wer_cer("water boils at 100 degrees C", "water boils at 100 degrees C")
    print(f"WER={metrics.wer:.2f} CER={metrics.cer:.2f} reqs={res.request_ids}")

asyncio.run(main())
```

## Tests

```bash
python -m unittest discover -s sdk/python -v
```
