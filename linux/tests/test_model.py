"""Independent of a graphical session, settings files and attached devices."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from panel.model import (BLOCKS, DEFAULTS, Preferences, clean, config_dir, insert_pin,
                         language, match_score, metrics, workarea)
from panel.i18n import translator


class PreferencesTests(unittest.TestCase):
    def test_roundtrip(self):
        with tempfile.TemporaryDirectory() as folder:
            p = Preferences(Path(folder) / "panel/settings.json")
            p.data.update({"notes": "Заметка 诗", "language": "zh", "pins": ["a.desktop"]})
            self.assertTrue(p.save())
            self.assertEqual(p.data, Preferences(p.path).data)
            self.assertEqual(0, p.path.stat().st_mode & 0o077)

    def test_corrupt_config_is_left_untouched(self):
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "settings.json"
            for value in (b"{", b"[]", b"\xff", b" " * 540_000):
                file.write_bytes(value)
                p = Preferences(file)
                self.assertTrue(p.broken)
                self.assertFalse(p.save())
                self.assertEqual(file.read_bytes(), value)

    def test_invalid_layout_and_materials(self):
        p = clean({"color": "white; *{}", "accent": "fff", "height": -22, "bottom": "97",
                   "icon": True, "order": [None, [], "clock", "clock", "apps", "music"],
                   "overrides": {"foo": {}, "clock": {"color": "#2080aa", "opacity": -1},
                                 "media": {"color": "red", "opacity": 50}}})
        self.assertEqual(p["color"], DEFAULTS["color"])
        self.assertEqual(p["accent"], DEFAULTS["accent"])
        self.assertEqual((p["height"], p["bottom"], p["icon"]), (34, 8, 30))
        self.assertEqual(p["order"], ["clock", "apps", "media", "system"])
        self.assertEqual(p["overrides"], {"clock": {"color": "#2080aa", "opacity": 12}})

    def test_bounded_unique_installed_ids(self):
        p = clean({"pins": ["../f.desktop", "/a.desktop", 17, "bad\n.desktop",
                            "demo.desktop", "demo.desktop", "file.mp4"],
                   "groups": {"2": [f"{i}.desktop" for i in range(50)]}})
        self.assertEqual(p["pins"], ["demo.desktop"])
        self.assertEqual(len(p["groups"]["2"]), 16)
        self.assertEqual(set(p["groups"]), set("123456789"))

    def test_defaults_are_independent(self):
        first = clean({})
        first["order"].pop()
        first["groups"]["1"].append("app.desktop")
        self.assertEqual(clean({})["order"], list(BLOCKS))
        self.assertEqual(clean({})["groups"]["1"], [])

    def test_config_uses_xdg(self):
        with patch.dict("os.environ", {"XDG_CONFIG_HOME": "/tmp/test-scope"}):
            self.assertEqual(config_dir(), Path("/tmp/test-scope/lunokray"))
        with patch.dict("os.environ", {"XDG_CONFIG_HOME": "wrong"}):
            self.assertEqual(config_dir(), Path.home() / ".config/lunokray")

    def test_automatic_language_and_override(self):
        for locale, expected, title in [("ru_RU.UTF-8", "ru", "Приложения"),
                                        ("zh-CN:en", "zh", "应用"),
                                        ("en_GB", "en", "Applications"),
                                        ("fr_FR", "en", "Applications")]:
            with patch.dict("os.environ", {"LANGUAGE": locale}):
                self.assertEqual(language(), expected)
                self.assertEqual(translator("auto")("Applications"), title)
                self.assertEqual(language("ru"), "ru")

    def test_search_ranking(self):
        self.assertEqual(match_score(["елка"], "Ёлка", ""), 0)
        self.assertEqual(match_score(["text"], "Text Editor", ""), 1)
        self.assertEqual(match_score(["text"], "Plain text", ""), 2)
        self.assertEqual(match_score(["text"], "Editor", "plain text"), 3)
        self.assertIsNone(match_score(["text", "browser"], "Editor", "plain text"))

    def test_pin_reorder_both_ways(self):
        pins = ["a", "b", "c"]
        self.assertEqual(insert_pin(pins, "b", "b"), pins)
        self.assertEqual(insert_pin(pins, "c", "a"), ["c", "a", "b"])
        self.assertEqual(insert_pin(pins, "a"), ["b", "c", "a"])
        self.assertEqual(insert_pin(pins, "d", "b"), ["a", "d", "b", "c"])
        self.assertEqual(pins, ["a", "b", "c"])

    def test_workarea_hidpi_and_nonbottom_monitors(self):
        region = workarea(1920, 0, 1920, 1080, 1080, 61, 2)
        self.assertEqual(region[3], 122)
        self.assertEqual(region[10:], [3840, 7679])
        self.assertEqual(workarea(0, 0, 1280, 720, 1800, 54), [0] * 12)
        self.assertEqual(workarea(0, 0, 1280, 720, 720, 0), [0] * 12)

    def test_height_and_icon_clamps(self):
        p = clean({"height": 84, "icon": 64})
        for width in range(360, 3441, 37):
            h, size, step = metrics(p, width)
            self.assertLessEqual(size + 10, h)
            self.assertGreaterEqual(step, size + 10)
        self.assertEqual(metrics(p, 1920)[0], 84)


if __name__ == "__main__":
    unittest.main()
