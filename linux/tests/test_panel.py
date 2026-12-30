"""Opt-in geometry check for a disposable desktop with a private session bus."""
import os
import tempfile
import unittest
from unittest.mock import patch


@unittest.skipUnless(os.environ.get("LUNOKRAY_TEST_DESKTOP") == "1",
                     "Requires an isolated X11 or layer-shell session")
class PanelGeometryTests(unittest.TestCase):
    def test_clock_media_popups_and_layout(self):
        from panel.application import Controller, GLib, Gtk
        from panel.devices import Devices, Player

        def settle(ms=160):
            loop = GLib.MainLoop()
            GLib.timeout_add(ms, loop.quit)
            loop.run()

        with tempfile.TemporaryDirectory() as config, \
                patch.dict(os.environ, {"XDG_CONFIG_HOME": config}), \
                patch.object(Devices, "start"):
            app = Controller(Gtk.Application())
            try:
                settle(350)
                self.assertTrue(app.bars)
                bar = app.bars[0]
                self.assertGreaterEqual(bar.geometry.width, 1024)
                self.assertEqual(len(bar.shapes), 4)
                for first, second in zip(bar.shapes, bar.shapes[1:]):
                    self.assertLessEqual(first[0] + first[2] + app.view["gap"], second[0])

                def position():
                    return bar.offset, tuple(bar.get_size()), tuple(bar.shapes)

                start = position()
                for anchor, page in [(bar.launcher, "launcher"), (bar.time_btn, "calendar"),
                                     (bar.network, "system"), (bar.sound, "sound"),
                                     (bar.media_button, "media")]:
                    bar.open(anchor, page)
                    settle(220)
                    self.assertTrue(bar.popup.get_visible(), page)
                    self.assertEqual(start, position(), page)
                    bar.close_popup()
                    settle()
                    self.assertIsNone(bar.popup)
                    self.assertEqual(start, position(), page)

                # Keep the one-second timer from racing synthetic clock ticks.
                GLib.source_remove(app.tick_source)
                app.tick_source = 0
                app.devices._recent = ["demo"]
                sizes = set()
                for stamp, title, artist in [
                        ("11:11:11", "One", "Artist"),
                        ("20:04:36", "夜的钢琴曲" * 10, ""),
                        ("19:53:55", "Название " * 7, "Музыкант " * 6)]:
                    app.devices._now["demo"] = Player("demo", "Lunokray", title, artist,
                                                      playing=True)
                    bar.refresh_controls()
                    bar.time_text.set_text(stamp)
                    settle()
                    sizes.add(position())
                self.assertEqual(len(sizes), 1)
                before = bar.depth
                app.preview(dict(app.p, height=app.p["height"] + 12))
                settle(320)
                self.assertEqual(app.bars[0].depth, before + 12)
                app.preview(None)
                settle(320)
                self.assertEqual(app.bars[0].depth, before)
            finally:
                app.stop()
                settle()
            self.assertFalse(app.bars)


if __name__ == "__main__":
    unittest.main()
