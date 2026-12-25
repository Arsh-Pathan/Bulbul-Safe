# `bulbul-safe` Python Companion SDK (Zero Dependencies)

A drop-in, stdlib-only companion to the [`bulbul-safe`](../../README.md) Rust crate so Python developers can use the exact same `bulbul:v4-pro` reliability guards without installing extra packages.

## Quickstart

Copy `bulbul_safe.py` into your project and run:

```python
import asyncio
from bulbul_safe import BulbulSafeClient, SpeakOptions, list_voices

async def main():
    print("Gujarati voices:", len(list_voices(language="gu-IN")))
    client = BulbulSafeClient()  # Reads SARVAM_API_KEY from env
    res = await client.speak(
        "<b>Note:</b> [YAWN] (whispering) Water boils at 100°C.",
        SpeakOptions(language_code="as-IN", loudness=2.2),  # auto-routes as-IN -> bn-IN, clamps <= 1.5
    )
    with open("chapter.wav", "wb") as f:
        f.write(res.audio)
    print(res.chunks, res.request_ids, res.clipping)

asyncio.run(main())
```

## Run Tests

```bash
python -m unittest discover -s sdk/python -v
```
