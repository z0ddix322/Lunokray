"""KWin adapter tests. Real window actions require a disposable test session."""

import json
import os
import sys
import time
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from panel import kde


class BridgeTests(unittest.TestCase):
    def setUp(self):
        self.refresh = Mock()
        self.bridge = kde.KWin(self.refresh)
        self.bridge._owner = ":1.37"
        self.bridge._glib = Mock(Variant=lambda signature, args: args)
        self.bridge._glib.timeout_add_seconds.return_value = 81
        self.bridge.monitor_at = Mock(return_value="monitor")
        self.addCleanup(self.bridge.close)

    def call(self, member="NextAction", args=(), sender=":1.37"):
        reply = Mock()
        params = Mock()
        params.unpack.return_value = args
        self.bridge._method(None, sender, kde._PATH, kde._BRIDGE, member, params, reply)
        return reply

    def snapshot(self, *rows):
        return self.call("Windows", (json.dumps(rows),))

    def test_kde_6_only(self):
        with patch.dict(os.environ, {"XDG_CURRENT_DESKTOP": "GNOME"}, clear=True):
            self.assertIsNone(kde.KWin.try_start(self.refresh))
            os.environ["XDG_CURRENT_DESKTOP"] = "plasma:KDE"
            self.assertTrue(kde._desktop())
            os.environ["KDE_SESSION_VERSION"] = "5"
            self.assertFalse(kde._desktop())

    def test_windows_and_monitors(self):
        self.snapshot({"id": 2, "title": "Notes\n #1", "active": True, "canMinimize": True,
                       "desktop": "/usr/share/applications/org.kde.kate.desktop",
                       "resource": "kate", "instance": "kate", "x": -800, "y": 550},
                      {"id": 3, "resource": "Lunokray"})
        self.refresh.assert_called_once_with()
        window, = self.bridge.windows()
        self.assertEqual(window.classes, ["org.kde.kate", "kate"])
        self.assertEqual(window.icon(24, 2), "org.kde.kate")
        self.assertEqual(window.title, "Notes #1")
        self.assertTrue(window.active and window.can_minimize)
        self.assertFalse(window.tiled or window.can_maximize)
        self.assertEqual(window.monitors, ["monitor"])
        self.bridge.monitor_at.assert_called_once_with(-800, 550)

    def test_untrusted_callers_and_invalid_data(self):
        self.snapshot({"id": 4})
        for payload in ("{}", "null", "[{}]", '[{"id":true}]', '[{"id":1},{"id":1}]'):
            self.call("Windows", (payload,)).return_dbus_error.assert_called_once()
        self.call("Windows", ("[]",), ":1.9").return_dbus_error.assert_called_once()
        self.call(sender=":1.9").return_dbus_error.assert_called_once()
        self.assertEqual(self.bridge.windows()[0].key, 4)
        self.assertIsNone(self.bridge._waiting)
        self.refresh.assert_called_once_with()

    def test_command_reply_and_renewal(self):
        self.snapshot({"id": 1})
        first = self.call()
        self.call().return_dbus_error.assert_called_once()
        window, = self.bridge.windows()
        window.act("minimize")
        window.act("unrecognized")
        first.return_value.assert_not_called()
        window.act("activate")
        first.return_value.assert_called_once_with(('[1, "activate"]',))
        self.bridge._glib.source_remove.assert_called_once_with(81)
        window.act("toggle")
        self.call().return_value.assert_called_once_with(('[1, "toggle"]',))
        pending = self.call()
        self.assertFalse(self.bridge._renew())
        pending.return_value.assert_called_once_with(("",))

    def test_stale_commands_and_shutdown(self):
        self.snapshot({"id": 1}, {"id": 2})
        self.bridge.send(1, "close")
        self.snapshot({"id": 2})
        with patch.object(kde.time, "monotonic", return_value=-2):
            self.bridge.send(2, "close")
        pending = self.call()
        pending.return_value.assert_not_called()
        self.bridge._bus = Mock()
        self.bridge._registered, self.bridge._watched = 9, 8
        self.bridge._claimed = self.bridge._loaded = True
        self.bridge._call = Mock(return_value=(True,))
        self.bridge.close()
        self.bridge.close()
        pending.return_value.assert_called_once_with(("stop",))
        self.bridge._glib.source_remove.assert_called_once_with(81)
        self.assertEqual(self.bridge.windows(), [])
        self.bridge._bus.signal_unsubscribe.assert_called_once_with(8)
        self.bridge._bus.unregister_object.assert_called_once_with(9)
        self.assertEqual([call.args[3] for call in self.bridge._call.call_args_list],
                         ["unloadScript", "ReleaseName"])


