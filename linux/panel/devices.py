"""Asynchronous desktop services for the Lunokray panel.

Everything is scoped to one Devices instance. Start, stop and call its methods
from the GLib main thread. Importing the module does not contact any services.
"""

from __future__ import annotations

import json
import math
import re
from dataclasses import dataclass, replace
from typing import Callable
from urllib.parse import unquote, urlsplit

_MPRIS = "org.mpris.MediaPlayer2"
_PLAYER_PATH = "/org/mpris/MediaPlayer2"
_NM = "org.freedesktop.NetworkManager"
_UP = "org.freedesktop.UPower"
_BUS = "org.freedesktop.DBus"


@dataclass(frozen=True)
class Player:
    id: str
    name: str
    title: str = ""
    artist: str = ""
    album: str = ""
    art: str = ""
    playing: bool = False
    can_play: bool = False
    can_previous: bool = False
    can_next: bool = False


@dataclass(frozen=True)
class Output:
    id: str
    name: str
    active: bool


@dataclass(frozen=True)
class _Sound:
    backend: str = ""
    volume: int | None = None
    muted: bool = False
    outputs: tuple[Output, ...] = ()


def _text(value) -> str:
    return " ".join(value[:512].split()) if isinstance(value, str) else ""


def _percent(value) -> int:
    return max(0, min(100, round(float(value))))


def _cover_path(uri) -> str:
    """Accept only native absolute paths and local file URIs, never web URLs."""
    if not isinstance(uri, str) or not uri or len(uri) > 4096:
        return ""
    if uri.startswith("/"):
        path = uri
    else:
        try:
            parts = urlsplit(uri)
            if (parts.scheme != "file" or parts.netloc.lower() not in ("", "localhost")
                    or parts.query or parts.fragment):
                return ""
            path = unquote(parts.path, errors="strict")
        except ValueError:
            return ""
    if (not path.startswith("/") or path.startswith(("//", "/proc/", "/sys/", "/dev/"))
            or "\0" in path or ".." in path.split("/") or "/gvfs/" in path):
        return ""
    return path


def _player(name, identity, props) -> Player:
    meta = props.get("Metadata")
    meta = meta if isinstance(meta, dict) else {}
    artist = meta.get("xesam:artist")
    if isinstance(artist, (tuple, list)):
        artist = ", ".join(filter(None, map(_text, artist[:12])))
    playing = props.get("PlaybackStatus") == "Playing"
    control = bool(props.get("CanControl", True))
    return Player(
        id=name, name=_text(identity) or name.removeprefix(_MPRIS + ".").split(".")[0],
        title=_text(meta.get("xesam:title")), artist=_text(artist),
        album=_text(meta.get("xesam:album")), playing=playing,
        can_play=control and bool(props.get("CanPause" if playing else "CanPlay", True)),
        can_previous=control and bool(props.get("CanGoPrevious")),
        can_next=control and bool(props.get("CanGoNext")),
    )


def _pulse(raw: str, default: str) -> _Sound | None:
    try:
        sinks = json.loads(raw)
    except ValueError:
        return None
    if not isinstance(sinks, list):
        return None
    devices = []
    volume, muted = None, False
    for sink in sinks:
        if not isinstance(sink, dict):
            continue
        name, index = sink.get("name"), str(sink.get("index", ""))
        if not isinstance(name, str) or not name or not re.fullmatch(r"[0-9]{1,10}", index):
            continue
        active = name == default or (not default and len(sinks) == 1)
        devices.append(Output(index, _text(sink.get("description")) or _text(name), active))
        if not active:
            continue
        muted = bool(sink.get("mute"))
        channels = sink.get("volume")
        values = []
        if isinstance(channels, dict):
            for channel in channels.values():
                if not isinstance(channel, dict):
                    continue
                try:
                    if "value" in channel:
                        values.append(_percent(float(channel["value"]) * 100 / 65536))
                    else:
                        values.append(_percent(channel["value_percent"].strip().rstrip("%")))
                except (KeyError, AttributeError, TypeError, ValueError, OverflowError):
                    continue
        if values:
            volume = max(values)
    return _Sound("pactl", volume, muted, tuple(devices)) if devices else None


