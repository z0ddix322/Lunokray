"""Window tracking and taskbar placement. No polling of window titles."""
from __future__ import annotations

import logging
import os
import sys
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk

from .model import workarea


def is_wayland():
    return "wayland" in type(Gdk.Display.get_default()).__name__.lower()


def setup_layer():
    if not is_wayland():
        return None
    try:
        gi.require_version("GtkLayerShell", "0.1")
        from gi.repository import GtkLayerShell as layer
        if layer.is_supported():
            return layer
    except (ImportError, ValueError):
        pass
    raise RuntimeError("This compositor does not provide layer-shell. For GNOME, use the "
                       "included GNOME Shell extension. No desktop settings were changed.")


def now():
    return Gtk.get_current_event_time() or int(time.monotonic() * 1000) % (1 << 32)


class X11:
    """EWMH, optional shortcuts and opt-in XComposite window thumbnails."""

    def __init__(self, callback):
        from Xlib import X, XK, display, error
        from Xlib.ext import composite  # register Composite with python-xlib
        self.x, self.errors, self.callback = X, error, callback
        self.connection = d = display.Display()
        self.root = d.screen().root
        self.composite = d.has_extension(composite.extname)
        if self.composite:
            d.composite_query_version()
        self.shortcuts = {}
        for name, operation in [("space", "launcher"), ("comma", "settings"),
                                ("F12", "quit")]:
            code = d.keysym_to_keycode(XK.string_to_keysym(name))
            if not code:
                continue
            for extra in [0, X.LockMask, X.Mod2Mask, X.LockMask | X.Mod2Mask]:
                mask = X.ControlMask | X.Mod1Mask | extra
                problem = error.CatchError(error.BadAccess)
                self.root.grab_key(code, mask, False, X.GrabModeAsync, X.GrabModeAsync,
                                   onerror=problem)
                d.sync()
                if not problem.get_error():
                    self.shortcuts[(code, mask)] = operation
        self.source = GLib.io_add_watch(d.fileno(), GLib.PRIORITY_DEFAULT,
                                        GLib.IO_IN | GLib.IO_HUP, self._watch)

    def _watch(self, fd, condition):
        if condition & GLib.IO_HUP:
            self.source = 0
            return False
        while self.connection.pending_events():
            event = self.connection.next_event()
            if event.type == self.x.KeyPress:
                key = self.shortcuts.get((event.detail, event.state & 255))
                if key:
                    self.callback(key)
        return True

    def reserve(self, window, geometry, depth):
        from Xlib import Xatom
        d = self.connection
        xwindow = d.create_resource_object("window", window.get_window().get_xid())
        scale = max(window.get_scale_factor(), 1)
        screen_height = self.root.get_geometry().height // scale
        values = workarea(geometry.x, geometry.y, geometry.width, geometry.height,
                          screen_height, depth, scale)
        for key, data in [("_NET_WM_STRUT_PARTIAL", values), ("_NET_WM_STRUT", values[:4])]:
            atom = d.intern_atom(key)
            if values[3]:
                xwindow.change_property(atom, Xatom.CARDINAL, 32, data)
            else:
                xwindow.delete_property(atom)
        d.flush()

    def thumbnail(self, ident, maximum):
        # Only the selected window's own backing pixmap. Never read
        # the root window or a desktop rectangle containing unrelated apps.
        import cairo
        if not self.composite or sys.byteorder != "little":
            return None
        d = self.connection
        from Xlib.ext import composite
        pix = None
        owned_redirect = False
        try:
            item = d.create_resource_object("window", ident)
            if item.id == self.root.id:
                return None
            # Reparenting WMs usually composite the frame but not the client.
            # Request a private automatic redirection while copying this client.
            err = self.errors.CatchError()
            item.composite_redirect_window(composite.RedirectAutomatic, onerror=err)
            d.sync()
            owned_redirect = err.get_error() is None
            err = self.errors.CatchError()
            pix = item.composite_name_window_pixmap(onerror=err)
            d.sync()
            if err.get_error():
                pix = None
                return None
            g = pix.get_geometry()
            w, h = g.width, g.height
            if (g.depth not in (24, 32) or min(w, h) <= 0 or w * h > 8_500_000
                    or d.screen().root_depth != 24):
                return None
            data = pix.get_image(0, 0, w, h, self.x.ZPixmap, 0xffffffff).data
            if len(data) != w * h * 4:
                return None
            src = cairo.ImageSurface.create_for_data(bytearray(data), cairo.FORMAT_RGB24,
                                                     w, h, 4 * w)
            scale = min(maximum / w, (maximum * 0.6) / h, 1)
            mw, mh = max(1, round(w * scale)), max(1, round(h * scale))
            thumb = cairo.ImageSurface(cairo.FORMAT_RGB24, mw, mh)
            cr = cairo.Context(thumb)
            cr.scale(scale, scale)
            cr.set_source_surface(src, 0, 0)
            cr.get_source().set_filter(cairo.FILTER_GOOD)
            cr.paint()
            return Gdk.pixbuf_get_from_surface(thumb, 0, 0, mw, mh)
        except (self.errors.XError, ValueError, AttributeError, cairo.Error):
            return None
        finally:
            if pix is not None:
                pix.free()
            if owned_redirect:
                item.composite_unredirect_window(composite.RedirectAutomatic,
                                                 onerror=self.errors.CatchError())
                d.flush()

    def close(self):
        if self.source:
            GLib.source_remove(self.source)
            self.source = 0
        self.connection.close()


