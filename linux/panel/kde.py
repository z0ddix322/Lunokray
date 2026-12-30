"""Temporary KWin 6 window adapter for the Wayland panel.

KWin owns every window action. Its script sends changes to an object on the
user's session bus and waits asynchronously for commands from this process.
The bridge never requests window images, keystrokes or permanent permissions.
"""

from __future__ import annotations

import json
import logging
import os
import time
from collections import deque
from pathlib import Path

_BUS = "org.freedesktop.DBus"
_KWIN = "org.kde.KWin"
_SCRIPTING = "org.kde.kwin.Scripting"
_BRIDGE = "io.github.z0ddix322.Lunokray.KWinBridge"
_PATH = "/io/github/z0ddix322/Lunokray/KWinBridge"
_XML = f"""<node>
  <interface name="{_BRIDGE}">
    <method name="Windows"><arg type="s" direction="in"/></method>
    <method name="NextAction"><arg type="s" direction="out"/></method>
  </interface>
</node>"""
_COMMANDS = frozenset(("activate", "toggle", "minimize", "maximize", "fullscreen", "close"))


def _desktop():
    desktops = os.environ.get("XDG_CURRENT_DESKTOP", "").casefold().split(":")
    if os.environ.get("KDE_SESSION_VERSION", "6") != "6":
        return False
    return (any(name in {"kde", "plasma"} for name in desktops)
            or os.environ.get("KDE_FULL_SESSION", "").casefold() == "true")


def _text(value, maximum=256):
    if not isinstance(value, str):
        return ""
    return " ".join(value[:maximum].encode("utf-8", "replace").decode().split()).replace("\0", "")


class _Window:
    """The subset of shell.Window used by grouping, menus and fullscreen checks."""

    wl = True
    tiled = False

    def __init__(self, bridge, item):
        self._bridge = bridge
        self.key = item["id"]
        self.classes = []
        for field in ("desktop", "resource", "instance"):
            value = _text(item.get(field)).rsplit("/", 1)[-1].removesuffix(".desktop")
            if value and value not in self.classes:
                self.classes.append(value)
        label = self.classes[0].rsplit(".", 1)[-1] if self.classes else ""
        self.title = _text(item.get("title"), 512) or label
        self.label = label or self.title
        self.active = item.get("active") is True
        self.minimized = item.get("minimized") is True
        self.maximized = item.get("maximized") is True
        self.fullscreen = item.get("fullscreen") is True
        self.can_minimize = item.get("canMinimize") is True
        self.can_maximize = item.get("canMaximize") is True
        self.monitors = []
        x, y = item.get("x"), item.get("y")
        if all(type(axis) is int and abs(axis) < 2**30 for axis in (x, y)):
            monitor = bridge.monitor_at(x, y)
            if monitor is not None:
                self.monitors.append(monitor)

    def icon(self, size, scale):
        # The catalog has already looked up installed desktop IDs. The fallback
        # must only be a theme icon name, never a path supplied by a client.
        return next((name for name in self.classes if not name.startswith(".")), None)

    def act(self, action):
        if action == "minimize" and not self.can_minimize:
            return
        if action == "maximize" and not self.can_maximize:
            return
        self._bridge.send(self.key, action)


def _windows(bridge, document):
    if len(document) > 4_194_304:
        raise ValueError("Oversized snapshot")
    rows = json.loads(document)
    if not isinstance(rows, list) or len(rows) > 4096:
        raise ValueError("Invalid snapshot")
    windows = {}
    for item in rows:
        key = item.get("id") if isinstance(item, dict) else None
        if type(key) is not int or not 0 < key < 2**31 or key in windows:
            raise ValueError("Invalid window identifier")
        window = _Window(bridge, item)
        if not any(name.casefold() in {"lunokray", "io.github.z0ddix322.lunokray"}
                   for name in window.classes):
            windows[key] = window
    return windows