def _wire(status: str, level: str) -> _Sound | None:
    """Parse only the Audio/Sinks section. Video devices can also be sinks."""
    in_audio = in_sinks = False
    devices = []
    for line in status.splitlines():
        content = line.lstrip(" \t│├─└|+-").strip()
        if content == "Audio":
            in_audio = True
        elif content in ("Video", "Settings"):
            in_audio = in_sinks = False
        elif in_audio and content.endswith(":"):
            in_sinks = content == "Sinks:"
        elif in_sinks:
            entry = re.fullmatch(r"(\*)?\s*([0-9]{1,10})\.\s+(.+)", content)
            if entry:
                active, index, label = entry.groups()
                label = re.sub(r"\s*\[vol:.*?\]\s*$", "", label)
                devices.append(Output(index, _text(label), bool(active)))
    match = re.search(r"Volume:\s*([0-9]+(?:\.[0-9]+)?)", level)
    if not match:
        return None
    value = float(match[1]) * 100
    if not math.isfinite(value):
        return None
    return _Sound("wpctl", _percent(value), "[MUTED]" in level, tuple(devices))


def _probe(tools, preferred):
    """Yield argument vectors. A failed command sends None back into this scan."""
    for backend in sorted(tools, key=lambda tool: tool != preferred):
        if backend == "pactl":
            raw = yield ("pactl", "-f", "json", "list", "sinks")
            if not raw:
                continue
            default = yield ("pactl", "get-default-sink")
            result = _pulse(raw, (default or "").strip())
        else:
            status = yield ("wpctl", "status")
            if not status:
                continue
            level = yield ("wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@")
            result = _wire(status, level or "")
        if result is not None:
            return result
    return _Sound()


def _command(backend, key, value):
    if key == "output":
        return (backend, "set-default-sink" if backend == "pactl" else "set-default", value)
    if backend == "pactl":
        return (backend, "set-sink-" + key, "@DEFAULT_SINK@", value)
    return (backend, "set-" + key, "@DEFAULT_AUDIO_SINK@", value)


class _Audio:
    """Serialize sound commands, merging slider updates while a command runs."""

    def __init__(self, gio, glib, cancel, receive):
        self._glib, self._cancel, self._receive = glib, cancel, receive
        self._tools = {cmd: path for cmd in ("pactl", "wpctl")
                       if (path := glib.find_program_in_path(cmd))}
        self._launcher = gio.SubprocessLauncher.new(
            gio.SubprocessFlags.STDOUT_PIPE | gio.SubprocessFlags.STDERR_SILENCE)
        self._launcher.setenv("LC_ALL", "C.UTF-8", True)
        self._launcher.setenv("NO_COLOR", "1", True)
        self._process = None
        self._timer = self._timeout = 0
        self._backend = ""
        self._pending = {}

    def stop(self):
        for key in ("_timeout", "_timer"):
            if source := getattr(self, key):
                self._glib.source_remove(source)
                setattr(self, key, 0)
        if self._process is not None:
            self._process.force_exit()
            self._process = None
        self._pending.clear()

    def queue(self, key, value):
        if self._backend:
            self._pending[key] = value
            self.refresh()

    def refresh(self):
        if self._process is not None or not self._tools or self._cancel.is_cancelled():
            return
        if self._timer:
            self._glib.source_remove(self._timer)
            self._timer = 0
        if self._pending:
            key = next(iter(self._pending))
            command = _command(self._backend, key, self._pending.pop(key))
            self._run(command, lambda _: self.refresh())
        else:
            self._advance(_probe(self._tools, self._backend), None)

    def _advance(self, probe, result):
        if self._pending:
            self.refresh()
            return
        try:
            command = probe.send(result)
        except StopIteration as done:
            self._backend = done.value.backend
            self._receive(done.value)
            self._timer = self._glib.timeout_add_seconds(
                4 if self._backend else 15, self._poll)
            return
        self._run(command, lambda data: self._advance(probe, data))

    def _poll(self):
        self._timer = 0
        self.refresh()
        return False

    def _run(self, argv, completed):
        def abort():
            self._timeout = 0
            process.force_exit()
            return False

        def done(proc, result, *_):
            output = None
            try:
                ok, data, _stderr = proc.communicate_utf8_finish(result)
                if ok and proc.get_successful():
                    output = data
            except (self._glib.Error, UnicodeError):
                pass
            if proc is not self._process or self._cancel.is_cancelled():
                return
            self._process = None
            if self._timeout:
                self._glib.source_remove(self._timeout)
                self._timeout = 0
            completed(output)

        try:
            process = self._launcher.spawnv([self._tools[argv[0]], *argv[1:]])
        except self._glib.Error:
            completed(None)
            return
        self._process = process
        self._timeout = self._glib.timeout_add(1800, abort)
        process.communicate_utf8_async(None, self._cancel, done)


