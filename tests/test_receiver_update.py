import time
import unittest
from unittest.mock import patch

import hub_ui


class ReceiverUpdateTest(unittest.TestCase):
    def setUp(self):
        state = patch.object(hub_ui, "updater", {
            "current": "0.3.0", "latest": "0.4.0", "status": "available",
        })
        state.start()
        self.addCleanup(state.stop)

    def test_one_button_checks_then_installs_only_when_available(self):
        for available in (True, False):
            hub_ui.updater["status"] = "checking"
            reply = {"event": "update", "current": "0.3.0",
                     "latest": "0.4.0" if available else None, "available": available}
            with patch.object(hub_ui, "request", side_effect=[reply, {"event": "updating"}] if available else [reply]) as request:
                hub_ui.check_update(install=True)
                self.assertEqual(request.call_count, 2 if available else 1)
                self.assertEqual(hub_ui.updater["status"], "installing" if available else "current")

    def test_install_dispatches_once(self):
        with patch.object(hub_ui, "request", return_value={"event": "updating"}) as request:
            self.assertTrue(hub_ui.start_update_install())
            self.assertFalse(hub_ui.start_update_install())
            request.assert_called_once_with({"op": "update_apply"}, ("updating", "update_failed"), timeout=135)
        self.assertEqual(hub_ui.updater["status"], "installing")

    def test_does_not_install_when_current(self):
        hub_ui.updater.update(latest=None, status="current")
        with patch.object(hub_ui, "request") as request:
            self.assertFalse(hub_ui.start_update_install())
            request.assert_not_called()

    def test_transport_failure_allows_retry(self):
        with patch.object(hub_ui, "request", side_effect=OSError):
            with self.assertRaises(OSError):
                hub_ui.start_update_install()
        self.assertEqual(hub_ui.updater["status"], "install_error")

    def test_install_timeout_allows_retry(self):
        hub_ui.updater.update(status="installing", deadline=time.monotonic() - 1)
        hub_ui.expire_update_install()
        self.assertEqual(hub_ui.updater["status"], "install_error")
