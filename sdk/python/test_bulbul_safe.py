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
            out = bs.sanitize_for_bulbul(case["input"])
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


if __name__ == "__main__":
    unittest.main()