class Window:
    def __init__(self, obj, wayland):
        self.obj = obj
        self.wl = wayland
        self.key = id(obj) if wayland else obj.get_xid()
        self.title = obj.get_name() or ""
        self.active = obj.is_active()
        self.minimized = obj.is_minimized()
        self.maximized = obj.is_maximized()
        self.fullscreen = obj.is_fullscreen()
        self.can_minimize = self.can_maximize = True
        self.tiled = False
        if wayland:
            from gi.repository import Libxfce4windowing as Xfw
            caps = obj.get_capabilities()
            flag = Xfw.WindowCapabilities
            self.tiled = ("sway" in os.environ.get("XDG_CURRENT_DESKTOP", "").lower() or
                          bool(os.environ.get("SWAYSOCK")))
            # Sway acknowledges the protocol requests without implementing them.
            self.can_minimize = not self.tiled and bool(caps & flag.CAN_MINIMIZE)
            self.can_maximize = not self.tiled and bool(caps & (
                flag.CAN_UNMAXIMIZE if self.maximized else flag.CAN_MAXIMIZE))
            app = obj.get_application()
            self.classes = [*(obj.get_class_ids() or []),
                            app.get_class_id() if app else ""]
            self.label = (app.get_name() if app else None) or self.title
            self.monitors = [m.get_gdk_monitor() for m in obj.get_monitors() or []]
        else:
            group = obj.get_class_group()
            self.classes = [obj.get_class_group_name(), obj.get_class_instance_name()]
            self.label = (group.get_name() if group else None) or self.title
            x, y, w, h = obj.get_geometry()
            display = Gdk.Display.get_default()
            scale = max(Gdk.Screen.get_default().get_root_window().get_scale_factor(), 1)
            self.monitors = [display.get_monitor_at_point((x + w // 2) // scale,
                                                          (y + h // 2) // scale)]
        self.classes = [c for c in self.classes if c]

    def icon(self, size, scale):
        return self.obj.get_icon(size, scale) if self.wl else self.obj.get_icon()

    def act(self, action):
        obj = self.obj
        if action == "toggle":
            action = "minimize" if self.active and not self.minimized and self.can_minimize else "activate"
        try:
            if action == "close":
                obj.close(now())
            elif action == "fullscreen":
                obj.set_fullscreen(not obj.is_fullscreen())
            elif action == "maximize" and self.can_maximize:
                if self.wl:
                    obj.set_maximized(not obj.is_maximized())
                elif obj.is_maximized():
                    obj.unmaximize()
                else:
                    obj.maximize()
            elif action == "minimize":
                obj.set_minimized(True) if self.wl else obj.minimize()
            elif self.wl:
                if obj.is_minimized():
                    obj.set_minimized(False)
                seats = obj.get_screen().get_seats()
                if seats:
                    obj.activate(seats[0], now())
            else:
                ws = obj.get_workspace()
                if ws and ws != obj.get_screen().get_active_workspace():
                    ws.activate(now())
                if obj.is_minimized():
                    obj.unminimize(now())
                obj.activate(now())
        except (TypeError, AttributeError, RuntimeError, GLib.Error):
            logging.warning("The compositor could not complete the window action")


class Desktop:
    def __init__(self, on_change, shortcut):
        self.layer = setup_layer()
        self.on_change = on_change
        self.signals = []
        self.watchers = {}
        self.source = 0
        self.x11 = self.screen = self.kde = None
        self.tasks = []
        self.mode = "launcher"
        if self.layer:
            from .kde import KWin
            self.kde = KWin.try_start(self.queue)
            if self.kde is not None:
                self.mode = "kwin"
                self._read()
                return
            try:
                gi.require_version("Libxfce4windowing", "0.0")
                from gi.repository import Libxfce4windowing as Xfw
                self.screen = Xfw.Screen.get_default()
                self.mode = "xfw"
            except (ValueError, ImportError, GLib.Error):
                logging.warning("Install libxfce4windowing for Wayland window controls")
        else:
            try:
                from gi.repository import GdkX11
                gi.require_version("Wnck", "3.0")
                from gi.repository import Wnck
                Wnck.set_default_icon_size(64)
                self.screen = Wnck.Screen.get_default()
                self.screen.force_update()
                self.mode = "wnck"
            except (ImportError, ValueError, AttributeError):
                logging.warning("Install the Wnck 3 introspection package for window controls")
            try:
                self.x11 = X11(shortcut)
            except (ImportError, OSError):
                logging.warning("Install python3-xlib for work area and shortcuts")
        if self.screen:
            for key in ["window-opened", "window-closed", "active-window-changed",
                        "active-workspace-changed", "window-stacking-changed"]:
                try:
                    self.signals.append(self.screen.connect(key, self.queue))
                except TypeError:
                    pass
            self._read()

    def queue(self, *args):
        if not self.source:
            self.source = GLib.timeout_add(45, self._update)

    def _update(self):
        self.source = 0
        self._read()
        self.on_change()
        return False

    def _read(self):
        if self.kde is not None:
            self.tasks = self.kde.windows()
            return
        objects = self.screen.get_windows() or []
        for obj in list(self.watchers):
            if obj not in objects:
                for signal in self.watchers.pop(obj):
                    obj.disconnect(signal)
        tasks = []
        for obj in objects:
            if obj not in self.watchers:
                self.watchers[obj] = []
                for key in ["name-changed", "state-changed", "geometry-changed",
                            "icon-changed", "class-changed", "monitors-changed"]:
                    try:
                        self.watchers[obj].append(obj.connect(key, self.queue))
                    except TypeError:
                        pass
            if obj.is_skip_tasklist() or (not self.layer and obj.get_pid() == os.getpid()):
                continue
            job = Window(obj, bool(self.layer))
            if any(k.lower() in {"lunokray", "io.github.z0ddix322.lunokray"}
                   for k in job.classes):
                continue
            tasks.append(job)
        self.tasks = tasks

    def fullscreen(self, monitor):
        for task in self.tasks:
            if task.minimized or not task.active or (task.monitors and monitor not in task.monitors):
                continue
            if task.fullscreen:
                return True
            if not self.layer and not task.maximized:
                mx = monitor.get_geometry()
                scale = monitor.get_scale_factor()
                x, y, w, h = task.obj.get_geometry()
                if (abs(x - mx.x * scale) <= 1 and abs(y - mx.y * scale) <= 1 and
                        abs(w - mx.width * scale) <= 2 and abs(h - mx.height * scale) <= 2):
                    return True
        return False

    def close(self):
        if self.source:
            GLib.source_remove(self.source)
        for obj, signals in self.watchers.items():
            for sig in signals:
                obj.disconnect(sig)
        for sig in self.signals:
            self.screen.disconnect(sig)
        self.watchers.clear()
        if self.kde is not None:
            self.kde.close()
        if self.x11:
            self.x11.close()
