import io
import struct
import unittest
import wave

import bulbul_safe as bs


def _make_wav(samples, sr=22050):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(struct.pack(f"<{len(samples)}h", *samples))
    return buf.getvalue()


class TestBulbulSafePython(unittest.TestCase):
    def test_catalog_has_224_verified_speakers_and_12_languages(self):
        self.assertEqual(len(bs.PRO_SPEAKERS), 224)
        self.assertEqual(len(bs.SUPPORTED_LANGUAGES), 12)
        self.assertEqual(bs.recommended_reader("as-IN"), "kangkana_as_conversational")
        self.assertEqual(len(bs.list_voices(language="gu-IN")), 3)

    def test_sanitizer_strips_html_comments_gibberish_and_keeps_prose(self):
        inp = "<!DOCTYPE html><!-- secret --><b>Note:</b> [YAWN] (whispering) Water at 100&deg;C &amp; (soft) cloth | pipe."
        out = bs.sanitize_for_bulbul(inp)
        self.assertNotIn("DOCTYPE", out.text)
        self.assertNotIn("secret", out.text)
        self.assertNotIn("<b>", out.text)
        self.assertNotIn("[YAWN]", out.text)
        self.assertIn("<whisper>", out.text)
        self.assertIn("100 degrees Celsius", out.text)
        self.assertIn("(soft) cloth | pipe.", out.text)

    def test_chunker_respects_unicode_limit_and_carries_emotion(self):
        text = "<whisper>" + ("यह एक परीक्षण वाक्य है। " * 25)
        chunks = bs.chunk_text(text, max_chars=220)
        self.assertGreaterEqual(len(chunks), 3)
        for ch in chunks:
            self.assertLessEqual(len(ch.text), 220)
        self.assertTrue(chunks[1].text.startswith("<whisper>"))

    def test_prepare_request_guards(self):
        client = bs.BulbulSafeClient(api_key="test_key")
        opts = bs.SpeakOptions(
            mode="stream",
            language_code="as-IN",
            speaker=None,
            loudness=2.5,
            speech_sample_rate=48000,
            output_audio_codec="opus",
            dict_id="bad-id",
        )
        payload, guards = client.prepare_request("নমস্কাৰ", opts)
        self.assertEqual(payload["language_code"], "bn-IN")
        self.assertEqual(payload["speaker"], "kangkana_as_conversational")
        self.assertEqual(payload["speech_sample_rate"], 24000)
        self.assertAlmostEqual(float(payload["loudness"]), 1.5, places=4)
        self.assertNotIn("dict_id", payload)
        self.assertGreaterEqual(len(guards), 4)

    def test_wav_stitching_and_honest_clipping_telemetry(self):
        clipped = _make_wav([0, 15000, 32767, -32768, 32766, -12000])
        before = bs.inspect_wav_clipping(clipped)
        self.assertEqual(before.raw_clipped_samples, 3)
        scaled, applied = bs.apply_headroom_ceiling(clipped, -0.8)
        self.assertTrue(applied)
        after = bs.inspect_wav_clipping(scaled)
        self.assertLess(after.peak, 0.92)

        stitched = bs.stitch_wav_buffers([_make_wav([1000] * 22050), _make_wav([-1000] * 22050)], pause_sec=0.5)
        rep = bs.inspect_wav_clipping(stitched)
        self.assertAlmostEqual(rep.duration_sec, 2.5, delta=0.05)


if __name__ == "__main__":
    unittest.main()
