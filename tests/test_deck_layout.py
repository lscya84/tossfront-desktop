import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import hub_ui


class DeckLayoutTest(unittest.TestCase):
    def test_layout_reads_new_dimensions_without_a_change_event(self):
        before = {"pages": [{"id": "deck", "columns": 4, "rows": 3, "keys": []}]}
        after = {"pages": [{"id": "deck", "columns": 2, "rows": 6, "keys": []}]}
        with patch.object(hub_ui, "request", side_effect=[{"layout": before}, {"layout": after}]):
            self.assertEqual(hub_ui.hub_layout(), before)
            self.assertEqual(hub_ui.hub_layout(), after)

    def test_empty_saved_layout_still_counts_as_configured(self):
        with tempfile.TemporaryDirectory() as folder, patch.dict(hub_ui.os.environ, {"TOSSFRONT_HUB_HOME": folder}):
            deck = Path(folder) / "deck"
            deck.mkdir()
            self.assertFalse(hub_ui.hub_layout_saved())
            (deck / "layout.json").write_text('{"pages":[{"keys":[]}]}', encoding="utf-8")
            self.assertTrue(hub_ui.hub_layout_saved())