def _cached(proxy, field, fallback=None):
    if not proxy or not proxy.get_name_owner():
        return fallback
    value = proxy.get_cached_property(field)
    return fallback if value is None else value.unpack()


def _network(state, kind):
    if not state:
        return "unknown"
    if state < 50:
        return "offline"
    if kind in ("802-11-wireless", "wifi"):
        return "wifi"
    if kind in ("802-3-ethernet", "ethernet", "bridge", "bond"):
        return "wired"
    return "other"


class Devices:
    """One shared source for all monitors. No UI, shell commands or network fetches."""

    def __init__(self, on_change: Callable[[], None]):
        self._changed = on_change
        self._cancel = self._audio = self._session = self._system = None
        self._idle = self._subscription = 0
        self._proxies = {}
        self._reset()

    def _reset(self):
        self._sound = _Sound()
        self._listing = False
        self._primary = None
        self._now = {}
        self._art = {}
        self._recent = []
        self.selected_id = None
        self.network = "unknown"
        self.network_name = ""
        self.battery = None
        self.charging = False

    def start(self):
        if self._cancel is not None:
            return
        from gi.repository import Gio, GLib

        self._gio, self._glib = Gio, GLib
        self._cancel = Gio.Cancellable.new()
        self._audio = _Audio(Gio, GLib, self._cancel, self._receive_audio)
        self._connect_bus(Gio.BusType.SESSION)
        self._connect_bus(Gio.BusType.SYSTEM)
        self._audio.refresh()

    def stop(self):
        if self._cancel is None:
            return
        self._cancel.cancel()
        self._audio.stop()
        if self._subscription:
            self._session.signal_unsubscribe(self._subscription)
            self._subscription = 0
        for key in list(self._proxies):
            self._forget(key)
        if self._idle:
            self._glib.source_remove(self._idle)
            self._idle = 0
        self._audio = self._cancel = self._session = self._system = None
        self._reset()

    def refresh(self):
        if self._audio is not None:
            self._audio.refresh()
            self._list_players()

    def _notify(self):
        def emit():
            self._idle = 0
            self._changed()
            return False

        if self._cancel is not None and not self._idle:
            self._idle = self._glib.idle_add(emit)

    @property
    def players(self) -> tuple[Player, ...]:
        return tuple(sorted(self._now.values(), key=lambda p: (p.name.casefold(), p.id)))

    @property
    def player(self) -> Player | None:
        if self.selected_id in self._now:
            return self._now[self.selected_id]
        # Most recent playing session wins. If all players are paused, keep
        # the last one active instead of switching on artwork or volume events.
        return max((self._now[key] for key in self._recent), default=None,
                   key=lambda p: (p.playing, bool(p.title)))

    def select_player(self, player_id: str | None):
        if player_id is not None and player_id not in self._now:
            return
        if self.selected_id != player_id:
            self.selected_id = player_id
            self._notify()

    def media(self, action: str) -> bool:
        player = self.player
        if not player:
            return False
        allowed = {"Previous": player.can_previous, "PlayPause": player.can_play,
                   "Next": player.can_next}
        if not allowed.get(action):
            return False
        proxy = self._proxy(player.id)
        if not proxy or not proxy.get_name_owner():
            return False
        if action == "PlayPause" and not _cached(proxy, "CanPause", True):
            action = "Play"
        proxy.call(action, None, self._gio.DBusCallFlags.NO_AUTO_START, 1800,
                   self._cancel, self._media_finished)
        return True

    def _media_finished(self, proxy, result, *_):
        try:
            proxy.call_finish(result)
        except self._glib.Error:
            pass  # The player may have closed between the click and the reply.

    @property
    def volume(self) -> int | None:
        return self._sound.volume

    @property
    def muted(self) -> bool:
        return self._sound.muted

    @property
    def outputs(self) -> tuple[Output, ...]:
        return self._sound.outputs

    def _receive_audio(self, sound):
        if sound != self._sound:
            self._sound = sound
            self._notify()

    def set_volume(self, percent):
        if self._audio is not None and self.volume is not None:
            target = _percent(percent)
            if target != self.volume:
                self._receive_audio(replace(self._sound, volume=target))
                self._audio.queue("volume", f"{target}%")

    def adjust_volume(self, delta):
        if self.volume is not None:
            self.set_volume(self.volume + delta)

    def toggle_mute(self):
        if self._audio is not None and self.volume is not None:
            self._receive_audio(replace(self._sound, muted=not self.muted))
            self._audio.queue("mute", "1" if self.muted else "0")

    def set_output(self, output_id: str):
        if self._audio is not None and any(item.id == output_id for item in self.outputs):
            self._audio.queue("output", output_id)

    def _connect_bus(self, kind):
        token = self._cancel
        gio = self._gio

        def ready(_source, result, *_):
            try:
                connection = gio.bus_get_finish(result)
            except self._glib.Error:
                return
            if token is not self._cancel:
                return
            if kind == gio.BusType.SESSION:
                self._session = connection
                self._subscription = connection.signal_subscribe(
                    _BUS, _BUS, "NameOwnerChanged", "/org/freedesktop/DBus", _MPRIS,
                    gio.DBusSignalFlags.MATCH_ARG0_NAMESPACE, self._owner_changed)
                self._list_players()
            else:
                self._system = connection
                self._watch("network", connection, _NM, "/org/freedesktop/NetworkManager",
                            _NM, self._network_changed)
                self._watch("battery", connection, _UP,
                            "/org/freedesktop/UPower/devices/DisplayDevice",
                            _UP + ".Device", self._battery_changed)

        gio.bus_get(kind, token, ready)

    def _forget(self, key):
        current = self._proxies.pop(key, None)
        if current:
            _, proxy, handlers = current
            for signal_id in handlers:
                proxy.disconnect(signal_id)

    def _proxy(self, key):
        current = self._proxies.get(key)
        return current[1] if current else None

    def _watch(self, key, bus, name, path, interface, update):
        if key in self._proxies:
            return
        # Record pending construction as well as connected proxies. Ignore an
        # old result after device removal, player replacement or stop/start.
        stamp = object()
        self._proxies[key] = (stamp, None, ())
        gio = self._gio

        def ready(_source, result, *_):
            try:
                proxy = gio.DBusProxy.new_finish(result)
            except self._glib.Error:
                proxy = None
            if self._proxies.get(key, (None,))[0] is not stamp:
                return
            if not proxy:
                self._forget(key)
                return
            handlers = tuple(proxy.connect(event, lambda *_: update())
                             for event in ("g-properties-changed", "notify::g-name-owner"))
            self._proxies[key] = (stamp, proxy, handlers)
            update()

        flags = gio.DBusProxyFlags.DO_NOT_AUTO_START | gio.DBusProxyFlags.GET_INVALIDATED_PROPERTIES
        gio.DBusProxy.new(bus, flags, None, name, path, interface, self._cancel, ready)

    def _list_players(self):
        if self._session is None or self._listing:
            return
        self._listing = True
        token = self._cancel

        def ready(bus, result, *_):
            try:
                names, = bus.call_finish(result).unpack()
            except self._glib.Error:
                names = ()
            if token is self._cancel:
                self._listing = False
                for name in names:
                    if name.startswith(_MPRIS + "."):
                        self._add_player(name)

        self._session.call(_BUS, "/org/freedesktop/DBus", _BUS, "ListNames", None,
                           self._glib.VariantType.new("(as)"), self._gio.DBusCallFlags.NONE,
                           1800, token, ready)

    def _owner_changed(self, _bus, _sender, _path, _interface, _member, args, *_):
        name, old, new = args.unpack()
        if not name.startswith(_MPRIS + "."):
            return
        if old:
            self._forget(name)
            self._forget(("identity", name))
            self._art.pop(name, None)
            if name in self._now:
                del self._now[name]
                self._recent.remove(name)
                if self.selected_id == name:
                    self.selected_id = None
                self._notify()
        if new:
            self._add_player(name)

    def _add_player(self, name):
        def changed():
            proxy = self._proxy(name)
            if not _cached(proxy, "PlaybackStatus"):
                return
            identity = _cached(self._proxy(("identity", name)), "Identity")
            props = {key: _cached(proxy, key) for key in (
                "PlaybackStatus", "Metadata", "CanControl", "CanPlay",
                "CanPause", "CanGoPrevious", "CanGoNext"
            ) if proxy.get_cached_property(key) is not None}
            player = _player(name, identity, props)
            previous = self._now.get(name)
            stamp = (player.playing, player.title, player.artist)
            if not previous or stamp != (previous.playing, previous.title, previous.artist):
                if previous:
                    self._recent.remove(name)
                self._recent.insert(0, name)
            meta = props.get("Metadata")
            path = _cover_path(meta.get("mpris:artUrl")) if isinstance(meta, dict) else ""
            if self._art.get(name) == path and previous:
                player = replace(player, art=previous.art)
            else:
                self._art[name] = path
                if path:
                    self._check_cover(name, path, proxy)
            if previous != player:
                self._now[name] = player
                self._notify()

        self._watch(name, self._session, name, _PLAYER_PATH, _MPRIS + ".Player", changed)
        self._watch(("identity", name), self._session, name, _PLAYER_PATH, _MPRIS, changed)

    def _check_cover(self, name, path, proxy):
        gio = self._gio

        def checked(file, result, *_):
            try:
                info = file.query_info_finish(result)
            except self._glib.Error:
                return
            if (self._proxy(name) is proxy and self._art.get(name) == path and
                    info.get_file_type() == gio.FileType.REGULAR and
                    0 < info.get_size() <= 12 * 1024 * 1024):
                self._now[name] = replace(self._now[name], art=path)
                self._notify()

        gio.File.new_for_path(path).query_info_async(
            "standard::type,standard::size", gio.FileQueryInfoFlags.NOFOLLOW_SYMLINKS,
            self._glib.PRIORITY_LOW, self._cancel, checked)

    def _network_changed(self):
        root = self._proxy("network")
        primary = _cached(root, "PrimaryConnection", "/")
        if primary != self._primary:
            self._forget("connection")
            self._primary = primary
            if primary != "/" and self._glib.Variant.is_object_path(primary):
                self._watch("connection", self._system, _NM, primary,
                            _NM + ".Connection.Active", self._network_changed)
        active = self._proxy("connection")
        kind = _cached(root, "PrimaryConnectionType") or _cached(active, "Type")
        network = _network(_cached(root, "State"), kind)
        name = _text(_cached(active, "Id")) if network not in ("unknown", "offline") else ""
        if (self.network, self.network_name) != (network, name):
            self.network, self.network_name = network, name
            self._notify()

    def _battery_changed(self):
        display = self._proxy("battery")
        percent = _cached(display, "Percentage")
        # A desktop UPS and batteries in peripherals are not laptop batteries.
        present = _cached(display, "Type") == 2 and _cached(display, "IsPresent")
        battery = None
        if present and isinstance(percent, (float, int)) and math.isfinite(percent):
            battery = _percent(percent)
        charging = battery is not None and _cached(display, "State") in (1, 5)
        if (self.battery, self.charging) != (battery, charging):
            self.battery, self.charging = battery, charging
            self._notify()
