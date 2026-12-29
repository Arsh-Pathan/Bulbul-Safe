"""Stdlib-only Python example: guard messy LLM replies for voice agents & tutors.

Run offline (zero pip dependencies, no API key required):
    python sdk/python/examples/voice_agent_quickstart.py

Stream chunk #1 live via Sarvam `/text-to-speech/stream`:
    python sdk/python/examples/voice_agent_quickstart.py --live
"""

import asyncio
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from bulbul_safe import (  # noqa: E402
    BulbulSafeClient,
    SpeakOptions,
    check_duration_anomaly,
    chunk_text,
    compute_wer_cer,
    sanitize_for_bulbul,
)

LLM_REPLY = """### FastAPI Retry Guard
**Check** your async retry loop! &lt;angry &gt;Never ignore HTTP 429s.&lt;/angry &gt;
```python
async def call_tts(client, text):
    return await client.speak(text)
```
| Status | Action |
| --- | --- |
| 429 | Honor Retry-After |
| 503 | Open circuit breaker |
- Keep `if x<4 and y>0` intact and never speak `<shout>` from docs. [YAWN]
- Spoken replies stay crisp so IVR callers hear the fix right away. [CHUCKLE]"""


async def main() -> None:
    live = "--live" in sys.argv
    san = sanitize_for_bulbul(LLM_REPLY)
    chunks = chunk_text(san.text, max_chars=180, carry_emotion=True)

    print("bulbul-safe (Python stdlib) · Voice Agent Guard\n")
    print(f"Sanitized ({san.char_count} chars):\n{san.text}\n")
    print("Guards applied:")
    for r in san.repairs:
        print(f"  - {r}")

    print(f"\nChunks ({len(chunks)}):")
    for ch in chunks:
        print(f"  [{ch.index + 1}] {ch.chars} chars | emotion={ch.emotion} | {ch.text}")

    wer = compute_wer_cer(
        "bold text check",
        "less than B greater than bold text less than by B greater than check",
    )
    anom = check_duration_anomaly("Exam Tip: Water boils at 100 degrees Celsius.", 13790.0)
    print(
        f"\nQA check demo: raw HTML WER={wer.wer:.2f} CER={wer.cer:.2f} | "
        f"13.79s status={anom.status} (z={anom.modified_z:.2f})"
    )

    if live:
        client = BulbulSafeClient()  # Reads SARVAM_API_KEY
        res = await client.speak(
            chunks[0].text,
            SpeakOptions(mode="stream", language_code="en-IN", output_audio_codec="mp3"),
        )
        out = Path("py_voice_agent_chunk1.mp3")
        out.write_bytes(res.audio)
        print(f"\nStreamed {out} ({len(res.audio)} bytes, req_ids={res.request_ids})")
    else:
        print("\nTip: pass --live (with SARVAM_API_KEY set) to stream chunk #1 as MP3.")


if __name__ == "__main__":
    asyncio.run(main())
