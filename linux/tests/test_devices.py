"""Desktop service tests. No active desktop or audio hardware is required."""

import json
import os
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from panel import devices


class AudioTests(unittest.TestCase):
    def test_pulse_channels_and_current_output(self):
        raw = json.dumps([
            {"index": 31, "name": "headset", "description": "USB", "volume": {}},
            {"index": 7, "name": "speakers", "description": "Динамики", "mute": True,
             "volume": {"left": {"value": 32768}, "right": {"value_percent": "42%"}}},
        ])
        result = devices._pulse(raw, "speakers")
        self.assertEqual(result.outputs, (devices.Output("31", "USB", False),
                                          devices.Output("7", "Динамики", True)))
        self.assertEqual(result.volume, 50)
        self.assertTrue(result.muted)
        self.assertIsNone(devices._pulse(raw, "unplugged").volume)

    def test_wireplumber_excludes_sources_and_video(self):
        status = """PipeWire
Audio
 ├─ Devices:
 │      67. Device
 ├─ Sinks:
 │  *   91. 扬声器 [vol: 0.50 MUTED]
 │      62. USB headset [vol: 0.70]
 ├─ Sources:
 │  *   94. Mic
Video
 ├─ Sinks:
 │      65. Camera
"""
        result = devices._wire(status, "Volume: 0.50 [MUTED]\n")
        self.assertEqual(result.outputs, (devices.Output("91", "扬声器", True),
                                          devices.Output("62", "USB headset", False)))
        self.assertEqual(result.volume, 50)
        self.assertTrue(result.muted)
        self.assertEqual(devices._wire(status, "Volume: 1.50").volume, 100)

    def test_missing_or_malformed_audio(self):
        for raw in ["", "[]", "false", "{}", "[null]", '[{"name":"a","index":"-h"}]']:
            self.assertIsNone(devices._pulse(raw, ""))
        self.assertIsNone(devices._wire("", "connection failed"))
        probe = devices._probe(["pactl", "wpctl"], "")
        self.assertEqual(next(probe)[0], "pactl")
        self.assertEqual(probe.send(None), ("wpctl", "status"))
        self.assertEqual(probe.send("Audio\n"), ("wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"))
        with self.assertRaises(StopIteration) as done:
            probe.send("Volume: 0.75")
        self.assertEqual(done.exception.value.volume, 75)

    def test_volume_bounds_and_output_checks(self):
        d = devices.Devices(lambda: None)
        d._audio = Mock()
        d._sound = devices._Sound("wpctl", 40, False, (devices.Output("19", "USB", True),))
        d.adjust_volume(-500)
        self.assertEqual(d.volume, 0)
        d.set_volume(505)
        self.assertEqual(d.volume, 100)
        d.toggle_mute()
        d.set_output("--help")
        d.set_output("19")
        self.assertEqual([call.args for call in d._audio.queue.call_args_list],
                         [("volume", "0%"), ("volume", "100%"), ("mute", "1"), ("output", "19")])
        self.assertEqual(devices._command("wpctl", "output", "19"), ("wpctl", "set-default", "19"))
        self.assertEqual(devices._command("pactl", "mute", "1"),
                         ("pactl", "set-sink-mute", "@DEFAULT_SINK@", "1"))

    def test_slider_writes_are_serialized_and_coalesced(self):
        glib, gio, token = Mock(), Mock(), Mock()
        token.is_cancelled.return_value = False
        glib.find_program_in_path.side_effect = lambda cmd: "/bin/pactl" if cmd == "pactl" else None
        gio.SubprocessFlags = SimpleNamespace(STDOUT_PIPE=1, STDERR_SILENCE=2)
        audio = devices._Audio(gio, glib, token, Mock())
        audio._backend = "pactl"
        launcher = audio._launcher
        process = launcher.spawnv.return_value
        process.communicate_utf8_finish.return_value = (True, "", "")
        for level in ("20%", "45%", "80%"):
            audio.queue("volume", level)
        self.assertEqual(launcher.spawnv.call_count, 1)
        done = process.communicate_utf8_async.call_args.args[-1]
        done(process, None)
        self.assertEqual(launcher.spawnv.call_count, 2)
        self.assertEqual(launcher.spawnv.call_args.args[0][-1], "80%")
        audio.stop()
        process.force_exit.assert_called_once()
        done(process, None)
        self.assertEqual(launcher.spawnv.call_count, 2)


