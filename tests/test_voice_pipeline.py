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
