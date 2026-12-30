"""Lifecycle, desktop integration and commands shared across all monitors."""
from __future__ import annotations

import os
import shutil
import signal
import sys
import time
from pathlib import Path

import gi

gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, Gio, GLib, Gtk

from .bar import Bar
from .catalog import ROOT, Catalog, open_path
from .devices import Devices
from .i18n import translator
from .model import Preferences, clean, config_dir, insert_pin
from .settings import EDITED, Editor
from .shell import Desktop
from .view import palette

APP_ID = "io.github.z0ddix322.Lunokray"
LAUNCHER = ROOT / "lunokray"
STARTUP = "X-Lunokray-Autostart=true"


class Controller:
    def __init__(self, application):
        self.application = application
        self.bars = []
        self.signals = []
        self.monitor_signals = []
        self.editor = self.warning = None
        self.stopping = False
        self.pending = self.reload = 0
        self.tick_source = self.minute = 0
        self.display = Gdk.Display.get_default()
        self.screen = Gdk.Screen.get_default()
        self.prefs = Preferences()
        self.p = self.prefs.data
        self.t = translator(self.p["language"])
        self.view = clean(self.p)
        self.catalog = Catalog()
        self.desktop = Desktop(self.tasks_changed, self.command)
        self.devices = Devices(self.devices_changed)
        if not self.p["initialized"]:
            self.p["pins"] = self.catalog.initial_pins()
            self.p["initialized"] = True
            self.save()
        self.styles = Gtk.CssProvider()
        self.styles.load_from_data(palette(self.view))
        Gtk.StyleContext.add_provider_for_screen(self.screen, self.styles,
                                                 Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION + 10)
        self.rebuild()
        self.connect(self.display, "monitor-added", self.schedule_displays)
        self.connect(self.display, "monitor-removed", self.schedule_displays)
        self.connect(self.screen, "monitors-changed", self.schedule_displays)
        self.connect(Gio.AppInfoMonitor.get(), "changed", self.schedule_catalog)
        self.tick_source = GLib.timeout_add_seconds(1, self.tick)
        self.devices.start()

    def connect(self, obj, signal_name, fn):
        self.signals.append((obj, obj.connect(signal_name, fn)))

    def busy(self):
        return bool(self.warning or any(b.popup and not b.popup.hover for b in self.bars))

    def error(self, message):
        if self.stopping:
            return
        if self.warning:
            self.warning.present()
            return
        msg = self.warning = Gtk.MessageDialog(transient_for=self.editor, flags=0,
                                                message_type=Gtk.MessageType.WARNING,
                                                buttons=Gtk.ButtonsType.CLOSE, text=message)
        msg.set_title("Lunokray")
        msg.connect("response", lambda w, *_: w.destroy())
        msg.connect("destroy", lambda *_: setattr(self, "warning", None))
        msg.show_all()

    def save(self):
        if not self.prefs.save():
            self.error(self.t("Unable to save settings") + "\n" + str(self.prefs.path))
            return False
        return True

    def preview(self, draft):
        if self.stopping:
            return
        nxt = clean({**self.p, **({k: draft[k] for k in EDITED} if draft else {})})
        prev, self.view = self.view, nxt
        self.t = translator(nxt["language"])
        self.styles.load_from_data(palette(nxt))
        if any(prev[k] != nxt[k] for k in ("order", "primary", "height", "icon", "gap", "bottom",
                                          "language")):
            self.rebuild()
        else:
            for bar in self.bars:
                bar.p = nxt
                bar.clock()
                bar.refresh_controls(force=True)
                bar.refresh_apps()
                bar.refresh_visibility()
                bar._allocated(bar, bar.get_allocation())

    def schedule_displays(self, *args):
        if not self.pending and not self.stopping:
            self.pending = GLib.timeout_add(175, self.rebuild)

    def rebuild(self):
        if self.pending:
            GLib.source_remove(self.pending)
            self.pending = 0
        if self.stopping:
            return False
        for obj, sig in self.monitor_signals:
            obj.disconnect(sig)
        self.monitor_signals.clear()
        old = self.bars
        self.bars = []
        total = self.display.get_n_monitors()
        primary = self.display.get_primary_monitor() or (self.display.get_monitor(0) if total else None)
        for i in range(total):
            monitor = self.display.get_monitor(i)
            for key in ("notify::geometry", "notify::scale-factor"):
                self.monitor_signals.append((monitor, monitor.connect(key, self.schedule_displays)))
            if not self.view["primary"] or monitor == primary:
                self.bars.append(Bar(self, monitor))
        for bar in old:
            bar.destroy()
        return False

    def schedule_catalog(self, *args):
        if self.reload or self.stopping:
            return

        def refresh():
            self.reload = 0
            self.catalog.refresh()
            for bar in self.bars:
                bar.refresh_apps(force=True)
            return False

        self.reload = GLib.timeout_add(500, refresh)

    def tick(self):
        minute = int(time.time()) // 60
        if self.view["seconds"] or minute != self.minute:
            for bar in self.bars:
                bar.clock()
            self.minute = minute
        return True

    def tasks_changed(self):
        if not self.stopping:
            for bar in self.bars:
                bar.refresh_apps()
                bar.refresh_visibility()

    def devices_changed(self):
        if not self.stopping:
            for bar in self.bars:
                bar.refresh_controls()

    def command(self, name):
        if name == "quit":
            self.quit()
        elif name == "settings":
            self.settings()
        elif name.isdigit() and 1 <= int(name) <= 9:
            self.workspace(int(name))
        elif self.bars and name == "launcher":
            monitor = self.display.get_primary_monitor()
            if self.desktop.x11:
                ptr = self.display.get_default_seat().get_pointer()
                if ptr:
                    _, x, y = ptr.get_position()
                    monitor = self.display.get_monitor_at_point(x, y)
            bar = next((b for b in self.bars if b.monitor == monitor), self.bars[0])
            if bar.get_visible():
                bar.open(bar.launcher, "launcher")

    def launch(self, entry, action=None):
        app = self.catalog.apps.get(entry.key)
        if not app or not app.launch(action):
            self.error(self.t("Could not open this item"))

    def open_file(self, path, folder=False):
        if not open_path(path, folder):
            self.error(self.t("Could not open this item"))

    def workspace(self, number):
        ids = self.p["groups"].get(str(number), [])
        if not ids:
            if self.bars:
                bar = self.bars[0]
                bar.open(bar.launcher, "workspaces", force=True, selected=int(number))
            return
        active = {g.key: g.windows for g in self.catalog.groups([], self.desktop.tasks)}
        for key in ids:
            if key in active:
                active[key][0].act("activate")
            elif key in self.catalog.apps:
                self.launch(self.catalog.apps[key])

    def pin(self, key, before=None, remove=False):
        if key not in self.catalog.apps:
            return
        pins = self.p["pins"]
        self.p["pins"] = ([k for k in pins if k != key] if remove else
                          insert_pin(pins, key, before))
        if self.p["pins"] != pins:
            self.save()
            for bar in self.bars:
                bar.refresh_apps(force=True)

    def reorder(self, key, delta):
        pins = self.p["pins"]
        if key not in pins:
            return
        i = pins.index(key)
        j = i + delta
        if 0 <= j < len(pins):
            pins[j], pins[i] = pins[i], pins[j]
            self.save()
            for bar in self.bars:
                bar.refresh_apps(force=True)

    def settings(self):
        for bar in self.bars:
            bar.close_popup()
        if not self.editor:
            self.editor = Editor(self)
            self.editor.show_all()
        self.editor.present_with_time(Gtk.get_current_event_time())

    @staticmethod
    def settings_command(panel):
        commands = {
            "network": [["nm-connection-editor"], ["systemsettings", "kcm_networkmanagement"],
                        ["gnome-control-center", "network"]],
            "bluetooth": [["blueman-manager"], ["systemsettings", "kcm_bluetooth"],
                          ["gnome-control-center", "bluetooth"]],
            "sound": [["pavucontrol"], ["systemsettings", "kcm_pulseaudio"],
                      ["gnome-control-center", "sound"]]
        }
        desktop = os.environ.get("XDG_CURRENT_DESKTOP", "").lower()
        preferred = ("systemsettings" if "kde" in desktop else
                     "gnome-control-center" if "gnome" in desktop else "")
        options = sorted(commands[panel], key=lambda c: c[0] != preferred)
        return next((cmd for cmd in options if shutil.which(cmd[0])), None)

    def run(self, cmd):
        if not cmd:
            return
        try:
            Gio.Subprocess.new(cmd, Gio.SubprocessFlags.NONE)
        except GLib.Error:
            self.error(self.t("Could not open this item"))

    @staticmethod
    def autostart_path():
        return config_dir().parent / "autostart" / (APP_ID + ".desktop")

    def autostart_on(self):
        path = self.autostart_path()
        try:
            return (not path.is_symlink() and path.is_file() and
                    STARTUP in path.read_text(encoding="utf-8").splitlines())
        except (OSError, ValueError):
            return False

    def autostart(self, on):
        path = self.autostart_path()
        try:
            if on:
                if self.autostart_on():
                    return True
                path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
                # Desktop-entry quoting is distinct from shell quoting.
                target = str(LAUNCHER)
                if any(c in target for c in '\r\n'):
                    return False
                target = "".join(("\\\\" + c if c in '"$' + chr(96) else
                                  "\\\\\\\\" if c == "\\" else "%%" if c == "%" else c)
                                 for c in target)
                with path.open("x", encoding="utf-8") as file:
                    file.write("[Desktop Entry]\nType=Application\nName=Lunokray\n"
                               f'Exec="{target}"\nIcon={APP_ID}\n{STARTUP}\n')
            elif self.autostart_on():
                path.unlink()
            return True
        except (OSError, ValueError):
            return False

    def stop(self):
        if self.stopping:
            return
        self.stopping = True
        for obj, sig in self.signals + self.monitor_signals:
            obj.disconnect(sig)
        for timer in (self.pending, self.reload, self.tick_source):
            if timer:
                GLib.source_remove(timer)
        if self.editor:
            self.editor.destroy()
        if self.warning:
            self.warning.destroy()
        for bar in self.bars:
            bar.destroy()
        self.bars.clear()
        self.devices.stop()
        self.desktop.close()
        Gtk.StyleContext.remove_provider_for_screen(self.screen, self.styles)

    def quit(self):
        self.stop()
        self.application.quit()



class Application(Gtk.Application):
    def __init__(self):
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.HANDLES_COMMAND_LINE)
        self.controller = None
        self.failed = False

    def do_command_line(self, request):
        argv = request.get_arguments()[1:]
        if not self.controller:
            if argv == ["--quit"]:
                return 0
            try:
                self.controller = Controller(self)
            except RuntimeError as err:
                print(f"Lunokray: {err}", file=sys.stderr)
                self.failed = True
                return 1
            self.hold()
            for signum in (signal.SIGTERM, signal.SIGINT):
                GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signum, self.controller.quit)
        elif not argv:
            argv = ["--settings"]
        if argv:
            cmd = argv[-1].removeprefix("--")
            GLib.idle_add(self.controller.command, cmd)
        return 0

    def do_shutdown(self):
        if self.controller:
            self.controller.stop()
        Gtk.Application.do_shutdown(self)


def main(argv):
    GLib.set_prgname("lunokray")
    GLib.set_application_name("Lunokray")
    if not Gtk.init_check()[0]:
        print("Start Lunokray from a Linux desktop session.", file=sys.stderr)
        return 1
    app = Application()
    status = app.run(argv)
    return 1 if app.failed else status
