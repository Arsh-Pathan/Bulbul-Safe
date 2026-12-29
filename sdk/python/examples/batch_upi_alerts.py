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
    ("UPI & IFSC Credit", "en-IN", "<b>SBI Credit:</b> Dr. Deshmukh received ₹1,25,000.50 on 14/08/2026 (IFSC: SBIN0001234) via https://upi.sbi.co.in/tx?id=99."),
    ("Hindi UPI Cashback", "hi-IN", "<b>UPI अलर्ट:</b> ₹18,500 का भुगतान सफल हुआ और 5% कैशबैक मिला। [YAWN] सहायता: https://npci.org.in/help"),
    ("Tamil Metro Pass", "ta-IN", "<b>மெட்ரோ அறிவிப்பு:</b> வெப்பநிலை 35°C, மாதாந்திர பாஸ் விலை ₹1,200. [YAWN]"),
    ("Assamese Ferry Alert", "as-IN", "নমস্কাৰ! গুৱাহাটীৰ ব্ৰহ্মপুত্ৰ ঘাটত ফেৰী সেৱা পুৱা ৭ বজাৰ পৰা নিয়মীয়াকৈ চলিব।"),
]


async def main() -> None:
    live = "--live" in sys.argv
    print("bulbul-safe (Python stdlib) · UPI & Regional Alert Batch\n")

    first_raw = ""
    for idx, (label, lang, raw) in enumerate(ALERTS, 1):
        out = sanitize_for_bulbul(raw, language_code=lang)
        if idx == 1:
            first_raw = raw
        print(f"[{idx}] {label} ({lang})")
        print(f"  RAW:   {raw}")
        print(f"  SAFE:  {out.text}")
        if out.repairs:
            print(f"  RULES: {', '.join(out.repairs)}")
        print()

    mock = BulbulSafeClient("offline-dry-run")
    payload, guards = mock.prepare_request(
        ALERTS[3][2],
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
                first_raw,
                SpeakOptions(language_code="en-IN", speaker="shubh_en_numbers", target_lufs=-16.0, use_crossfade=True),
            )
            out_path = Path("py_upi_alert.wav")
            out_path.write_bytes(res.audio)
            print(f"\nSynthesized {out_path} ({len(res.audio)} bytes, req_ids={res.request_ids})")
    else:
        print("\nTip: pass --live (with SARVAM_API_KEY set) to synthesize alert #1.")


if __name__ == "__main__":
    asyncio.run(main())