class KWin:
    """One temporary script and one private reply channel per desktop session."""

    def __init__(self, callback):
        self._callback = callback
        self._windows = {}
        self._waiting = None
        self._timer = self._registered = self._watched = 0
        self._queue = deque(maxlen=16)
        self._loaded = self._claimed = self._closed = False

    @classmethod
    def try_start(cls, callback):
        if not _desktop():
            return None
        from gi.repository import Gdk, Gio, GLib

        bridge = cls(callback)
        bridge._gio, bridge._glib = Gio, GLib
        try:
            bridge.monitor_at = Gdk.Display.get_default().get_monitor_at_point
            bridge._start()
        except (AttributeError, OSError, TypeError, ValueError, RuntimeError, GLib.Error):
            bridge.close()
            logging.warning("KWin scripting unavailable. Falling back to the standard backend.")
            return None
        return bridge

    def _call(self, service, path, interface, method, value, reply):
        # Only startup and teardown need a synchronous reply. Never run this
        # path while handling a click, an animation or a workspace event.
        result = self._bus.call_sync(
            service, path, interface, method, value, self._glib.VariantType.new(reply),
            self._gio.DBusCallFlags.NO_AUTO_START, 800, None)
        return result.unpack()

    def _daemon(self, method, signature, args, reply):
        return self._call(_BUS, "/org/freedesktop/DBus", _BUS, method,
                          self._glib.Variant(signature, args), reply)[0]

    def _start(self):
        script = Path(__file__).resolve().parent / "kwin" / "panel.js"
        if not script.is_file():
            raise FileNotFoundError(script)
        gio, glib = self._gio, self._glib
        self._bus = gio.bus_get_sync(gio.BusType.SESSION, None)
        self._owner = self._daemon("GetNameOwner", "(s)", (_KWIN,), "(s)")
        # Do not replace an existing owner or wait to take over its name.
        if self._daemon("RequestName", "(su)", (_BRIDGE, 4), "(u)") != 1:
            raise RuntimeError("The bridge is already in use")
        self._claimed = True
        self._interface = gio.DBusNodeInfo.new_for_xml(_XML).interfaces[0]
        register = getattr(self._bus, "register_object_with_closures2", None)
        if register is None:  # GLib < 2.84
            register = self._bus.register_object
        self._registered = register(_PATH, self._interface, self._method, None, None)
        self._watched = self._bus.signal_subscribe(
            _BUS, _BUS, "NameOwnerChanged", "/org/freedesktop/DBus", _KWIN,
            gio.DBusSignalFlags.NONE, self._owner_changed)
        script_id, = self._call(self._owner, "/Scripting", _SCRIPTING, "loadScript",
                                glib.Variant("(ss)", (str(script), _BRIDGE)), "(i)")
        if script_id < 0:
            raise RuntimeError("Script name already in use")
        self._loaded = True
        self._call(self._owner, f"/Scripting/Script{script_id}", "org.kde.kwin.Script",
                   "run", None, "()")

    def _owner_changed(self, _bus, _sender, _path, _iface, _member, args, *_):
        _, old, new = args.unpack()
        if old == self._owner and new != old:
            self._loaded = False
            self.close()
            self._callback()

    def windows(self):
        return list(self._windows.values())

    def _method(self, _bus, sender, _path, _iface, member, parameters, invocation):
        if self._closed or sender != self._owner:
            invocation.return_dbus_error(_BUS + ".Error.AccessDenied", "Not the session compositor")
            return
        if member == "Windows":
            try:
                self._windows = _windows(self, parameters.unpack()[0])
            except (ValueError, RecursionError):
                invocation.return_dbus_error(_BUS + ".Error.InvalidArgs", "Invalid window list")
                return
            invocation.return_value(None)
            self._callback()
        elif member == "NextAction" and self._waiting is None:
            self._waiting = invocation
            while self._queue:
                when, key, action = self._queue.popleft()
                if key in self._windows and time.monotonic() - when <= 1:
                    self._reply(json.dumps([key, action]))
                    return
            # Renew the outstanding async call before Qt's D-Bus timeout.
            # This does not read any window metadata.
            self._timer = self._glib.timeout_add_seconds(15, self._renew)
        else:
            invocation.return_dbus_error(_BUS + ".Error.Failed", "Unexpected request")

    def _renew(self):
        self._timer = 0
        self._reply("")
        return False

    def _reply(self, command):
        if self._timer:
            self._glib.source_remove(self._timer)
            self._timer = 0
        if self._waiting is not None:
            invocation, self._waiting = self._waiting, None
            invocation.return_value(self._glib.Variant("(s)", (command,)))

    def send(self, key, action):
        if self._closed or action not in _COMMANDS or key not in self._windows:
            return
        if self._waiting is not None:
            self._reply(json.dumps([key, action]))
        else:
            self._queue.append((time.monotonic(), key, action))

    def close(self):
        if self._closed:
            return
        self._closed = True
        self._reply("stop")
        self._queue.clear()
        self._windows.clear()
        if self._watched:
            self._bus.signal_unsubscribe(self._watched)
        if self._loaded:
            try:
                self._call(self._owner, "/Scripting", _SCRIPTING, "unloadScript",
                           self._glib.Variant("(s)", (_BRIDGE,)), "(b)")
            except self._glib.Error:
                logging.debug("KWin already exited")
        if self._registered:
            self._bus.unregister_object(self._registered)
        if self._claimed:
            try:
                self._daemon("ReleaseName", "(s)", (_BRIDGE,), "(u)")
            except self._glib.Error:
                logging.debug("Session bus already closed")
