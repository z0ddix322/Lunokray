"""Anchored flyouts. A bar owns at most one flyout per display."""
from __future__ import annotations

import datetime

from gi.repository import Gdk, GLib, Gtk

from .model import language

from .catalog import FileQuery
from .view import box, button, clear, glyph, label, pack, picture, row, scroll, style, wrap


def later(delay, fn):
    def invoke():
        fn()
        return False
    return GLib.timeout_add(delay, invoke)


class Flyout(Gtk.Window):
    def __init__(self, bar, anchor, page, part, hover=False):
        super().__init__(type=Gtk.WindowType.POPUP if hover and not bar.layer
                         else Gtk.WindowType.TOPLEVEL)
        self.bar, self.owner, self.t = bar, bar.owner, bar.t
        self.anchor, self.page, self.hover = anchor, page, hover
        self.monitor = bar.monitor
        self.geometry = self.monitor.get_geometry()
        self.layer = bar.layer
        self.source = self.focus_delay = self.dismissing = 0
        self.destroyed = False
        self.disposers = []
        self.focus_item = None
        self.content_width = max(216, min(330, self.geometry.width - 56))
        self.content_height = max(140, min(435, self.geometry.height - bar.depth - 155))
        self.set_title("Lunokray")
        self.set_decorated(False)
        self.set_resizable(False)
        self.set_skip_taskbar_hint(True)
        self.set_skip_pager_hint(True)
        self.set_accept_focus(not hover)
        self.set_focus_on_map(not hover)
        self.set_type_hint(Gdk.WindowTypeHint.UTILITY)
        self.set_keep_above(True)
        self.set_transient_for(bar)
        visual = self.get_screen().get_rgba_visual()
        if visual:
            self.set_visual(visual)
        style(self, "lk-popup", "lk")
        self.sheet = style(box(True, 9), "sheet", part)
        self.sheet.set_size_request(self.content_width, -1)
        self.add(self.sheet)
        if self.layer:
            api = self.layer
            api.init_for_window(self)
            api.set_namespace(self, "lunokray-flyout")
            api.set_monitor(self, self.monitor)
            api.set_layer(self, api.Layer.OVERLAY)
            api.set_anchor(self, api.Edge.BOTTOM, True)
            api.set_anchor(self, api.Edge.LEFT, True)
            api.set_exclusive_zone(self, -1)
            api.set_keyboard_mode(self, api.KeyboardMode.NONE if hover else api.KeyboardMode.ON_DEMAND)
        self.connect("destroy", self._gone)
        self.connect("key-press-event", self._key)
        self.connect("size-allocate", self._position)
        self.connect("focus-out-event", self._lost_focus)
        self.connect("focus-in-event", self._got_focus)
        self.connect("enter-notify-event", self._entered)
        self.connect("leave-notify-event", self._left)
        self._positioned = None
        self.entered = False

    def _position(self, widget, allocation):
        if self.destroyed or not self.anchor.get_parent():
            return
        loc = self.anchor.translate_coordinates(self.bar, 0, 0)
        if not loc:
            return
        rect = self.geometry
        mid = self.bar.offset + loc[0] + self.anchor.get_allocated_width() // 2
        left = min(rect.width - allocation.width - 6, max(6, mid - allocation.width // 2))
        left = max(0, left)
        bottom = self.bar.depth + 8
        pos = (left, bottom, allocation.height)
        if self._positioned == pos:
            return
        self._positioned = pos
        if self.layer:
            self.layer.set_margin(self, self.layer.Edge.LEFT, left)
            self.layer.set_margin(self, self.layer.Edge.BOTTOM, bottom)
        else:
            self.move(rect.x + left, max(rect.y + 5, rect.y + rect.height - bottom - allocation.height))

    def show_panel(self):
        if self.destroyed:
            return
        self.show_all()
        if not self.hover:
            if not self.layer:
                self.present_with_time(Gtk.get_current_event_time())
            if self.focus_item:
                self.focus_item.grab_focus()
        if self.owner.p["animations"] and self.get_screen().is_composited():
            self.set_opacity(0.35)
            start = GLib.get_monotonic_time()

            def frame():
                x = min(1.0, (GLib.get_monotonic_time() - start) / 125000)
                self.set_opacity(1 - 0.65 * (1 - x)**3)
                if x >= 1:
                    self.source = 0
                return x < 1

            self.source = GLib.timeout_add(16, frame)

    def finish(self, fn=None):
        self.destroy()
        if fn:
            fn()

    def _gone(self, *args):
        if self.destroyed:
            return
        self.destroyed = True
        if self.bar.popup is self:
            self.bar.popup = None
        for timer in (self.source, self.focus_delay, self.dismissing):
            if timer:
                GLib.source_remove(timer)
        for cleanup in self.disposers:
            cleanup()

    def _key(self, obj, event):
        if event.keyval == Gdk.KEY_Escape:
            self.destroy()
            return True
        return False

    def _entered(self, *args):
        self.entered = True
        self.hold()

    def _left(self, obj, event):
        if event.detail == Gdk.NotifyType.INFERIOR:
            return
        self.entered = False
        if self.hover:
            self.dismiss_later()
        elif self.layer and not self.is_active():
            self.dismiss_later(1800)

    def hold(self):
        if self.dismissing:
            GLib.source_remove(self.dismissing)
            self.dismissing = 0

    def dismiss_later(self, delay=310):
        self.hold()

        def run():
            self.dismissing = 0
            if not self.entered:
                self.destroy()

        self.dismissing = later(delay, run)

    def _got_focus(self, *args):
        if self.focus_delay:
            GLib.source_remove(self.focus_delay)
            self.focus_delay = 0

    def _lost_focus(self, *args):
        if self.hover or self.focus_delay:
            return

        def check():
            self.focus_delay = 0
            if not self.is_active() and not any(w.get_transient_for() == self and w.get_visible()
                                                for w in Gtk.Window.list_toplevels()):
                self.destroy()

        self.focus_delay = later(125, check)

    def heading(self, text, back=None):
        head = pack(self.sheet, box(False, 6))
        if back:
            pack(head, glyph("go-previous-symbolic", self.t("Back"), lambda b: back(), 16))
        pack(head, label(text, "heading", max_chars=29), True)
        pack(head, glyph("window-close-symbolic", self.t("Close"), lambda b: self.destroy(), 15))
        return head

    def launcher(self):
        t = self.t
        self.heading(t("Applications"))
        field = Gtk.SearchEntry()
        field.set_placeholder_text(t("Browse apps and files"))
        field.set_max_length(256)
        self.focus_item = pack(self.sheet, field)
        results = box(True, 2)
        viewport = scroll(results, min(365, self.content_height - 40), self.content_width - 12)
        pack(self.sheet, viewport)
        footer = pack(self.sheet, box(False, 6))
        for title, symbol, page in [("Workspaces", "view-grid-symbolic", "workspaces"),
                                    ("Settings", "emblem-system-symbolic", "settings")]:
            line = box(False, 6)
            pack(line, picture(symbol, 15))
            pack(line, label(t(title), "small", "strong", max_chars=21))
            pack(footer, button(line, t(title), lambda b, key=page: self.bar.open(self.anchor, key),
                                "smallaction"), True)
        files = FileQuery()
        self.disposers.append(files.cancel)
        buttons = []

        def search():
            text = field.get_text().strip()
            files.cancel()
            clear(results)
            buttons.clear()
            viewport.get_vadjustment().set_value(0)
            entries = self.owner.catalog.search(text)
            if text:
                body = pack(results, box(True, 2))
                for app in entries[:12]:
                    widget = row(app.name, app.icon() or "application-x-executable-symbolic",
                                 lambda b, a=app: self.finish(lambda: self.owner.launch(a)))
                    buttons.append(pack(body, widget))
                    self.bar.launcher_actions(widget, app, self)
            else:
                pins = [self.owner.catalog.apps[k] for k in self.owner.p["pins"]
                        if k in self.owner.catalog.apps]
                seen = set()
                for subtitle, apps in [("Pinned", pins), ("Applications", entries)]:
                    choices = [item for item in apps if item.key not in seen]
                    if not choices:
                        continue
                    pack(results, label(t(subtitle), "dim", "small", "strong"))
                    grid = pack(results, Gtk.Grid(column_spacing=3, row_spacing=3,
                                                  column_homogeneous=True))
                    cols = 4 if self.content_width >= 300 else 3
                    for i, app in enumerate(choices):
                        seen.add(app.key)
                        cell = box(True, 4)
                        pack(cell, picture(app.icon(), 32))
                        pack(cell, label(app.name, "small", max_chars=8, align=0.5))
                        widget = button(cell, app.name,
                                        lambda b, a=app: self.finish(lambda: self.owner.launch(a)),
                                        "app-tile")
                        widget.set_size_request(65, 68)
                        grid.attach(widget, i % cols, i // cols, 1, 1)
                        self.bar.launcher_actions(widget, app, self)
                        buttons.append(widget)
            if self.owner.p["files"] and (len(text) >= 2 or (text and ord(text[0]) > 4096)):
                note = pack(results, label(t("Searching…"), "dim", "small"))
                matches = pack(results, box(True, 1))

                def add_files(rows):
                    if self.destroyed or field.get_text().strip() != text:
                        return
                    if rows is None:
                        note.set_text(t("Search tool unavailable"))
                    elif not rows:
                        note.set_text("" if buttons else t("No matches"))
                    else:
                        note.set_text(t("Files"))
                        for hit in rows:
                            path = hit["path"]
                            line = pack(matches, box(False, 1))
                            item = row(GLib.path_get_basename(path),
                                       "folder-symbolic" if hit["directory"] else "text-x-generic-symbolic",
                                       lambda b, p=path: self.finish(lambda: self.owner.open_file(p)),
                                       GLib.path_get_dirname(path))
                            buttons.append(pack(line, item, True))
                            pack(line, glyph("folder-open-symbolic", t("Open containing folder"),
                                             lambda b, p=path: self.finish(
                                                 lambda: self.owner.open_file(p, True)), 16))
                        matches.show_all()

                files.start(text, self.owner.p["home_only"], add_files)
            elif not buttons:
                pack(results, label(t("No matches"), "dim"))
            results.show_all()

        def on_key(obj, event):
            if buttons and event.keyval == Gdk.KEY_Down:
                buttons[0].grab_focus()
                return True
            return False

        field.connect("key-press-event", on_key)
        field.connect("activate", lambda e: buttons[0].clicked() if buttons else None)
        field.connect("search-changed", lambda e: search())
        field.connect("stop-search", lambda e: self.destroy())
        search()

    def context(self, group):
        t, entry = self.t, group.entry
        self.heading(group.name)
        rows = box(True, 2)
        if entry:
            title = "New window" if group.windows else "Open"
            pack(rows, row(t(title), entry.icon(), lambda b: self.finish(
                lambda: self.owner.launch(entry))))
            for action in (entry.info.list_actions() or [])[:4]:
                text = entry.info.get_action_name(action)
                if text and text != t(title):
                    pack(rows, row(text, "go-next-symbolic", lambda b, a=action: self.finish(
                        lambda: self.owner.launch(entry, a))))
            pinned = group.key in self.owner.p["pins"]
            pack(rows, row(t("Unpin" if pinned else "Pin to taskbar"),
                           "starred-symbolic" if pinned else "non-starred-symbolic",
                           lambda b: self.finish(lambda: self.owner.pin(entry.key, remove=pinned))))
            if pinned:
                line = pack(rows, box(False, 5))
                pins = self.owner.p["pins"]
                for sym, text, direction in [("go-previous-symbolic", "Move left", -1),
                                              ("go-next-symbolic", "Move right", 1)]:
                    move = row(t(text), sym, lambda b, dx=direction: self.finish(
                        lambda: self.owner.reorder(entry.key, dx)))
                    move.set_sensitive(0 <= pins.index(entry.key) + direction < len(pins))
                    pack(line, move, True)
        for task in group.windows[:6]:
            self.window_line(rows, task)
        if len(group.windows) > 6:
            pack(rows, row(t("Show all"), "view-grid-symbolic",
                           lambda b: self.bar.open(self.anchor, "windows", group, force=True)))

        rows.show_all()
        height = rows.get_preferred_height()[1]
        pack(self.sheet, scroll(rows, min(self.content_height, height))
             if height > self.content_height else rows)

    def window_line(self, target, task):
        line = pack(target, box(False, 1))
        pack(line, button(label(task.title, "strong", max_chars=23), task.title,
                          lambda b: self.finish(lambda: task.act("activate")), "row"), True)
        for action, icon, key in [
                ("minimize", "window-minimize-symbolic", "Minimize"),
                ("maximize", "window-restore-symbolic" if task.maximized else "window-maximize-symbolic",
                 "Restore" if task.maximized else "Maximize"),
                ("close", "window-close-symbolic", "Close")]:
            if action == "minimize" and (task.minimized or not task.can_minimize):
                continue
            if action == "maximize" and not task.can_maximize:
                if not task.tiled:
                    continue
                action, icon, key = "fullscreen", "view-fullscreen-symbolic", "Full screen"
            pack(line, glyph(icon, self.t(key), lambda b, op=action: self.finish(
                lambda: task.act(op)), 15, "destructive" if action == "close" else ""))

    def windows(self, group):
        rows = box(True, 5)
        for task in group.windows:
            card = pack(rows, box(True, 3, "card"))
            self.window_line(card, task)
            if (self.owner.desktop.x11 and not task.minimized and self.owner.p["previews"]
                    and len(rows.get_children()) <= 5):
                snap = self.owner.desktop.x11.thumbnail(task.key, min(self.content_width, 310))
                if snap:
                    pack(card, button(Gtk.Image.new_from_pixbuf(snap), task.title,
                                      lambda b, w=task: self.finish(lambda: w.act("activate"))))
        if len(group.windows) > 1:
            pack(self.sheet, scroll(rows, min(self.content_height, 395)))
        else:
            pack(self.sheet, rows)

    def more(self, groups):
        self.heading(self.t("More apps"))
        items = box(True, 2)
        for group in groups:
            widget = row(group.name, group.entry.icon() if group.entry else "window-symbolic",
                         lambda b, g=group: self.finish(lambda: self.bar.switch(self.anchor, g)))
            pack(items, widget)
        pack(self.sheet, scroll(items, min(self.content_height, 330)))

    def workspaces(self, selected=1):
        t = self.t
        self.heading(t("Workspaces"))
        pack(self.sheet, wrap(t("Open a group of apps together."), "dim"))
        numbers = pack(self.sheet, box(False, 3))
        numbers.set_homogeneous(True)
        body = pack(self.sheet, box(True, 7))

        def load_group(number):
            clear(body)
            for i, widget in enumerate(numbers.get_children()):
                method = "add_class" if i + 1 == number else "remove_class"
                getattr(widget.get_style_context(), method)("primary")
            ids = self.owner.p["groups"][str(number)]
            section = pack(body, box(True, 4))
            seen = [self.owner.catalog.apps[k] for k in ids if k in self.owner.catalog.apps]
            listing = box(True, 1)
            if seen:
                for entry in seen:
                    pack(listing, row(entry.name, entry.icon(), lambda b, app=entry:
                                      self.finish(lambda: self.owner.launch(app))))
                pack(section, scroll(listing, min(242, 45 * len(seen), self.content_height)))
            else:
                pack(section, label(t("Choose apps"), "dim", align=0.5))
            actions = pack(body, box(False, 5))
            pack(actions, button(label(t("Choose apps"), "strong", align=0.5), "",
                                 lambda b: edit(number), "smallaction"), True)
            launch = pack(actions, button(label(t("Launch"), "strong", align=0.5), "",
                          lambda b: self.finish(lambda: self.owner.workspace(number)),
                          "smallaction", "primary"), True)
            launch.set_sensitive(bool(seen))
            body.show_all()

        def edit(number):
            clear(body)
            selected_ids = list(self.owner.p["groups"][str(number)])
            pack(body, label(t("Choose up to 16 apps"), "dim"))
            listing = box(True, 2)

            def toggle(check, key):
                if check.get_active() and key not in selected_ids:
                    if len(selected_ids) >= 16:
                        check.set_active(False)
                    else:
                        selected_ids.append(key)
                elif not check.get_active() and key in selected_ids:
                    selected_ids.remove(key)

            for entry in self.owner.catalog.entries:
                selection = Gtk.CheckButton()
                line = box(False, 9)
                pack(line, picture(entry.icon(), 20))
                pack(line, label(entry.name, max_chars=29))
                selection.add(line)
                selection.set_active(entry.key in selected_ids)
                selection.connect("toggled", toggle, entry.key)
                pack(listing, selection)
            pack(body, scroll(listing, min(250, self.content_height - 45)))

            def done(b):
                self.owner.p["groups"][str(number)] = selected_ids
                self.owner.save()
                load_group(number)

            actions = pack(body, box(False, 6))
            for title, op in [("Cancel", lambda b: load_group(number)), ("Done", done)]:
                pack(actions, button(label(t(title), "strong", align=0.5), "", op,
                                     "smallaction", "primary" if title == "Done" else ""), True)
            body.show_all()

        for n in range(1, 10):
            pack(numbers, button(label(str(n), "strong", align=0.5), f"{t('Workspace')} {n}",
                                 lambda b, i=n: load_group(i), "round"), True)
        load_group(selected)

    def calendar(self):
        self.heading(self.t("Calendar"))
        today = datetime.date.today()
        lang = language(self.owner.view["language"])
        months = {
            "en": "January February March April May June July August September October November December",
            "ru": "Январь Февраль Март Апрель Май Июнь Июль Август Сентябрь Октябрь Ноябрь Декабрь",
            "zh": "1月 2月 3月 4月 5月 6月 7月 8月 9月 10月 11月 12月",
        }[lang].split()
        names = {"en": "Mo Tu We Th Fr Sa Su", "ru": "Пн Вт Ср Чт Пт Сб Вс",
                 "zh": "一 二 三 四 五 六 日"}[lang].split()
        cal = pack(self.sheet, box(True, 5, "tile"))
        controls = pack(cal, box(False, 4))
        current = [today.replace(day=1)]
        selected = [today]

        def move(delta):
            start = current[0]
            y, m = divmod(start.year * 12 + start.month - 1 + delta, 12)
            if 1 <= y <= 9999:
                current[0] = start.replace(year=y, month=m+1)
                update()

        def choose(day):
            selected[0] = day
            update()

        pack(controls, glyph("go-previous-symbolic", self.t("Previous month"), lambda _: move(-1)))
        title = pack(controls, label("", "strong", align=0.5), True)
        pack(controls, glyph("go-next-symbolic", self.t("Next month"), lambda _: move(1)))
        grid = pack(cal, Gtk.Grid(column_homogeneous=True, row_spacing=2))
        compact = self.geometry.height - self.bar.depth < 490
        day_height = 22 if compact else 30

        def update():
            first = current[0]
            month = months[first.month - 1]
            title.set_text(f"{first.year}年 {month}" if lang == "zh" else f"{month} {first.year}")
            clear(grid)
            for column, day in enumerate(names):
                grid.attach(label(day, "small", "dim", align=0.5), column, 0, 1, 1)
            for i in range(42):
                number = i - first.weekday()
                if not 0 <= number < 31:
                    continue
                try:
                    date = first.replace(day=number+1)
                except ValueError:
                    break
                state = "primary" if date == selected[0] else "selected" if date == today else ""
                cell = button(label(str(date.day), "strong" if date == today else "", align=0.5),
                              date.isoformat(), lambda _, d=date: choose(d), "day", state)
                cell.set_size_request(25, day_height)
                grid.attach(cell, i % 7, i // 7 + 1, 1, 1)
            grid.show_all()

        update()
        pack(self.sheet, label(self.t("Local notes"), "small", "strong", "dim"))
        notes = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD_CHAR, accepts_tab=False)
        buf = notes.get_buffer()
        buf.set_text(self.owner.p["notes"])
        area = scroll(notes, min(92, max(35, self.content_height - 263)), self.content_width - 35)
        pack(self.sheet, style(area, "note"))

        def update():
            content = buf.get_text(buf.get_start_iter(), buf.get_end_iter(), True)
            if content != self.owner.p["notes"]:
                self.owner.p["notes"] = content
                self.owner.save()

        def changed(buffer):
            if buffer.get_char_count() > 8192:
                buffer.delete(buffer.get_iter_at_offset(8192), buffer.get_end_iter())

        buf.connect("changed", changed)
        self.disposers.append(update)

    def volume(self, target):
        d, t = self.owner.devices, self.t
        line = pack(target, box(False, 6, "card"))
        if d.volume is None:
            pack(line, label(t("Sound controls unavailable"), "small", "dim"), True)
            return
        sym = "audio-volume-muted-symbolic" if d.muted else "audio-volume-high-symbolic"
        pack(line, glyph(sym, t("Unmute" if d.muted else "Mute"), lambda b: d.toggle_mute()))
        slider = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
        slider.set_draw_value(False)
        slider.set_hexpand(True)
        slider.set_value(d.volume)
        slider.get_accessible().set_name(t("Volume"))
        pack(line, slider, True)
        value = pack(line, label(f"{d.volume}%", "strong"))
        value.set_width_chars(5)

        def changed(s):
            level = round(s.get_value())
            value.set_text(f"{level}%")
            d.set_volume(level)

        slider.level_handler = slider.connect("value-changed", changed)
        self.volume_widgets = (line.get_children()[0], slider, value)

    def media(self):
        t, d = self.t, self.owner.devices
        self.heading(t("Music"))
        self.media_area = pack(self.sheet, box(True, 7))
        self.update_media()
        self.volume(self.sheet)

    def update_media(self):
        d, t = self.owner.devices, self.t
        clear(self.media_area)
        p = d.player
        if p:
            card = pack(self.media_area, box(False, 12, "tile"))
            pack(card, picture(p.art or "audio-x-generic-symbolic", 76))
            words = pack(card, box(True, 4), True)
            pack(words, label(p.name, "small", "dim", max_chars=19))
            pack(words, label(p.title or p.name, "heading", max_chars=19))
            pack(words, label(p.artist or p.album or t("Playing" if p.playing else "Paused"),
                              "dim", max_chars=23))
            buttons = pack(self.media_area, box(False, 12))
            buttons.set_halign(Gtk.Align.CENTER)
            for call, desc, sym, ok in [
                    ("Previous", "Previous", "media-skip-backward", p.can_previous),
                    ("PlayPause", "Play or pause",
                     "media-playback-pause" if p.playing else "media-playback-start", p.can_play),
                    ("Next", "Next", "media-skip-forward", p.can_next)]:
                control = glyph(sym + "-symbolic", t(desc), lambda b, c=call: d.media(c), 21,
                                "primary" if call == "PlayPause" else "")
                control.set_size_request(44, 44)
                control.set_sensitive(ok)
                pack(buttons, control)
            if len(d.players) > 1:
                sources = box(True, 1)
                for name, key in [(t("Automatic selection"), None)]+[(s.name, s.id) for s in d.players]:
                    pack(sources, row(name, "audio-x-generic-symbolic",
                                      lambda b, k=key: d.select_player(k),
                                      active=d.selected_id == key))
                pack(self.media_area, scroll(sources, min(140, 43 * (len(d.players)+1))))
        else:
            pack(self.media_area, label(t("No active players"), "strong"))
            pack(self.media_area, wrap(t("Start music or video in an MPRIS player."), "dim"))
        self.media_area.show_all()

    def sound(self):
        t, d = self.t, self.owner.devices
        self.heading(t("Sound"))
        self.volume(self.sheet)
        if d.outputs:
            pack(self.sheet, label(t("Audio output"), "strong", "dim"))
            area = box(True, 2)
            for output in d.outputs:
                pack(area, row(output.name, "audio-headphones-symbolic",
                               lambda b, key=output.id: self.finish(lambda: d.set_output(key)),
                               active=output.active))
            pack(self.sheet, scroll(area, min(self.content_height - 80, 46*len(d.outputs))))
        self.settings_link("sound", "Sound settings", "audio-card-symbolic")

    def settings_link(self, panel, name, icon):
        command = self.owner.settings_command(panel)
        if command:
            pack(self.sheet, row(self.t(name), icon,
                                 lambda b: self.finish(lambda: self.owner.run(command)),
                                 endicon="go-next-symbolic"))

    def system(self):
        t, d = self.t, self.owner.devices
        self.heading(t("Quick settings"))
        network = pack(self.sheet, box(False, 8))
        choices = [
            (self.bar.network_text(), self.bar.network_icon(), self.owner.settings_command("network")),
            ("Bluetooth", "bluetooth-active-symbolic", self.owner.settings_command("bluetooth")),
        ]
        for title, sym, command in choices:
            item = box(True, 8)
            pack(item, picture(sym, 22))
            pack(item, label(title, "strong", max_chars=15, align=0.5))
            tile = button(item, title, lambda b, c=command: self.finish(
                lambda: self.owner.run(c)), "row", "selected")
            tile.set_sensitive(bool(command))
            tile.set_size_request(114, 75)
            pack(network, tile, True)
        self.volume(self.sheet)
        if d.battery is not None:
            pack(self.sheet, label(f"{t('Battery')}    {d.battery}%", "dim"))
        for page, title, sym in [("sound", "Sound", "audio-volume-high-symbolic"),
                                 ("workspaces", "Workspaces", "view-grid-symbolic"),
                                 ("settings", "Look and behavior", "preferences-system-symbolic")]:
            pack(self.sheet, row(t(title), sym, lambda b, page=page: self.bar.open(self.anchor, page),
                                 endicon="go-next-symbolic"))
        pack(self.sheet, row(t("Quit Lunokray"), "application-exit-symbolic",
                             lambda b: self.finish(self.owner.quit)))
