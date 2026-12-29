"""Stdlib-only Python example: Indian UPI, OTP & regional alert batcher.

Demonstrates currency/date/OTP normalization, RS232 & invalid-date protection,
and `as-IN -> bn-IN` / OPUS / stream pre-flight guards — with zero pip installs.

Run offline (no API key required):
    python sdk/python/examples/batch_upi_alerts.py

Synthesize alert #1 live via Sarvam `bulbul:v4-pro`:
    python sdk/python/examples/batch_upi_alerts.py --live
"""

import asyncio
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from bulbul_safe import BulbulSafeClient, SpeakOptions, sanitize_for_bulbul  # noqa: E402

ALERTS = [
    ("UPI Credit", "<b>Alert:</b> Dr. Rao sent ₹1,25,000.50 on 14/08/2026 via https://upi.example.com/tx?id=99."),
    ("OTP SMS", "Your OTP is 482910. Do NOT share it. [SIGH] Support: help@bank.in"),
    ("RS232 & Date", "Save 12.5% on Rs. 19,000! Invalid date 31/02/2026 and RS232 stay untouched."),
    ("Assamese", "সন্ধিয়া ব্ৰহ্মপুত্ৰৰ পাৰত ৰঙা বেলিটো লাহে লাহে ডুবিবলৈ ধৰে।"),
]


async def main() -> None:
    live = "--live" in sys.argv
    print("bulbul-safe (Python stdlib) · UPI & Regional Alert Batch\n")

    cleaned_first = ""
    for idx, (label, raw) in enumerate(ALERTS, 1):
        lang = "as-IN" if label == "Assamese" else "en-IN"
        out = sanitize_for_bulbul(raw, language_code=lang)
        if idx == 1:
            cleaned_first = raw
        print(f"[{idx}] {label}")
        print(f"  RAW:   {raw}")
        print(f"  SAFE:  {out.text}")
        if out.repairs:
            print(f"  RULES: {', '.join(out.repairs)}")
        print()

    mock = BulbulSafeClient("offline-dry-run")
    payload, guards = mock.prepare_request(
        ALERTS[3][1],
        SpeakOptions(language_code="as-IN", loudness=2.5, output_audio_codec="opus", speech_sample_rate=22050),
    )
    print("Pre-flight guard preview (Assamese + loudness=2.5 + OPUS 22050 Hz):")
    print(
        f"  -> lang={payload['language_code']} speaker={payload['speaker']} "
        f"sr={payload['speech_sample_rate']}Hz loudness={payload['loudness']}"
    )
    for g in guards:
        print(f"  guard: {g}")

    if live:
        with BulbulSafeClient() as client:
            res = await client.speak(
                cleaned_first,
                SpeakOptions(language_code="en-IN", target_lufs=-16.0, use_crossfade=True),
            )
            out_path = Path("py_upi_alert.wav")
            out_path.write_bytes(res.audio)
            print(f"\nSynthesized {out_path} ({len(res.audio)} bytes, req_ids={res.request_ids})")
    else:
        print("\nTip: pass --live (with SARVAM_API_KEY set) to synthesize alert #1.")


if __name__ == "__main__":
    asyncio.run(main())
