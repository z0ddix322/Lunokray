"""Installed application catalog, task grouping and cancellable file queries."""
from __future__ import annotations

import json
import os
import shutil
from dataclasses import dataclass
from pathlib import Path

from gi.repository import Gdk, Gio, GLib

from .model import match_score

ROOT = Path(__file__).resolve().parent.parent


def helper_path():
    for path in (ROOT / "lunokray-core", ROOT / "core/target/release/lunokray-core"):
        if path.is_file() and os.access(path, os.X_OK):
            return str(path)
    return shutil.which("lunokray-core")


def logo_path():
    for path in (ROOT / "lunokray.svg", ROOT.parent / "docs/media/lunokray.svg"):
        if path.is_file():
            return str(path)
    return None


def context():
    ctx = Gdk.Display.get_default().get_app_launch_context()
    ctx.set_timestamp(Gdk.CURRENT_TIME)
    return ctx


def open_path(path, folder=False):
    p = Path(path)
    target = p.parent if folder else p
    if not target.is_absolute() or not target.exists():
        return False
    # Application launch is only permitted via a trusted installed desktop ID.
    if not folder and p.is_file() and (p.suffix.lower() == ".desktop" or os.access(p, os.X_OK)):
        target = p.parent
    try:
        return Gio.AppInfo.launch_default_for_uri(target.as_uri(), context())
    except (GLib.Error, ValueError):
        return False


def canonical(value):
    name = value.casefold()
    return name.removesuffix(".desktop").replace(" ", "").replace("-", "").replace("_", "")


@dataclass
class Entry:
    key: str
    name: str
    info: object
    terms: str

    def launch(self, action=None):
        try:
            if action and action in self.info.list_actions():
                self.info.launch_action(action, context())
                return True
            return self.info.launch([], context())
        except (GLib.Error, ValueError, TypeError):
            return False

    def icon(self):
        return self.info.get_icon()


@dataclass
class Group:
    key: str
    name: str
    entry: Entry | None
    windows: list


class Catalog:
    def __init__(self):
        self.refresh()

    def refresh(self):
        self.apps, self.paths = {}, {}
        self.aliases = {}
        for app in Gio.AppInfo.get_all():
            key = app.get_id()
            if (not key or not key.endswith(".desktop") or not app.should_show()
                    or key in ("io.github.z0ddix322.Lunokray.desktop", "lunokray.desktop")):
                continue
            name = app.get_display_name() or app.get_name()
            if not name or not hasattr(app, "get_startup_wm_class"):
                continue
            aliases = (key.removesuffix(".desktop"), app.get_startup_wm_class() or "",
                       os.path.basename(app.get_executable() or ""), app.get_name() or "",
                       key.removesuffix(".desktop").rsplit(".", 1)[-1])
            keywords = (app.get_keywords() or [])[:25]
            self.apps[key] = Entry(key, name, app, " ".join((*aliases, *keywords)))
            if app.get_filename():
                self.paths[os.path.realpath(app.get_filename())] = key
            for index, value in enumerate(aliases):
                alias = canonical(value)
                if alias and alias not in {"env", "flatpak", "python3", "sh", "bash", "snap", "java"}:
                    current = self.aliases.get(alias)
                    if current is None or index < current[0]:
                        self.aliases[alias] = index, key
        self.entries = sorted(self.apps.values(), key=lambda e: e.name.casefold())

    def initial_pins(self):
        choices = [Gio.AppInfo.get_default_for_uri_scheme("https"),
                   Gio.AppInfo.get_default_for_type("inode/directory", False),
                   Gio.AppInfo.get_default_for_type("text/plain", False),
                   Gio.AppInfo.get_default_for_type("audio/mpeg", False)]
        keys = [a.get_id() for a in choices if a and a.get_id() in self.apps]
        for alias in ("org.gnome.console", "org.gnome.terminal", "konsole", "xfce4terminal",
                      "kitty", "foot", "xterm"):
            if alias in self.aliases:
                keys.append(self.aliases[alias][1])
                break
        return list(dict.fromkeys(keys))

    def search(self, text):
        words = text.strip().casefold().replace("ё", "е").split()
        if not words:
            return self.entries
        scored = [(match_score(words, entry.name, entry.terms), entry) for entry in self.entries]
        return [e for s, e in sorted((p for p in scored if p[0] is not None),
                                      key=lambda p: p[0])]

    def match(self, task):
        for value in [*task.classes, task.label]:
            key = self.aliases.get(canonical(value))
            if key:
                return self.apps.get(key[1])
        return None

    def groups(self, pins, windows):
        groups = {k: Group(k, self.apps[k].name, self.apps[k], [])
                  for k in pins if k in self.apps}
        for window in windows:
            entry = self.match(window)
            key = entry.key if entry else "wm:" + (
                window.classes[0].casefold() if window.classes else str(window.key))
            if key not in groups:
                groups[key] = Group(key, entry.name if entry else window.label, entry, [])
            groups[key].windows.append(window)
        return list(groups.values())


class FileQuery:
    """One outstanding request per launcher. Late callbacks cannot replace new results."""

    def __init__(self):
        self.cmd = helper_path()
        self.process = None
        self.source = 0

    def cancel(self):
        if self.source:
            GLib.source_remove(self.source)
            self.source = 0
        if self.process is not None:
            self.process.force_exit()
            self.process = None

    def start(self, query, home_only, complete):
        self.cancel()
        if not self.cmd:
            complete(None)
            return
        words = query.strip()[:256]

        def launch():
            self.source = 0
            flags = Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE
            argv = [self.cmd, "search", words, "--limit", "12"]
            if home_only:
                argv.append("--home-only")
            try:
                self.process = Gio.Subprocess.new(argv, flags)
                self.process.communicate_utf8_async(None, None, done)
            except GLib.Error:
                self.process = None
                complete(None)
            return False

        def done(proc, response):
            try:
                _, output, _ = proc.communicate_utf8_finish(response)
                if proc is not self.process:
                    return
                rows = [json.loads(v) for v in (output or "").split("\n") if v]
                self.process = None
                complete(rows if proc.get_successful() else None)
            except (GLib.Error, ValueError):
                if proc is self.process:
                    self.process = None
                    complete(None)

        self.source = GLib.timeout_add(175, launch)
