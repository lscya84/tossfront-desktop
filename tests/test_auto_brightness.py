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

    def test_select_only_listed_sensor_and_persist_off(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(hub_ui, "config_directory", return_value=Path(folder)), patch.object(hub_ui, "auto_state", {"sensors": [{"id": "sensor.study"}]}):
            file = Path(folder) / "auto-brightness.json"
            self.assertFalse(hub_ui.auto_select("light.study"))
            self.assertFalse(file.exists())
            self.assertTrue(hub_ui.auto_select("sensor.study"))
            self.assertEqual(json.loads(file.read_text()), {"entity": "sensor.study"})
            self.assertTrue(hub_ui.auto_select(""))
            self.assertEqual(json.loads(file.read_text()), {"entity": ""})