class _Proxy:
    def __init__(self, **properties):
        self.data = properties
        self.call = Mock()

    def get_cached_property(self, key):
        return SimpleNamespace(unpack=lambda: self.data[key]) if key in self.data else None

    def get_name_owner(self):
        return ":1.19"


class DeviceTests(unittest.TestCase):
    def test_no_service_no_effect(self):
        d = devices.Devices(self.fail)
        d.refresh()
        d.set_volume(50)
        d.adjust_volume(5)
        d.toggle_mute()
        d.set_output("0")
        d.select_player("unknown")
        self.assertFalse(d.media("PlayPause"))
        self.assertEqual((d.volume, d.battery, d.network, d.player), (None, None, "unknown", None))
        self.assertFalse(d.outputs)
        d.stop()
        d.stop()

    def test_metadata_and_controls(self):
        player = devices._player("org.mpris.MediaPlayer2.firefox.instance1", "", {
            "PlaybackStatus": "Playing", "CanPause": False, "CanGoPrevious": True,
            "Metadata": {"xesam:title": "  A\n B   ", "xesam:artist": ["甲", "Б"], "xesam:album": 7}
        })
        self.assertEqual((player.name, player.title, player.artist, player.album), ("firefox", "A B", "甲, Б", ""))
        self.assertTrue(player.playing)
        self.assertFalse(player.can_play)
        self.assertTrue(player.can_previous)
        self.assertFalse(player.can_next)
        self.assertFalse(devices._player("vlc", "", {"CanControl": False, "CanPlay": True}).can_play)

    def test_selection_and_disappearance(self):
        d = devices.Devices(self.fail)
        first = "org.mpris.MediaPlayer2.first"
        last = "org.mpris.MediaPlayer2.last"
        d._now[first] = devices.Player(first, "Alpha", "Song", playing=True)
        d._now[last] = devices.Player(last, "Beta", "Video")
        d._recent = [last, first]
        self.assertEqual(d.player.id, first)
        d.select_player(last)
        self.assertEqual(d.player.id, last)
        d.select_player("unknown")
        self.assertEqual(d.player.id, last)
        self.assertFalse(d.media("Raise"))
        self.assertFalse(d.media("Next"))
        d._owner_changed(None, None, None, None, None, SimpleNamespace(unpack=lambda: (last, ":1.2", "")))
        self.assertIsNone(d.selected_id)
        self.assertEqual(d.player.id, first)

    def test_cover_path_is_local(self):
        self.assertEqual(devices._cover_path("file:///tmp/a%20%D0%B1.jpg"), "/tmp/a б.jpg")
        self.assertEqual(devices._cover_path("file://localhost/tmp/a.png"), "/tmp/a.png")
        self.assertEqual(devices._cover_path("/tmp/a #1.png"), "/tmp/a #1.png")
        for uri in ("https://example.org/a.jpg", "file://host/a", "file:///tmp/a%00.png",
                    "file:///tmp/%2e%2e/a", "//host/a", "/dev/zero", "file:relative",
                    "file:/tmp/%ff", "data:image/png;base64,abc", "/run/user/5/gvfs/file", None):
            self.assertEqual(devices._cover_path(uri), "", uri)

    def test_only_display_battery(self):
        d = devices.Devices(self.fail)
        display = _Proxy(Type=3, Percentage=90.2, IsPresent=True, State=1)
        d._proxies["battery"] = (object(), display, ())
        d._battery_changed()
        self.assertEqual((d.battery, d.charging), (None, False))
        display.data["Type"] = 2
        d._battery_changed()
        self.assertEqual((d.battery, d.charging), (90, True))
        display.data.update(Percentage=0, State=2)
        d._battery_changed()
        self.assertEqual((d.battery, d.charging), (0, False))
        display.data["IsPresent"] = False
        d._battery_changed()
        self.assertIsNone(d.battery)

    def test_network_state(self):
        self.assertEqual(devices._network(0, ""), "unknown")
        self.assertEqual(devices._network(20, "802-11-wireless"), "offline")
        self.assertEqual(devices._network(50, "802-11-wireless"), "wifi")
        self.assertEqual(devices._network(70, "802-3-ethernet"), "wired")
        self.assertEqual(devices._network(70, "gsm"), "other")


