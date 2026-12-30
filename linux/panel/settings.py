"""A draft editor. Preview changes on every bar, persist only on Apply."""
from copy import deepcopy

from gi.repository import Gdk, GLib, Gtk

from .model import BLOCKS, DEFAULTS, LANGUAGES, RANGES, THEMES, clean
from .view import box, button, clear, glyph, label, pack, row, scroll, style

EDITED = set(DEFAULTS) - {"groups", "pins", "notes", "initialized"}


def as_rgba(code):
    value = Gdk.RGBA()
    value.parse(code)
    return value


class Editor(Gtk.Window):
    def __init__(self, owner):
        super().__init__(title="Lunokray")
        self.owner, self.t = owner, owner.t
        self.draft = clean(deepcopy(owner.p))
        self.working = True
        self.target = None
        self.pending = 0
        self.locked = False
        self.auto = owner.autostart_on()
        self.set_position(Gtk.WindowPosition.CENTER)
        self.set_resizable(False)
        self.set_decorated(False)
        self.set_type_hint(Gdk.WindowTypeHint.DIALOG)
        visual = self.get_screen().get_rgba_visual()
        if visual:
            self.set_visual(visual)
        monitor = owner.bars[0].monitor.get_geometry() if owner.bars else None
        height = min(535, max(385, monitor.height - 105)) if monitor else 535
        self.set_default_size(448, height)
        self.set_icon_name("io.github.z0ddix322.Lunokray")
        style(self, "lk", "lk-editor")
        self.connect("destroy", self.closed)
        self.connect("key-press-event", self.key)
        root = box(True, 12, "sheet", "system")
        self.add(root)
        head = pack(root, box(False, 6))
        area = pack(head, Gtk.EventBox(), True)
        area.set_visible_window(False)
        area.add(label(self.t("Look and behavior"), "heading"))
        area.connect("button-press-event", self.drag)
        pack(head, button(label(self.t("Reset"), "small", "strong"), "",
                          lambda b: self.reset(), "smallaction"))
        pack(head, glyph("window-close-symbolic", self.t("Close"), lambda b: self.destroy(), 15))
        self.tabs = pack(root, box(False, 5))
        self.tabs.set_homogeneous(True)
        self.stack = pack(root, Gtk.Stack(), True)
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE
                                       if self.draft["animations"] else Gtk.StackTransitionType.NONE)
        self.stack.set_transition_duration(130)
        self.pages = [("Color", self.colors), ("Layout", self.layout), ("Behavior", self.behavior)]
        self.build()
        footer = pack(root, box(False, 8))
        pack(footer, glyph("application-exit-symbolic", self.t("Quit Lunokray"),
                           lambda b: owner.quit(), 18, "destructive"))
        pack(footer, label("Lunokray", "small", "dim"), True)
        for key in ["Cancel", "Apply"]:
            pack(footer, button(label(self.t(key), "strong"), "",
                                lambda b, key=key: self.apply() if key == "Apply" else self.destroy(),
                                "smallaction", "primary" if key == "Apply" else ""))

    def drag(self, widget, event):
        if event.button != 1:
            return False
        self.begin_move_drag(1, int(event.x_root), int(event.y_root), event.time)
        return True

    def key(self, widget, event):
        if event.keyval == Gdk.KEY_Escape:
            self.destroy()
            return True
        return False

    def build(self):
        clear(self.tabs)
        clear(self.stack)
        for title, build in self.pages:
            pack(self.tabs, button(label(self.t(title), "strong", align=0.5), "",
                                   lambda b, page=title: self.select(page), "smallaction"), True)
            page = box(True, 9)
            build(page)
            area = scroll(page, 234, 352)
            self.stack.add_named(area, title)
        self.stack.show_all()
        self.select("Color")

    def select(self, title):
        self.stack.set_visible_child_name(title)
        for b, (key, _) in zip(self.tabs.get_children(), self.pages):
            cb = b.get_style_context()
            (cb.add_class if key == title else cb.remove_class)("primary")

    def changed(self):
        if not self.working:
            return
        if self.pending:
            GLib.source_remove(self.pending)

        def render():
            self.pending = 0
            self.owner.preview(self.draft)
            return False

        self.pending = GLib.timeout_add(75, render)

    def bind(self, key, value):
        self.draft[key] = value
        self.changed()

    def apply(self):
        if self.auto != self.owner.autostart_on() and not self.owner.autostart(self.auto):
            self.owner.error(self.t("Unable to save settings"))
            return
        self.owner.p.update({key: self.draft[key] for key in EDITED})
        self.owner.save()
        self.destroy()

    def closed(self, *args):
        self.working = False
        if self.pending:
            GLib.source_remove(self.pending)
        self.owner.editor = None
        if not self.owner.stopping:
            self.owner.preview(None)

    def reset(self):
        self.target = None
        self.draft = clean({})
        self.build()
        self.show_all()
        self.changed()

    def toggle(self, parent, key, text):
        line = pack(parent, box(False, 12))
        pack(line, label(self.t(text), max_chars=35), True)
        value = self.auto if key == "auto" else self.draft[key]
        switch = pack(line, Gtk.Switch(active=value, valign=Gtk.Align.CENTER))
        switch.get_accessible().set_name(self.t(text))
        if key == "auto":
            switch.connect("notify::active", lambda w, p: setattr(self, "auto", w.get_active()))
        else:
            switch.connect("notify::active", lambda w, p: self.bind(key, w.get_active()))

    def slider(self, parent, key, title, initial=None, callback=None):
        line = pack(parent, box(False, 10))
        pack(line, label(self.t(title), "strong"), True)
        suffix = "%" if key == "opacity" else " px"
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, *RANGES[key], 1)
        scale.set_value(initial if initial is not None else self.draft[key])
        scale.set_draw_value(False)
        pack(parent, scale)
        display = pack(line, label(str(int(scale.get_value())) + suffix, "dim"))
        scale.get_accessible().set_name(self.t(title))

        def update(w):
            value = round(w.get_value())
            display.set_text(str(value) + suffix)
            if not self.locked:
                if callback:
                    callback(value)
                else:
                    self.bind(key, value)

        scale.connect("value-changed", update)
        return scale

    def colors(self, page):
        t = self.t
        targets = pack(page, box(False, 5))
        self.scope = Gtk.ComboBoxText()
        for value in ["All blocks", "Apps", "Music", "System", "Clock"]:
            self.scope.append_text(t(value))
        self.scope.set_active(0)
        pack(targets, self.scope, True)
        self.inherit = pack(targets, button(label(t("Use panel color"), "small"), "",
                                             lambda b: self.inherit_color(), "smallaction"))
        self.scope.connect("changed", self.choose_scope)
        pal = pack(page, box(False, 7, "tile"))
        pal.set_homogeneous(True)
        for name, code, accent in THEMES:
            swatch = button(label(""), t(name), lambda b, c=code, a=accent: self.theme(c, a),
                            "swatch")
            rule = Gtk.CssProvider()
            rule.load_from_data((".lk button.swatch {background:"+code+";"
                                 "border:2px solid "+accent+";}").encode())
            swatch.get_style_context().add_provider(rule, Gtk.STYLE_PROVIDER_PRIORITY_USER + 1)
            pack(pal, swatch, True)
        self.background = self.color_button(page, "Background", "color")
        self.accent = self.color_button(page, "Accent", "accent")
        self.opacity = self.slider(page, "opacity", "Opacity", callback=lambda v:
                                   self.update_field("opacity", v))
        self.refresh_colors()

    def color_button(self, page, title, key):
        line = pack(page, box(False, 10, "card"))
        pack(line, label(self.t(title), "strong"), True)
        color = Gtk.ColorButton.new_with_rgba(as_rgba(self.draft[key]))
        color.set_title(self.t(title))
        color.set_use_alpha(False)
        color.set_size_request(74, 30)
        pack(line, color)

        def picked(widget):
            v = widget.get_rgba()
            val = "#%02x%02x%02x" % tuple(round(c*255) for c in (v.red, v.green, v.blue))
            self.update_field(key, val)

        color.connect("color-set", picked)
        return color

    def update_field(self, key, value):
        if self.target and key != "accent":
            base = {n: self.draft[n] for n in ("color", "opacity")}
            self.draft["overrides"].setdefault(self.target, base)[key] = value
        else:
            self.draft[key] = value
            if key != "accent":
                for m in self.draft["overrides"].values():
                    m[key] = value
        self.changed()

    def theme(self, code, accent):
        self.update_field("color", code)
        if not self.target:
            self.update_field("accent", accent)
        self.refresh_colors()

    def choose_scope(self, dropdown):
        self.target = (None, *BLOCKS)[dropdown.get_active()]
        self.refresh_colors()

    def inherit_color(self):
        self.draft["overrides"].pop(self.target, None)
        self.refresh_colors()
        self.changed()

    def refresh_colors(self):
        self.locked = True
        base = self.draft["overrides"].get(self.target, self.draft)
        self.background.set_rgba(as_rgba(base["color"]))
        self.accent.set_rgba(as_rgba(self.draft["accent"]))
        self.opacity.set_value(base["opacity"])
        self.inherit.set_sensitive(self.target is not None)
        self.accent.set_sensitive(not self.target)
        self.locked = False

    def layout(self, page):
        sliders = pack(page, box(True, 1, "tile"))
        for key, text in [("height", "Height"), ("icon", "Icon size"),
                          ("gap", "Gap"), ("bottom", "Bottom margin")]:
            self.slider(sliders, key, text)
        order = pack(page, box(True, 3))

        def shift(key, delta):
            seq = self.draft["order"]
            old = seq.index(key)
            seq[old], seq[old + delta] = seq[old + delta], seq[old]
            update()
            self.changed()

        def update():
            clear(order)
            for i, key in enumerate(self.draft["order"]):
                line = pack(order, box(False, 6, "card"))
                title = dict(apps="Apps", media="Music", system="System", clock="Clock")[key]
                pack(line, label(self.t(title), "strong"), True)
                for sym, text, step in [("go-previous-symbolic", "Move left", -1),
                                         ("go-next-symbolic", "Move right", 1)]:
                    item = glyph(sym, self.t(text), lambda b, k=key, s=step: shift(k, s))
                    item.set_sensitive(0 <= i + step < len(BLOCKS))
                    pack(line, item)
            order.show_all()

        update()

    def behavior(self, page):
        locale = pack(page, box(False, 6, "card"))
        pack(locale, label(self.t("Language"), "strong"), True)
        combo = pack(locale, Gtk.ComboBoxText())
        for title in [self.t("Automatic"), "English", "Русский", "简体中文"]:
            combo.append_text(title)
        combo.set_active(LANGUAGES.index(self.draft["language"]))
        combo.connect("changed", lambda w: self.bind("language", LANGUAGES[w.get_active()]))
        switches = pack(page, box(True, 10, "tile"))
        for key, title in [("reserve", "Keep windows above the bar"),
                           ("fullscreen", "Hide in full screen"),
                           ("primary", "Primary display only"),
                           ("previews", "Window previews"),
                           ("animations", "Animations"),
                           ("media", "Media controls"),
                           ("clock24", "24-hour clock"),
                           ("seconds", "Show seconds"),
                           ("files", "File search"),
                           ("home_only", "Home folder only"),
                           ("auto", "Start at sign-in")]:
            self.toggle(switches, key, title)
