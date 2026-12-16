import json
import unittest
from unittest.mock import Mock

from hub_ui import run_voice_pipeline


class VoicePipelineTest(unittest.TestCase):
    def test_upload_and_reply(self):
        ws = Mock()
        def event(kind, data=None):
            return {"type": "event", "event": {"type": kind, "data": data}}
        ws.recv.side_effect = map(json.dumps, [
            {"type": "auth_required"}, {"type": "auth_ok"}, {"type": "result", "success": True},
            event("run-start", {"runner_data": {"stt_binary_handler_id": 7}}),
            event("stt-end", {"stt_output": {"text": "질문"}}),
            event("intent-end", {"intent_output": {"conversation_id": "session",
                  "response": {"speech": {"plain": {"speech": "답변"}}}}}),
            event("tts-end", {"tts_output": {"url": "/api/tts_proxy/test.mp3"}}),
            event("run-end"),
        ])
        transport = Mock()
        transport.create_connection.return_value = ws
        request = {"type": "assist_pipeline/run", "pipeline": "shared"}
        result = run_voice_pipeline(transport, "https://ha.example", "fixture", request, b"\0\0")
        self.assertEqual(result, {"question": "질문", "answer": "답변",
                                  "conversation_id": "session", "audio_path": "/api/tts_proxy/test.mp3"})
        self.assertEqual([c.args[0] for c in ws.send_binary.call_args_list], [b"\7\0\0", b"\7"])
        self.assertEqual(json.loads(ws.send.call_args_list[1].args[0]), request)
        ws.close.assert_called_once()

    def test_rejected_pipeline_closes_connection(self):
        ws = Mock()
        ws.recv.side_effect = map(json.dumps, [
            {"type": "auth_required"}, {"type": "auth_ok"}, {"type": "result", "success": False}
        ])
        transport = Mock()
        transport.create_connection.return_value = ws
        with self.assertRaises(ValueError):
            run_voice_pipeline(transport, "https://ha.example", "fixture", {}, b"\0\0")
        ws.send_binary.assert_not_called()
        ws.close.assert_called_once()


class VoiceCaptureTest(unittest.TestCase):
    def test_short_question_stops_soon_after_speech(self):
        from io import BytesIO
        from hub_ui import capture_until_silence

        quiet = b"\0\0" * 960
        speech = b"\x96\x00" * 960
        source = BytesIO(quiet * 12 + speech * 25 + quiet * 100)
        result = capture_until_silence(source)
        self.assertEqual(len(result), 1920 * (7 + 25 + 33))

    def test_no_speech_and_six_second_cap(self):
        from io import BytesIO
        from hub_ui import capture_until_silence, NoVoiceDetected

        quiet = BytesIO(b"\0\0" * 960 * 300)
        with self.assertRaises(NoVoiceDetected):
            capture_until_silence(quiet, wait_frames=150)
        self.assertEqual(quiet.tell(), 150 * 1920)
        speech = BytesIO(b"\0\0" * 960 * 100 + b"\0\x10" * 960 * 310)
        self.assertEqual(len(capture_until_silence(speech)), 300 * 1920)

    def test_cancelled_capture_never_reads_audio(self):
        from io import BytesIO
        from threading import Event
        from hub_ui import capture_until_silence, VoiceCancelled

        source = BytesIO(b"\xff\x10" * 960)
        flag = Event()
        flag.set()
        with self.assertRaises(VoiceCancelled):
            capture_until_silence(source, cancelled=flag)
        self.assertEqual(source.tell(), 0)

    def test_microphone_meter_reflects_signal(self):
        from io import BytesIO
        from hub_ui import capture_until_silence

        meter = {"level": 0}
        loud = b"\0\x10" * 960
        capture_until_silence(BytesIO(b"\0\0" * 960 * 8 + loud * 8), max_frames=13, meter=meter)
        self.assertEqual(meter["level"], 100)


class VoiceRecognitionFailureTest(unittest.TestCase):
    def test_stt_error_is_distinct_from_transport_failure(self):
        from hub_ui import VoiceRecognitionFailed
        ws = Mock()
        ws.recv.side_effect = map(json.dumps, [
            {"type": "auth_required"}, {"type": "auth_ok"}, {"type": "result", "success": True},
            {"type": "event", "event": {"type": "error", "data": {"code": "stt-stream-failed"}}},
        ])
        transport = Mock()
        transport.create_connection.return_value = ws
        with self.assertRaises(VoiceRecognitionFailed):
            run_voice_pipeline(transport, "https://ha.example", "fixture", {}, b"\0\0")
        ws.close.assert_called_once()

    def test_background_noise_stays_local_and_late_speech_is_captured(self):
        from io import BytesIO
        from hub_ui import NoVoiceDetected, capture_until_silence

        noise = b"\xfa\0" * 960
        speech = b"\0\x08" * 960
        with self.assertRaises(NoVoiceDetected):
            capture_until_silence(BytesIO(noise * 30), wait_frames=30)
        result = capture_until_silence(BytesIO(noise * 350 + speech * 20 + noise * 60))
        self.assertLess(len(result) // 1920, 70)


class SileroEndpointTest(unittest.TestCase):
    def test_endpoint_depends_on_speech_probability_not_volume(self):
        from io import BytesIO
        from hub_ui import capture_until_silence, NoVoiceDetected

        loud_noise = b"\0\x40" * 1536
        with self.assertRaises(NoVoiceDetected):
            capture_until_silence(BytesIO(loud_noise * 40), chunk_size=3072,
                                  wait_frames=20, detector=lambda _: 0.02, frame_ms=32)
        samples = iter([0.02] * 8 + [0.9] * 5 + [0.02] * 30)
        out = capture_until_silence(BytesIO(loud_noise * 43), chunk_size=3072,
                                    detector=lambda _: next(samples), frame_ms=32)
        self.assertEqual(len(out) // 3072, 8 + 2 + 21)


class NoTranscriptTest(unittest.TestCase):
    def test_empty_whisper_transcript_is_not_provider_failure(self):
        from hub_ui import NoVoiceDetected
        ws = Mock()
        ws.recv.side_effect = map(json.dumps, [
            {"type": "auth_required"}, {"type": "auth_ok"},
            {"type": "event", "event": {"type": "error", "data": {"code": "stt-no-text-recognized"}}},
        ])
        transport = Mock()
        transport.create_connection.return_value = ws
        with self.assertRaises(NoVoiceDetected):
            run_voice_pipeline(transport, "https://ha.example", "fixture", {}, b"\0\0")
        ws.close.assert_called_once()