@unittest.skipUnless(os.environ.get("LUNOKRAY_TEST_DBUS") == "1",
                     "opt in under dbus-run-session for a private MPRIS fixture")
class SessionTests(unittest.TestCase):
    def test_player_discovery_controls_and_cleanup(self):
        from gi.repository import Gio, GLib

        class SessionOnly(devices.Devices):
            def _connect_bus(self, kind):
                if kind == Gio.BusType.SESSION:
                    super()._connect_bus(kind)

        def until(predicate):
            expired = []

            def timeout():
                expired.append(True)
                return False

            timer = GLib.timeout_add(4500, timeout)
            try:
                while not predicate() and not expired:
                    GLib.MainContext.default().iteration(True)
            finally:
                if not expired:
                    GLib.source_remove(timer)
            self.assertFalse(expired, "D-Bus did not deliver the expected change")

        fixture = "org.mpris.MediaPlayer2.LunokrayTest"
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        xml = """<node>
        <interface name="org.mpris.MediaPlayer2">
          <property name="Identity" type="s" access="read"/>
        </interface>
        <interface name="org.mpris.MediaPlayer2.Player">
          <property name="PlaybackStatus" type="s" access="read"/>
          <property name="Metadata" type="a{sv}" access="read"/>
          <property name="CanGoNext" type="b" access="read"/>
          <property name="CanGoPrevious" type="b" access="read"/>
          <method name="PlayPause"/><method name="Next"/><method name="Previous"/>
        </interface>
        </node>"""
        node = Gio.DBusNodeInfo.new_for_xml(xml)
        props = {"Identity": GLib.Variant("s", "Lunokray Test"),
                 "PlaybackStatus": GLib.Variant("s", "Playing"),
                 "CanGoPrevious": GLib.Variant("b", False),
                 "CanGoNext": GLib.Variant("b", True),
                 "Metadata": GLib.Variant("a{sv}", {
                     "xesam:title": GLib.Variant("s", "Night"),
                     "xesam:artist": GLib.Variant("as", ["One", "Two"]),
                     "mpris:artUrl": GLib.Variant("s", "https://example.org/ignored.jpg"),
                 })}
        calls = []

        def method(_connection, _sender, _path, _iface, name, _params, invocation):
            calls.append(name)
            invocation.return_value(None)

        def prop(_connection, _sender, _path, _iface, name):
            return props[name]

        for interface in node.interfaces:
            registration = bus.register_object(devices._PLAYER_PATH, interface, method, prop, None)
            self.addCleanup(bus.unregister_object, registration)

        changed = Mock()
        d = SessionOnly(changed)
        self.addCleanup(d.stop)
        with patch.object(devices, "_Audio"):
            d.start()
            d.stop()
            d.start()
            d.start()
            until(lambda: d._session is not None and not d._listing)
            owner = Gio.bus_own_name_on_connection(bus, fixture, Gio.BusNameOwnerFlags.NONE, None, None)
            try:
                until(lambda: d.player is not None and d.player.name == "Lunokray Test")
                d.select_player(fixture)
                self.assertEqual((d.player.title, d.player.artist, d.player.art), ("Night", "One, Two", ""))
                self.assertTrue(d.player.playing)
                self.assertTrue(d.media("PlayPause"))
                self.assertTrue(d.media("Next"))
                self.assertFalse(d.media("Previous"))
                until(lambda: len(calls) == 2)
                self.assertEqual(calls, ["PlayPause", "Next"])
                props["PlaybackStatus"] = GLib.Variant("s", "Paused")
                bus.emit_signal(None, devices._PLAYER_PATH, "org.freedesktop.DBus.Properties",
                                "PropertiesChanged", GLib.Variant("(sa{sv}as)", (
                                    "org.mpris.MediaPlayer2.Player",
                                    {"PlaybackStatus": props["PlaybackStatus"]}, [])))
                until(lambda: not d.player.playing)
                self.assertTrue(changed.called)
                d.stop()
                d.start()
                until(lambda: d.player is not None and d.player.id == fixture)
                d.select_player(fixture)
            finally:
                Gio.bus_unown_name(owner)
            until(lambda: not d.players)
            self.assertIsNone(d.selected_id)
            d.stop()
            self.assertFalse(d._subscription)
            self.assertFalse(d._proxies)
            self.assertFalse(d._idle)


if __name__ == "__main__":
    unittest.main()