@unittest.skipUnless(os.environ.get("LUNOKRAY_TEST_KWIN") == "1",
                     "Requires a disposable KWin 6 Wayland session")
class RealKWinTests(unittest.TestCase):
    def test_window_lifecycle(self):
        import gi
        gi.require_version("Gtk", "3.0")
        from gi.repository import GLib, Gtk

        Gtk.init([])
        context = GLib.MainContext.default()
        events = []
        bridge = kde.KWin.try_start(lambda: events.append(1))
        self.assertIsNotNone(bridge)
        self.addCleanup(bridge.close)

        def wait(predicate, label):
            deadline = time.monotonic() + 2.5
            while time.monotonic() < deadline:
                while context.pending():
                    context.iteration(False)
                if predicate():
                    return
                time.sleep(0.01)
            self.fail(f"{label} timed out after {len(events)} updates")

        def loaded():
            return bridge._call(bridge._owner, "/Scripting", kde._SCRIPTING, "isScriptLoaded",
                                GLib.Variant("(s)", (kde._BRIDGE,)), "(b)")[0]

        self.assertTrue(loaded())
        title = f"Lunokray KWin test {os.getpid()}"
        fixture = Gtk.Window(title=title)
        self.addCleanup(fixture.destroy)
        fixture.set_default_size(360, 240)
        fixture.show_all()

        def window():
            return next((w for w in bridge.windows() if w.title.startswith(title)), None)

        wait(lambda: window() and window().active, "register active window")
        key = window().key
        self.assertTrue(window().monitors)
        self.assertTrue(window().can_minimize)
        self.assertTrue(window().can_maximize)
        for action, field, expected in (("toggle", "minimized", True),
                                        ("activate", "active", True),
                                        ("maximize", "maximized", True),
                                        ("maximize", "maximized", False),
                                        ("fullscreen", "fullscreen", True),
                                        ("fullscreen", "fullscreen", False)):
            window().act(action)
            wait(lambda: window() and getattr(window(), field) == expected, action)
            self.assertEqual(window().key, key)
        fixture.set_title(title + " (changed)")
        wait(lambda: window() and "(changed)" in window().title, "title change")
        window().act("close")
        wait(lambda: window() is None, "close window")
        bridge.close()
        wait(lambda: not loaded(), "script unload")


    @unittest.skipUnless(os.environ.get("LUNOKRAY_TEST_KWIN_WATCHDOG") == "1",
                         "Optional long-running crash recovery test")
    def test_idle_then_panel_crash(self):
        import subprocess
        from gi.repository import Gio, GLib

        child = """
import os
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk
from panel import kde

Gtk.init([])
bridge = kde.KWin.try_start(lambda: None)
loop = GLib.MainLoop()
GLib.timeout_add_seconds(1, loop.quit)
loop.run()
first = bridge._waiting
GLib.timeout_add_seconds(17, loop.quit)
loop.run()
renewed = first is not None and bridge._waiting not in (None, first)
os._exit(0 if renewed else 2)  # Simulate exit without close().
"""
        subprocess.run([sys.executable, "-B", "-c", child], check=True, timeout=27)

        def loaded():
            bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
            return bus.call_sync(kde._KWIN, "/Scripting", kde._SCRIPTING, "isScriptLoaded",
                                 GLib.Variant("(s)", (kde._BRIDGE,)), GLib.VariantType.new("(b)"),
                                 Gio.DBusCallFlags.NO_AUTO_START, 800, None).unpack()[0]

        self.assertTrue(loaded())
        time.sleep(37)
        self.assertFalse(loaded())


if __name__ == "__main__":
    unittest.main()
