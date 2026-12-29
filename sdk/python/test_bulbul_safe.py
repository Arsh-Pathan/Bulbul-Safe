import asyncio
import base64
import io
import json
import math
import pathlib
import struct
import threading
import unittest
import wave
from http.server import BaseHTTPRequestHandler, HTTPServer

import bulbul_safe as bs

FIXTURE_PATH = pathlib.Path(__file__).resolve().parents[2] / "fixtures" / "parity.json"


def make_wav(samples, sr=22050):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(struct.pack(f"<{len(samples)}h", *samples))
    return buf.getvalue()


class TestBulbulSafeParity(unittest.TestCase):
    def test_catalog_has_224_speakers_and_language_filters(self):
        self.assertEqual(len(bs.PRO_SPEAKERS), 224)
        self.assertEqual(len(bs.list_voices(language="gu_IN")), 3)
        self.assertEqual(len(bs.list_voices(language="Gujarati")), 3)
        self.assertEqual(bs.parse_speaker("kangkana_as_conversational").routed_via, "bn-IN")

    def test_shared_parity_fixture(self):
        data = json.loads(FIXTURE_PATH.read_text(encoding="utf-8"))
        for case in data["sanitize_cases"]:
            out = bs.sanitize_for_bulbul(case["input"], language_code=case.get("lang"))
            for needle in case["must_contain"]:
                self.assertIn(needle, out.text, case["id"])
            for bad in case["must_not_contain"]:
                self.assertNotIn(bad, out.text, case["id"])

        for case in data["chunk_cases"]:
            chunks = bs.chunk_text(case["text"], max_chars=case["max_chars"], carry_emotion=True)
            self.assertGreaterEqual(len(chunks), case["min_chunks"], case["id"])
            if "max_chunks" in case:
                self.assertLessEqual(len(chunks), case["max_chunks"], case["id"])
            for ch in chunks:
                self.assertLessEqual(ch.chars, case["max_chars"], case["id"])

        for case in data["wer_cases"]:
            m = bs.compute_wer_cer(case["reference"], case["hypothesis"])
            self.assertEqual(m.wer, case["expected_wer"])
            self.assertEqual(m.cer, case["expected_cer"])

        for case in data["refine_cases"]:
            viols = [
                v.rule_id
                for v in bs.verify_refinement(
                    case["original"],
                    case["candidate"],
                    mode=case["mode"],
                    strict_numbers=True,
                )
            ]
            self.assertEqual(viols, case["expected_violations"], case["id"])

        for case in data["repetition_cases"]:
            flags = bs.detect_repetition_loops(case["reference"], case["hypothesis"])
            self.assertEqual(flags, case["expected_flags"], case["id"])

    def test_duration_anomaly_and_dsp_stitching(self):
        runaway = bs.check_duration_anomaly("Water boils at 100 C.", 13790.0)
        self.assertTrue(runaway.flagged)
        self.assertEqual(runaway.status, "runaway_duration")

        a = make_wav([int(14000 * math.sin(2 * math.pi * 440 * i / 22050)) for i in range(4410)])
        b = make_wav([int(-14000 * math.sin(2 * math.pi * 440 * i / 22050)) for i in range(4410)])
        stitched = bs.stitch_wav_buffers([a, b], pause_sec=0.0, crossfade=True)
        rep = bs.inspect_wav_clipping(stitched)
        self.assertEqual(rep.clipped_samples, 0)
        self.assertLess(rep.lufs, 0.0)

    def test_nan_rejected_and_nested_chunker_bounds(self):
        client = bs.BulbulSafeClient("mock")
        with self.assertRaises(ValueError):
            client.prepare_request("hi", bs.SpeakOptions(loudness=float("nan")))
        with self.assertRaises(ValueError):
            client.prepare_request("hi", bs.SpeakOptions(pace=float("nan")))

        nested = "<confused><whisper><angry>Start here. " + ("word " * 15)
        for ch in bs.chunk_text(nested, max_chars=60, carry_emotion=True):
            self.assertLessEqual(ch.chars, 60, ch.text)

        embedded = ("a" * 35) + "<whisper>hello</whisper>"
        for ch in bs.chunk_text(embedded, max_chars=65, carry_emotion=True):
            self.assertEqual(ch.text.count("<"), ch.text.count(">"), ch.text)

        sound = ("x" * 45) + "[LAUGH]end"
        for ch in bs.chunk_text(sound, max_chars=60, carry_emotion=True):
            self.assertEqual(ch.text.count("["), ch.text.count("]"), ch.text)

    def test_retry_after_parsing(self):
        self.assertEqual(bs.parse_retry_after("2"), 2.0)
        self.assertEqual(bs.parse_retry_after("0.5"), 0.5)
        self.assertIsNotNone(bs.parse_retry_after("Fri, 26 Dec 2026 00:00:00 GMT"))
        self.assertIsNone(bs.parse_retry_after("invalid"))

    def test_audit_regressions(self):
        # Escaped alias/whitespace injection must never become live directive
        esc = bs.sanitize_for_bulbul("&lt;angry &gt;hi&lt;/angry &gt; &lt;furious&gt;yo&lt;/furious&gt; &lt;giggle&gt;ha &#60angry&#62ok")
        self.assertNotIn("<angry>", esc.text)
        self.assertNotIn("[LAUGH]", esc.text)

        # Boolean HTML attr + unclosed script + math with '='
        self.assertNotIn("<input", bs.sanitize_for_bulbul("<input disabled>hi").text)
        self.assertNotIn("var x=1", bs.sanitize_for_bulbul("<script>var x=1;").text)
        self.assertIn("x<b and y=1>", bs.sanitize_for_bulbul("if x<b and y=1> ok").text)

        # Currency huge digit count & RS232 & invalid dates & URL trailing dot
        huge_curr = bs.normalize_indic_text("₹" + ("1" * 4301))
        self.assertIn("rupees", huge_curr[0])
        self.assertIn("RS232", bs.normalize_indic_text("RS232 port")[0])
        self.assertIn("₹100.505", bs.normalize_indic_text("₹100.505")[0])
        self.assertIn("31/02/2026", bs.normalize_indic_text("31/02/2026")[0])
        self.assertIn("sarvam dot ai. Now?", bs.normalize_indic_text("Visit https://sarvam.ai. Now?")[0])
        self.assertIn(
            "upi dot example dot com. OTP is 4 8 2 9 1 0.",
            bs.normalize_indic_text("via https://upi.example.com/tx?id=99. OTP is 482910.")[0],
        )
        abbrev = bs.sanitize_for_bulbul("Dr. Mehta 112 mg/dl")
        abbrev_ev = next(e for e in abbrev.events if e.rule_id == "expand_abbreviation")
        self.assertEqual(abbrev_ev.count, 2)
        self.assertEqual(
            bs.sanitize_for_bulbul("Water boils at 100&deg;C.").text,
            "Water boils at 100 degrees Celsius.",
        )
        url_amp = bs.sanitize_for_bulbul("Check https://example.com/pay?a=1&amp;b=2. Also [NCERT] &amp; [UPI] stay.")
        self.assertIn("example dot com.", url_amp.text)
        self.assertNotIn("b=2", url_amp.text)
        self.assertIn("[NCERT] and [UPI]", url_amp.text)

    def test_verify_refinement_guardrails(self):
        orig = "The trans-\nformation cost Rs. 1 , 25 , 000.00 on 14/08/2026 near St. Xavier's."
        cand = "The transformation cost Rs. 125000 on 14/08/2026 near Saint Xavier's."
        self.assertEqual(bs.verify_refinement(orig, cand, mode="spoken"), [])

        bad = bs.verify_refinement("OTP is 482910.", "Sure, here is the text: <angry>OTP is 482911.</angry>")
        ids = {v.rule_id for v in bad}
        self.assertIn("conversational_preamble", ids)
        self.assertIn("injected_control_tag", ids)
        self.assertIn("number_missing_or_altered", ids)
        self.assertIn("number_hallucinated", ids)

        trunc = bs.verify_refinement("यह अध्याय 2026 की परीक्षा के लिए बहुत महत्वपूर्ण है और इसमें 12 प्रश्न हैं।", "यह अध्याय 2026 की।")
        self.assertTrue(any(v.rule_id == "length_ratio_out_of_bounds" for v in trunc))

        # List numbers must NOT merge into 100200, and minus signs must be preserved
        merged = bs.verify_refinement("Paid 100, 200.", "Paid 100200.")
        self.assertTrue(any(v.rule_id == "number_missing_or_altered" for v in merged), merged)
        sign_flip = bs.verify_refinement("Temp is -5°C.", "Temp is 5°C.")
        self.assertTrue(any(v.rule_id == "number_missing_or_altered" for v in sign_flip), sign_flip)

        # Streaming WAV with data_len == 0 placeholder must preserve PCM samples
        raw_samples = struct.pack("<100h", *([10000] * 100))
        sr, ch, bps = 22050, 1, 16
        stream_wav = (
            b"RIFF" + struct.pack("<I", 36) + b"WAVEfmt "
            + struct.pack("<IHHIIHH", 16, 1, ch, sr, sr * ch * 2, ch * 2, bps)
            + b"data" + struct.pack("<I", 0) + raw_samples
        )
        srep = bs.inspect_wav_clipping(stream_wav)
        self.assertGreater(srep.peak, 0.2)

        # Client context manager / close works cleanly
        with bs.BulbulSafeClient("mock") as tmp_client:
            self.assertIsNotNone(tmp_client)

        # Oversized unknown angle token + Indic grapheme safety + empty close tag
        huge_tok = "<" + ("a" * 600) + ">"
        for ch in bs.chunk_text(huge_tok, max_chars=440, carry_emotion=True):
            self.assertLessEqual(ch.chars, 440)
        for ch in bs.chunk_text("क" + ("की" * 40), max_chars=60, carry_emotion=False)[1:]:
            self.assertFalse(ch.text.startswith("\u0940"))
        for ch in bs.chunk_text("<whisper>" + ("word " * 30) + "\n</whisper> Normal.", max_chars=100, carry_emotion=True):
            self.assertNotIn("<whisper> </whisper>", ch.text)

        # Non-finite DSP args + low sr LUFS
        wav = make_wav([2000, -2000] * 100, sr=22050)
        with self.assertRaises(ValueError):
            bs.apply_headroom_ceiling(wav, target_lufs=float("nan"))
        with self.assertRaises(ValueError):
            bs.apply_headroom_ceiling(wav, ceiling_dbfs=float("-inf"))
        self.assertLessEqual(bs._estimate_lufs([0.5, -0.5] * 200, 1000, 1), 0.0)
        self.assertGreaterEqual(bs._estimate_lufs([1e-5, -1e-5] * 50, 22050, 1), -70.0)

        # Half-open multi-chunk recovery must not livelock
        wav_b64 = base64.b64encode(make_wav([1000] * 800)).decode("ascii")

        class OkHandler(BaseHTTPRequestHandler):
            def log_message(self, fmt, *args):
                return

            def do_POST(self):
                _ = self.rfile.read(int(self.headers.get("Content-Length", "0")))
                body = json.dumps({"request_id": "ho_ok", "audios": [wav_b64], "warnings": []}).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        server = HTTPServer(("127.0.0.1", 0), OkHandler)
        t = threading.Thread(target=server.serve_forever, daemon=True)
        t.start()
        try:
            async def _ho():
                c = bs.BulbulSafeClient("mock", base_url=f"http://127.0.0.1:{server.server_address[1]}", max_retries=0)
                c._circuit_state = "half_open"
                c._half_open_in_flight = False
                c._half_open_ok = 0
                txt = ("One sentence here. " * 25) + "Another sentence there."
                res = await c.speak(txt, bs.SpeakOptions(max_chars=120))
                self.assertEqual(c._circuit_state, "closed")
                self.assertGreaterEqual(len(res.request_ids), 2)

            asyncio.run(_ho())
        finally:
            server.shutdown()
            server.server_close()

    def test_mock_http_retry_stream_and_circuit_breaker(self):
        wav_b64 = base64.b64encode(make_wav([1000] * 1000)).decode("ascii")
        state = {"rest_calls": 0, "stream_hits": 0, "fail_all": False}

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, fmt, *args):
                return

            def do_POST(self):
                length = int(self.headers.get("Content-Length", "0"))
                _ = self.rfile.read(length)
                if self.path.endswith("/text-to-speech/stream"):
                    state["stream_hits"] += 1
                    self.send_response(200)
                    self.send_header("x-request-id", "py_stream_1")
                    self.send_header("Content-Length", "4")
                    self.end_headers()
                    self.wfile.write(b"\x01\x02\x03\x04")
                    return
                state["rest_calls"] += 1
                if state["fail_all"]:
                    self.send_response(503)
                    self.send_header("Content-Length", "4")
                    self.end_headers()
                    self.wfile.write(b"down")
                    return
                if state["rest_calls"] == 1:
                    self.send_response(429)
                    self.send_header("Retry-After", "0")
                    self.send_header("Content-Length", "7")
                    self.end_headers()
                    self.wfile.write(b"limited")
                    return
                body = json.dumps({"request_id": "py_ok_1", "audios": [wav_b64], "warnings": []}).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        server = HTTPServer(("127.0.0.1", 0), Handler)
        port = server.server_address[1]
        t = threading.Thread(target=server.serve_forever, daemon=True)
        t.start()
        try:
            async def _run():
                client = bs.BulbulSafeClient("mock", base_url=f"http://127.0.0.1:{port}", max_retries=2, circuit_window=8, circuit_cooldown_sec=5.0)
                res = await client.speak("Hello world.", bs.SpeakOptions(mode="rest"))
                self.assertEqual(res.retries, 1)
                self.assertEqual(res.request_ids, ["py_ok_1"])

                sres = await client.speak("Short stream.", bs.SpeakOptions(mode="stream", output_audio_codec="mp3"))
                self.assertEqual(sres.audio, b"\x01\x02\x03\x04")
                self.assertEqual(state["stream_hits"], 1)

                state["fail_all"] = True
                client2 = bs.BulbulSafeClient("mock", base_url=f"http://127.0.0.1:{port}", max_retries=0, circuit_window=8, circuit_cooldown_sec=5.0)
                for _ in range(4):
                    with self.assertRaises(bs.BulbulAPIError):
                        await client2.speak("fail", bs.SpeakOptions())
                with self.assertRaises(bs.CircuitOpenError):
                    await client2.speak("blocked", bs.SpeakOptions())

            asyncio.run(_run())
        finally:
            server.shutdown()
            server.server_close()

    def test_day5_qa_parity_guards(self):
        # enable_preprocessing forwarded only when explicitly set
        c = bs.BulbulSafeClient("mock")
        p1, _ = c.prepare_request("hi", bs.SpeakOptions(enable_preprocessing=True))
        self.assertIs(p1.get("enable_preprocessing"), True)
        p2, _ = c.prepare_request("hi", bs.SpeakOptions())
        self.assertNotIn("enable_preprocessing", p2)

        # Inline backtick tags neutralized, HTML5 data-*/aria-* stripped
        bt = bs.sanitize_for_bulbul("Use `<angry>` or `[LAUGH]` or `(whispering)`.")
        self.assertNotIn("<angry>", bt.text)
        self.assertNotIn("[LAUGH]", bt.text)
        self.assertNotIn("<whisper>", bt.text)
        html5 = bs.sanitize_for_bulbul("<div data-foo><span aria-hidden>Hi</span></div>")
        self.assertNotIn("<div", html5.text)
        self.assertNotIn("<span", html5.text)
        self.assertIn("Hi", html5.text)

        # Soft-wrapped single newlines stay in one chunk; initials preserved
        wrapped = bs.chunk_text("Line one\nof the same paragraph.\nLine three.", max_chars=440)
        self.assertEqual(len(wrapped), 1)
        initials = bs.chunk_text("Dr. A. P. J. Abdul Kalam inspired millions. Next.", max_chars=440)
        self.assertEqual(len(initials), 1)

        # Repetition loop detection matches Rust eval.rs
        loops = bs.detect_repetition_loops(
            "train number 12951 rajdhani express is arriving on platform four",
            "train number 12951 rajdhani express is arriving on is arriving on is arriving on platform four",
        )
        self.assertIn('3-gram loop (3x): "is arriving on"', loops)
        self.assertIn("word inflation (16 hyp vs 10 ref)", loops)

        # target_lufs validated before making API calls
        async def _bad_lufs():
            with self.assertRaises(ValueError):
                await c.speak("hello", bs.SpeakOptions(target_lufs=float("nan")))

        asyncio.run(_bad_lufs())

    def test_upgraded_indian_domain_parity(self):
        upi = bs.sanitize_for_bulbul(
            "<b>SBI Credit:</b> IFSC: SBIN0001234. POS port RS232 ok.",
            language_code="en-IN",
        )
        self.assertIn("IFSC S B I N 0 0 0 1 2 3 4", upi.text)
        self.assertIn("RS232", upi.text)

        hi = bs.sanitize_for_bulbul(
            "<b>UPI अलर्ट:</b> ₹18,500 और 5% कैशबैक। [YAWN]",
            language_code="hi-IN",
        )
        self.assertIn("18,500 रुपये", hi.text)
        self.assertIn("5 प्रतिशत", hi.text)
        self.assertNotIn("[YAWN]", hi.text)

        ta = bs.sanitize_for_bulbul(
            "<b>மெட்ரோ:</b> வெப்பநிலை 35°C, விலை ₹1,200. [YAWN]",
            language_code="ta-IN",
        )
        self.assertIn("35°C", ta.text)
        self.assertIn("₹1,200", ta.text)
        self.assertNotIn("<b>", ta.text)
        self.assertNotIn("[YAWN]", ta.text)
        self.assertNotIn("rupees", ta.text)
        self.assertNotIn("Celsius", ta.text)

        tbl = bs.sanitize_for_bulbul(
            "| Status | Action |\n| --- | --- |\n| 429 | Retry |\nNever read `<shout>`.",
            language_code="en-IN",
        )
        self.assertIn("429, Retry", tbl.text)
        self.assertNotIn("<shout>", tbl.text)

        c = bs.BulbulSafeClient("mock")
        payload, guards = c.prepare_request(
            "নমস্কাৰ!",
            bs.SpeakOptions(language_code="as-IN", loudness=2.5, output_audio_codec="opus", speech_sample_rate=22050),
        )
        self.assertEqual(payload["language_code"], "bn-IN")
        self.assertEqual(payload["loudness"], 1.5)
        self.assertEqual(payload["speech_sample_rate"], 24000)
        self.assertTrue(len(guards) >= 3)


if __name__ == "__main__":
    unittest.main()
