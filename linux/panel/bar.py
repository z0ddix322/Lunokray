"""A separate dock per monitor, with geometry stable across window events."""
from __future__ import annotations

import datetime
import math
import os

import cairo
from gi.repository import Gdk, Gio, GLib, Gtk

from .catalog import Group, logo_path
from .flyout import Flyout, later
from .i18n import short_day
from .model import metrics
from .view import box, button, clear, label, pack, picture, style

DRAG_ID = "application/x-lunokray-app-id"
INTERNAL = Gtk.TargetEntry.new(DRAG_ID, Gtk.TargetFlags.SAME_APP, 1)
EXTERNAL = Gtk.TargetEntry.new("text/uri-list", Gtk.TargetFlags.OTHER_APP, 2)


class Bar(Gtk.Window):
    def __init__(self, owner, monitor):
        super().__init__(type=Gtk.WindowType.TOPLEVEL)
        self.owner, self.monitor = owner, monitor
        self.t, self.p = owner.t, owner.view
        self.layer = owner.desktop.layer
        self.geometry = monitor.get_geometry()
        self.offset = 0
        self.hover = 0
        self.popup = None
        self.destroyed = self.dragging = False
        self.groups, self.items, self.shapes = [], {}, []
        self.last = self.visible_state = self.previous_actions = self.player_state = None
        self.last_depth = -1
        self.h, self.size, self.step = metrics(self.p, self.geometry.width)
        self.depth = self.h + self.p["bottom"]
        self.set_title("Lunokray")
        self.set_resizable(False)
        self.set_decorated(False)
        self.set_accept_focus(False)
        self.set_focus_on_map(False)
        self.set_skip_pager_hint(True)
        self.set_skip_taskbar_hint(True)
        self.set_type_hint(Gdk.WindowTypeHint.DOCK)
        visual = self.get_screen().get_rgba_visual()
        if visual:
            self.set_visual(visual)
        style(self, "lk-bar", "lk")
        if self.layer:
            api = self.layer
            api.init_for_window(self)
            api.set_namespace(self, "lunokray")
            api.set_monitor(self, monitor)
            api.set_layer(self, api.Layer.TOP)
            api.set_anchor(self, api.Edge.BOTTOM, True)
            api.set_keyboard_mode(self, api.KeyboardMode.NONE)
        else:
            self.stick()
            self.set_keep_above(True)
        self.wrapper = box()
        self.wrapper.set_margin_bottom(self.p["bottom"])
        self.wrapper.set_size_request(-1, self.h)
        self.add(self.wrapper)
        self.strip = pack(self.wrapper, box(False, self.p["gap"]), True)
        self.islands = {}
        for part in self.p["order"]:
            island = pack(self.strip, box(False, 1, "isle", part))
            self.islands[part] = island
            island.set_size_request(-1, self.h)
            island.set_valign(Gtk.Align.CENTER)
        self._buttons()
        self.connect("destroy", self._destroyed)
        self.connect("size-allocate", self._allocated)
        self.connect("map", self._mapped)
        self.connect("button-press-event", self._panel_click)
        self.connect("screen-changed", lambda *_: owner.schedule_displays())
        self.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
        self.refresh_controls(force=True)
        self.clock()
        self.refresh_apps(force=True)
        self.wrapper.show_all()
        self.refresh_visibility()

    def _buttons(self):
        apps = self.islands["apps"]
        system = self.islands["system"]
        media = self.islands["media"]
        clock = self.islands["clock"]
        t = self.t
        self.tool_size = max(15, min(round(self.h * .40), 26))
        self.tool_width = max(self.tool_size + 9, min(self.step, 44))
        self.tile_h = max(24, self.h - 6)
        self.launcher = self.tool(apps, logo_path() or "view-app-grid-symbolic",
                                  "Applications", "launcher", self.tool_size + 4)
        self.search_btn = self.tool(apps, "system-search-symbolic", "Search", "launcher")
        self.spaces_btn = self.tool(apps, "view-grid-symbolic", "Workspaces", "workspaces")
        self.between = pack(apps, Gtk.Separator(orientation=Gtk.Orientation.VERTICAL))
        self.between.set_margin_start(3)
        self.between.set_margin_end(3)
        self.between.set_margin_top(self.h // 4)
        self.between.set_margin_bottom(self.h // 4)
        self.icons = pack(apps, box(False, 1))
        self.drop(apps)
        self.media_row = box(False, 7)
        self.media_button = button(self.media_row, t("Music"), lambda b: self.open(b, "media"))
        self.media_button.set_size_request(-1, self.tile_h)
        self.media_button.set_valign(Gtk.Align.CENTER)
        self.media_button.connect("button-press-event", self._media_click)
        pack(media, self.media_button)
        self.network = self.tool(system, self.network_icon(), "Quick settings", "system")
        self.sound = self.tool(system, "audio-volume-high-symbolic", "Sound", "sound")
        self.sound.add_events(Gdk.EventMask.SCROLL_MASK | Gdk.EventMask.SMOOTH_SCROLL_MASK)
        self.sound.connect("scroll-event", self._volume)
        self.sound.connect("button-press-event", self._sound_click)
        self.battery = pack(system, box(False, 2))
        self.battery.set_margin_end(5)
        self.time_text = label("", "time")
        self.date_text = label("", "dim", "strong")
        line = box(False, 9)
        line.set_margin_start(8)
        line.set_margin_end(8)
        pack(line, self.time_text)
        pack(line, self.date_text)
        self.time_btn = pack(clock, button(line, t("Calendar"), lambda b: self.open(b, "calendar")))
        self.time_btn.set_size_request(-1, self.tile_h)
        self.time_btn.set_valign(Gtk.Align.CENTER)
        for obj in [self.battery, self.search_btn, self.spaces_btn, self.between,
                    self.date_text, media, clock, self.network]:
            obj.set_no_show_all(True)

    def tool(self, parent, image, text, page, size=None):
        icon = picture(image, size or self.tool_size)
        tool = button(icon, self.t(text), lambda b: self.open(b, page), "tool")
        tool.set_size_request(self.tool_width, self.tile_h)
        tool.set_valign(Gtk.Align.CENTER)
        return pack(parent, tool)

    def _panel_click(self, obj, event):
        if event.button == 3:
            self.close_popup()
            self.owner.settings()
            return True
        return False

    def _sound_click(self, obj, event):
        if event.button == 2:
            self.owner.devices.toggle_mute()
            return True
        if event.button == 3:
            self.open(obj, "sound")
            return True
        return False

    def _media_click(self, obj, event):
        if event.button == 2:
            self.owner.devices.media("PlayPause")
            return True
        return False

    def _volume(self, obj, event):
        if event.direction == Gdk.ScrollDirection.SMOOTH:
            _, _, delta = event.get_scroll_deltas()
            if abs(delta) < .02:
                return False
            direction = -1 if delta > 0 else 1
        else:
            direction = 1 if event.direction == Gdk.ScrollDirection.UP else -1
        self.owner.devices.adjust_volume(direction * 4)
        return True

    def network_icon(self):
        kind = self.owner.devices.network
        return {"wifi": "network-wireless-signal-excellent-symbolic",
                "offline": "network-offline-symbolic"}.get(kind, "network-wired-symbolic")

    def network_text(self):
        d = self.owner.devices
        return d.network_name or self.t({"wifi": "Wi-Fi", "offline": "Offline",
                                         "wired": "Wired network"}.get(d.network, "Network"))

    def refresh_controls(self, force=False):
        if self.destroyed:
            return
        d, w = self.owner.devices, self.geometry.width
        level = d.volume or 0
        audio = ("muted" if d.muted or (d.volume is not None and level == 0) else
                 "low" if level < 34 and d.volume is not None else "medium" if level < 67
                 and d.volume is not None else "high")
        self.sound.get_child().set_from_icon_name("audio-volume-" + audio + "-symbolic",
                                                  Gtk.IconSize.BUTTON)
        self.sound.get_child().set_pixel_size(self.tool_size)
        self.sound.set_tooltip_text(self.t("Sound") + (f"  {level}%" if d.volume is not None else ""))
        self.network.get_child().set_from_icon_name(self.network_icon(), Gtk.IconSize.BUTTON)
        self.network.get_child().set_pixel_size(self.tool_size)
        self.network.set_tooltip_text(self.network_text())
        clear(self.battery)
        if d.battery is not None:
            value = max(0, min(d.battery, 100))
            suffix = "-charging" if d.charging else ""
            pack(self.battery, picture(f"battery-level-{value // 10 * 10}{suffix}-symbolic",
                                       self.tool_size, "battery-good-symbolic"))
            pack(self.battery, label(str(value), "strong"))
            self.battery.set_tooltip_text(self.t("Battery") + f"  {value}%")
        self._visible(self.battery, d.battery is not None and w > 580)
        player = d.player
        state = (player, tuple(d.players), d.selected_id)
        compact = w < 880
        if self.player_state != state or force:
            self.player_state = state
            clear(self.media_row)
            if player:
                thumb = picture(player.art or "audio-x-generic-symbolic",
                                min(self.h - 12, 38), "audio-x-generic-symbolic")
                pack(self.media_row, thumb)
                if not compact:
                    info = pack(self.media_row, box(True, 0), True)
                    # Keep a track change from moving the Dock under the pointer.
                    title = pack(info, label(player.title or player.name, "strong", max_chars=19))
                    title.set_width_chars(19)
                    if self.h > 40 and (player.artist or player.album):
                        pack(info, label(player.artist or player.album, "small", "dim", max_chars=19))
                    pack(self.media_row, picture("media-playback-pause-symbolic" if player.playing
                                                 else "media-playback-start-symbolic", 15))
                self.media_button.set_tooltip_text(player.title or player.name)
            else:
                pack(self.media_row, picture("audio-x-generic-symbolic", self.tool_size))
                if not compact:
                    pack(self.media_row, label(self.t("Music"), "strong"))
            self.media_row.set_margin_start(7)
            self.media_row.set_margin_end(7)
            self.media_row.show_all()
            if self.popup and self.popup.page == "media":
                self.popup.update_media()
        if self.popup and hasattr(self.popup, "volume_widgets"):
            mute, scale, display = self.popup.volume_widgets
            if d.volume is not None:
                if round(scale.get_value()) != level:
                    with scale.handler_block(scale.level_handler):
                        scale.set_value(level)
                display.set_text(f"{level}%")
                mute.get_child().set_from_icon_name("audio-volume-muted-symbolic" if d.muted
                                                    else "audio-volume-high-symbolic", Gtk.IconSize.BUTTON)
                mute.set_tooltip_text(self.t("Unmute" if d.muted else "Mute"))
        self._visible(self.islands["media"], self.p["media"] and w >= 605)
        self._visible(self.islands["clock"], w >= 355)
        self._visible(self.date_text, w > 720)
        self._visible(self.network, w >= 390)
        self._visible(self.spaces_btn, w >= 675)
        self._visible(self.search_btn, w > 515)
        if not force:
            self.refresh_apps()

    @staticmethod
    def _visible(widget, visible):
        if visible:
            widget.show()
            if isinstance(widget, Gtk.Container):
                for child in widget.get_children():
                    child.show_all()
        else:
            widget.hide()

    def clock(self):
        now = datetime.datetime.now()
        template = "%H:%M" if self.p["clock24"] else "%I:%M"
        if self.p["seconds"]:
            template += ":%S"
        if not self.p["clock24"]:
            template += " %p"
        self.time_text.set_text(now.strftime(template))
        self.date_text.set_text(short_day(now, self.p["language"]))

    def refresh_apps(self, force=False):
        if self.destroyed or self.dragging:
            return
        self.groups = self.owner.catalog.groups(self.owner.p["pins"], self.owner.desktop.tasks)
        extras = [v for k, v in self.islands.items() if k != "apps" and v.get_visible()]
        budget = self.geometry.width - 35 - sum(
            island.get_preferred_width()[1] + self.p["gap"] for island in extras)
        budget -= self.tool_width * (1 + self.spaces_btn.get_visible() + self.search_btn.get_visible())
        capacity = max(1, (budget - 15) // (self.step + 1))
        take = capacity if len(self.groups) <= capacity else max(0, capacity - 1)
        groups = self.groups[:take]
        signature = tuple((group.key, group.name) for group in groups), len(self.groups) > take
        if not force and self.previous_actions == signature:
            for group in groups:
                self.indicate(group)
            if self.popup and self.popup.page in {"context", "windows"}:
                current = self.find(self.popup.group_key)
                if self.popup.task_ids and (not current or
                                            self.popup.task_ids != [w.key for w in current.windows]):
                    self.close_popup()
            return
        self.previous_actions = signature
        if self.popup and self.popup.page in {"context", "windows", "more"}:
            self.close_popup()
        self.cancel_hover()
        clear(self.icons)
        self.items.clear()
        for group in groups:
            btn = self.app_button(group)
            self.items[group.key] = btn
            pack(self.icons, btn)
            self.indicate(group)
        if len(self.groups) > take:
            self.tool(self.icons, "view-more-horizontal-symbolic", "More apps", "more")
        self.icons.show_all()
        self._visible(self.between, bool(self.groups))

    def app_button(self, group):
        icon = group.entry.icon() if group.entry else None
        if icon is None and group.windows:
            icon = group.windows[0].icon(self.size, self.monitor.get_scale_factor())
        # The marker is overlaid, so activating or closing a window never moves the row.
        overlay = Gtk.Overlay()
        icon_view = picture(icon, self.size)
        overlay.add(icon_view)
        marker = box(False, 0, "marker")
        marker.set_halign(Gtk.Align.CENTER)
        marker.set_valign(Gtk.Align.END)
        marker.set_size_request(5, 3)
        overlay.add_overlay(marker)
        overlay.set_overlay_pass_through(marker, True)
        widget = button(overlay, "", lambda b: self.select(b, group.key), "dock")
        widget.get_accessible().set_name(group.name)
        widget.set_size_request(self.step, self.tile_h)
        widget.set_valign(Gtk.Align.CENTER)
        widget.marker = marker
        widget.connect("button-press-event", self._app_press, group.key)
        widget.connect("enter-notify-event", self._app_hover, group.key)
        widget.connect("leave-notify-event", self._app_leave)
        widget.connect("key-press-event", self._app_key, group.key)
        if group.entry:
            self.drag(widget, group.key)
            self.drop(widget, group.key)
        return widget

    def indicate(self, group):
        widget = self.items.get(group.key)
        if not widget:
            return
        active = any(win.active for win in group.windows)
        ctx = widget.marker.get_style_context()
        for name, enabled in [("open", bool(group.windows)), ("active", active)]:
            (ctx.add_class if enabled else ctx.remove_class)(name)
        widget.marker.set_size_request(18 if active else 11 if len(group.windows) > 1 else 5, 3)
        widget.set_tooltip_text(None if group.windows and self.p["previews"] else group.name)

    def find(self, key):
        return next((g for g in self.groups if g.key == key), None)

    def select(self, widget, key):
        if not self.dragging:
            group = self.find(key)
            if group:
                self.switch(widget, group)

    def switch(self, widget, group):
        self.cancel_hover()
        if len(group.windows) > 1:
            self.open(widget, "windows", group)
        else:
            self.close_popup()
            if group.windows:
                group.windows[0].act("toggle")
            elif group.entry:
                self.owner.launch(group.entry)

    def _app_press(self, obj, event, key):
        group = self.find(key)
        if not group:
            return False
        if event.button == 3:
            if event.type == Gdk.EventType.BUTTON_PRESS:
                self.open(obj, "context", group)
            return True
        if event.button == 2:
            self.close_popup()
            if group.entry:
                self.owner.launch(group.entry)
            return True
        return False

    def _app_key(self, widget, event, key):
        if event.state & Gdk.ModifierType.SHIFT_MASK:
            if event.keyval == Gdk.KEY_F10:
                group = self.find(key)
                if group:
                    self.open(widget, "context", group)
                return True
            if (event.state & Gdk.ModifierType.MOD1_MASK and
                    event.keyval in (Gdk.KEY_Left, Gdk.KEY_Right)):
                self.owner.reorder(key, -1 if event.keyval == Gdk.KEY_Left else 1)
                return True
        return False

    def _app_hover(self, widget, event, key):
        if (event.detail == Gdk.NotifyType.INFERIOR or self.dragging or not self.p["previews"]
                or event.state & Gdk.ModifierType.BUTTON1_MASK):
            return False
        self.cancel_hover()
        if self.popup:
            if not self.popup.hover:
                return False
            if self.popup.anchor == widget:
                self.popup.hold()
                return False
        group = self.find(key)
        if not group or not group.windows:
            return False

        def peek():
            self.hover = 0
            current = self.find(key)
            if (current and current.windows and not self.dragging and self.get_visible()
                    and self.items.get(key) is widget and not self.owner.busy()):
                self.open(widget, "windows", current, hover=True)

        self.hover = later(270, peek)
        return False

    def _app_leave(self, obj, event):
        if event.detail != Gdk.NotifyType.INFERIOR:
            self.cancel_hover()
            if self.popup and self.popup.hover:
                self.popup.dismiss_later()
        return False

    def cancel_hover(self):
        if self.hover:
            GLib.source_remove(self.hover)
            self.hover = 0

    def close_popup(self):
        self.cancel_hover()
        if self.popup:
            self.popup.destroy()

    def open(self, anchor, page, group=None, force=False, hover=False, selected=1):
        if self.destroyed or self.dragging or not anchor.get_parent():
            return
        prev = self.popup
        toggle = (not force and prev and prev.page == page and prev.anchor == anchor
                  and prev.hover == hover)
        for bar in self.owner.bars:
            bar.close_popup()
        if toggle:
            return
        if page == "settings":
            self.owner.settings()
            return
        part = {"calendar": "clock", "system": "system", "sound": "system",
                "media": "media"}.get(page, "apps")
        win = self.popup = Flyout(self, anchor, page, part, hover)
        win.group_key = group.key if group else None
        win.task_ids = [w.key for w in group.windows] if group else []
        if page in {"context", "windows"}:
            getattr(win, page)(group)
        elif page == "workspaces":
            win.workspaces(selected)
        elif page == "more":
            win.more(self.groups)
        else:
            getattr(win, page)()
        win.show_panel()

    def launcher_actions(self, widget, entry, popup):
        def menu():
            group = self.find(entry.key) or Group(entry.key, entry.name, entry, [])
            self.open(self.launcher, "context", group)

        def pressed(obj, event):
            if event.button == 3:
                menu()
                return True
            return False

        widget.connect("button-press-event", pressed)
        widget.connect("popup-menu", lambda *_: menu() or True)
        self.drag(widget, entry.key)

    def drag(self, widget, key):
        widget.drag_source_set(Gdk.ModifierType.BUTTON1_MASK, [INTERNAL],
                               Gdk.DragAction.MOVE | Gdk.DragAction.COPY)
        entry = self.owner.catalog.apps.get(key)
        if entry and entry.icon():
            widget.drag_source_set_icon_gicon(entry.icon())

        def begin(obj, ctx):
            self.dragging = True
            self.cancel_hover()
            if self.popup and self.popup.hover:
                self.close_popup()

        def end(obj, ctx):
            self.dragging = False
            self.refresh_apps()

        def provide(obj, ctx, data, info, timestamp):
            data.set(Gdk.Atom.intern(DRAG_ID, False), 8, key.encode("utf-8"))

        widget.connect("drag-begin", begin)
        widget.connect("drag-data-get", provide)
        widget.connect("drag-end", end)

    def drop(self, widget, before=None):
        widget.drag_dest_set(Gtk.DestDefaults.MOTION | Gtk.DestDefaults.DROP,
                             [INTERNAL, EXTERNAL], Gdk.DragAction.MOVE | Gdk.DragAction.COPY)
        widget.connect("drag-motion", lambda obj, *_: obj.get_style_context().add_class("drop") or False)
        widget.connect("drag-leave", lambda obj, *_: obj.get_style_context().remove_class("drop"))

        def received(obj, ctx, x, y, data, info, timestamp):
            ids = []
            if info == 1:
                key = (data.get_data() or b"").decode("utf-8", "replace")
                if key in self.owner.catalog.apps:
                    ids.append(key)
            elif info == 2:
                for uri in (data.get_uris() or [])[:16]:
                    path = Gio.File.new_for_uri(uri).get_path()
                    if path and path.endswith(".desktop"):
                        key = self.owner.catalog.paths.get(os.path.realpath(path))
                        if key and key not in ids:
                            ids.append(key)
            # Never ask a file manager to delete the dragged shortcut.
            Gtk.drag_finish(ctx, bool(ids), False, timestamp)
            if ids:
                def finish():
                    if not self.destroyed:
                        self.dragging = False
                        self.close_popup()
                        for key in ids:
                            self.owner.pin(key, before)
                    return False
                GLib.idle_add(finish)

        widget.connect("drag-data-received", received)

    def _mapped(self, *args):
        self.last_depth = -1
        self._allocated(self, self.get_allocation())

    def _allocated(self, widget, allocation):
        if self.destroyed:
            return
        rect = self.geometry
        self.offset = max(0, (rect.width - allocation.width) // 2)
        depth = allocation.height if self.p["reserve"] else 0
        self.depth = allocation.height
        if self.layer:
            if self.last_depth != depth:
                self.layer.set_exclusive_zone(self, depth)
                self.last_depth = depth
        else:
            pos = (rect.x + self.offset, rect.y + rect.height - allocation.height)
            if self.last != pos:
                self.move(*pos)
                self.last = pos
            if self.get_mapped() and self.last_depth != depth and self.owner.desktop.x11:
                self.owner.desktop.x11.reserve(self, rect, depth)
                self.last_depth = depth
        if self.popup:
            self.popup._position(self.popup, self.popup.get_allocation())
        if self.get_realized():
            self._shape()

    def _shape(self):
        # The bottom margin, rounded corners and gaps must pass clicks through.
        windows = self.get_window()
        if not windows:
            return
        shapes = []
        for island in self.islands.values():
            if not island.get_visible():
                continue
            origin = island.translate_coordinates(self, 0, 0)
            if origin:
                shapes.append((*origin, island.get_allocated_width(), island.get_allocated_height()))
        if shapes == self.shapes or not shapes:
            return
        self.shapes = shapes
        region = cairo.Region()
        for x, y, w, h in shapes:
            r = min(w, h) / 2
            for i in range(h):
                dy = max(0, r - min(i + .5, h - i - .5))
                inset = max(0, int(r - math.sqrt(max(0, r*r - dy*dy))))
                region.union(cairo.RectangleInt(x + inset, y + i, max(1, w - 2*inset), 1))
        windows.input_shape_combine_region(region, 0, 0)
        if not self.layer and not self.get_screen().is_composited():
            windows.shape_combine_region(region, 0, 0)

    def refresh_visibility(self):
        visible = not (self.p["fullscreen"] and self.owner.desktop.fullscreen(self.monitor))
        if self.destroyed or self.visible_state == visible:
            return
        self.visible_state = visible
        if not visible:
            self.close_popup()
            self.hide()
        else:
            if not self.layer:
                rect = self.geometry
                req = self.wrapper.get_preferred_size()[1]
                self.move(rect.x + max(0, (rect.width - req.width)//2),
                          rect.y + rect.height - req.height)
            self.show()

    def _destroyed(self, *args):
        self.destroyed = True
        self.close_popup()
