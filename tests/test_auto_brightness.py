import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import hub_ui


class AutoBrightnessTest(unittest.TestCase):
    def test_lux_filter_excludes_millivolts_and_control_entities(self):
        def item(entity, unit):
            return {"entity_id": entity, "state": "42", "attributes": {"unit_of_measurement": unit}}
        rows = [item("sensor.study", "lx"), item("sensor.rain", "mV"),
                item("number.update_interval", "lx")]
        self.assertEqual([x["id"] for x in hub_ui.lux_sensors(rows)], ["sensor.study"])

    def test_target_is_bounded_and_keeps_panel_visible(self):
        self.assertEqual(hub_ui.brightness_target(0, 255), 46)
        self.assertEqual(hub_ui.brightness_target(500, 255), 204)
        self.assertLess(hub_ui.brightness_target(42, 255), 204)
        with self.assertRaises(ValueError):
            hub_ui.brightness_target(float("nan"), 255)

    def test_toggle_keeps_the_selected_sensor_and_manual_level(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)
            (path / "max_brightness").write_text("255")
            with patch.object(hub_ui, "config_directory", return_value=path), patch.object(hub_ui, "BACKLIGHT", path), patch.object(hub_ui, "auto_state", {"entity": "sensor.study", "enabled": True}):
                self.assertFalse(hub_ui.brightness_settings({"level": 20}))
                self.assertTrue(hub_ui.brightness_settings({"enabled": False}))
                self.assertEqual(json.loads((path / "auto-brightness.json").read_text()), {"entity": "sensor.study", "enabled": False})
                self.assertTrue(hub_ui.brightness_settings({"level": 50}))
                self.assertEqual(hub_ui.current_brightness(), 50)
                self.assertFalse(hub_ui.brightness_settings({"level": -1}))
                self.assertTrue(hub_ui.brightness_settings({"enabled": True}))
