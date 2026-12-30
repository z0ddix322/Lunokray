"""Small GTK3 building blocks and the shared palette for bars and flyouts."""
import os

from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk, Pango

from .model import BLOCKS


def box(vertical=False, spacing=0, *classes):
    orient = Gtk.Orientation.VERTICAL if vertical else Gtk.Orientation.HORIZONTAL
    return style(Gtk.Box(orientation=orient, spacing=spacing), *classes)


def style(widget, *classes):
    for name in classes:
        if name:
            widget.get_style_context().add_class(name)
    return widget


def pack(container, widget, grow=False, fill=True):
    container.pack_start(widget, grow, fill, 0)
    return widget


def clear(widget):
    for child in widget.get_children():
        child.destroy()


def label(text, *classes, max_chars=None, align=0):
    obj = style(Gtk.Label(label=str(text), xalign=align), *classes)
    if max_chars:
        obj.set_max_width_chars(max_chars)
        obj.set_ellipsize(Pango.EllipsizeMode.END)
        obj.set_single_line_mode(True)
    return obj


def wrap(text, *classes, width=36):
    obj = label(text, *classes)
    obj.set_max_width_chars(width)
    obj.set_line_wrap(True)
    obj.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
    return obj


def picture(icon, size, fallback="application-x-executable-symbolic"):
    if isinstance(icon, GdkPixbuf.Pixbuf):
        ratio = size / max(icon.get_width(), icon.get_height(), 1)
        pix = icon.scale_simple(max(1, int(icon.get_width()*ratio)),
                                max(1, int(icon.get_height()*ratio)), GdkPixbuf.InterpType.BILINEAR)
        result = Gtk.Image.new_from_pixbuf(pix)
    elif isinstance(icon, Gio.Icon):
        result = Gtk.Image.new_from_gicon(icon, Gtk.IconSize.BUTTON)
    elif isinstance(icon, str) and os.path.isabs(icon):
        result = Gtk.Image.new_from_gicon(Gio.FileIcon.new(Gio.File.new_for_path(icon)),
                                           Gtk.IconSize.BUTTON)
    else:
        theme = Gtk.IconTheme.get_default()
        name = icon if icon and theme.has_icon(icon) else fallback
        result = Gtk.Image.new_from_icon_name(name, Gtk.IconSize.BUTTON)
    result.set_pixel_size(size)
    result.set_size_request(size, size)
    return result


def button(content, title, action=None, *classes):
    widget = style(Gtk.Button(relief=Gtk.ReliefStyle.NONE), *classes)
    widget.set_focus_on_click(False)
    widget.add(content)
    if title:
        widget.set_tooltip_text(title)
        widget.get_accessible().set_name(title)
    if action:
        widget.connect("clicked", action)
    return widget


def glyph(name, title, action=None, size=17, *classes):
    return button(picture(name, size), title, action, "round", *classes)


def row(title, icon, action, detail="", active=False, endicon=None):
    line = box(False, 11)
    if icon:
        pack(line, picture(icon, 22))
    words = pack(line, box(True, 2), True)
    pack(words, label(title, "strong", max_chars=32))
    if detail:
        pack(words, label(detail, "small", "dim", max_chars=40))
    if active or endicon:
        pack(line, picture("object-select-symbolic" if active else endicon, 16))
    return button(line, (title + "\n" + detail) if detail else "", action,
                  "row", "selected" if active else "")


def scroll(child, height, width=305):
    area = Gtk.ScrolledWindow()
    area.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
    area.set_min_content_width(width)
    area.set_min_content_height(height)
    area.set_max_content_height(height)
    area.add(child)
    return area


def rgb(code):
    return tuple(int(code[i:i + 2], 16) for i in (1, 3, 5))


def ink(code):
    r, g, b = rgb(code)
    return "#131321" if 0.299*r + 0.587*g + 0.114*b > 148 else "#f7f7ff"


def opacity(code, percent):
    r, g, b = rgb(code)
    return f"rgba({r},{g},{b},{percent/100:.3f})"


def palette(prefs):
    fg = ink(prefs["color"])
    accent = prefs["accent"]
    motion = "135ms" if prefs["animations"] else "0ms"
    rules = [f"""
    window.lk-editor, window.lk-bar, window.lk-popup, .lk-bar > box, .lk-popup > box {{
        background-color: transparent; background-image: none; box-shadow: none; border: 0;
    }}
    .lk {{
        font-family: Inter, Cantarell, 'Noto Sans', sans-serif;
        font-size: 13px; font-weight: normal; color: {fg};
        background-image: none;
    }}
    .lk label, .lk image {{ background: none; color: inherit; text-shadow: none; }}
    .lk .strong {{ font-weight: 600; }}
    .lk .heading {{ font-size: 16px; font-weight: 700; }}
    .lk .time {{ font-family: 'DejaVu Sans Mono', monospace; font-size: 14px; font-weight: 700; }}
    .lk .small {{ font-size: 11px; }}
    .lk .dim {{ opacity: 0.73; }}
    .lk .day {{ border-radius: 9px; }}
    .lk .tile {{ border-radius: 14px; padding: 11px; }}
    .lk .card {{ border-radius: 14px; padding: 8px; }}
    .lk .dot {{ background-color: {accent}; border-radius: 4px; }}
    .lk .marker {{ background-color: transparent; border-radius: 4px; }}
    .lk .open {{ background-color: alpha(currentColor,0.65); }}
    .lk .active {{ background-color: {accent}; }}
    .lk .meter {{ color: {accent}; }}
    .lk .isle {{
        border-radius: 64px; border: 1px solid alpha(white, 0.09);
        padding: 0 5px;
    }}
    .lk button {{
        outline: none; border: 0; background-color: transparent; background-image: none;
        color: inherit; font-size: inherit; box-shadow: none; text-shadow: none;
        min-width: 0; min-height: 0; padding: 0; border-radius: 50px;
        -gtk-icon-shadow: none; transition: background-color {motion} ease-out;
    }}
    .lk .round {{ min-width: 30px; min-height: 30px; }}
    .lk .row {{ border-radius: 12px; padding: 9px 10px; min-height: 21px; }}
    .lk .smallaction {{ border-radius: 11px; padding: 7px 12px; min-height: 20px; }}
    .lk button:disabled {{ opacity: 0.46; }}
    .lk button:focus {{ box-shadow: inset 0 0 0 2px alpha({accent}, 0.65); }}
    .lk button:hover {{ background-color: alpha(currentColor,0.12); }}
    .lk button:active {{ background-color: alpha(currentColor,0.20); }}
    .lk button.selected {{ background-color: alpha({accent},0.24); }}
    .lk button.primary {{ background-color: {accent}; color: {ink(accent)}; }}
    .lk button.primary:hover {{ background-color: shade({accent},1.08); }}
    .lk button.destructive:hover {{ background-color: #cb425f; color: white; }}
    .lk separator {{ background-color: alpha(currentColor,0.18); min-height: 1px; min-width: 1px; }}
    .lk entry, .lk textview, .lk textview text, .lk calendar {{
        background-color: transparent; background-image: none;
        box-shadow: none; text-shadow: none; color: inherit;
        border: 0; outline: 0; caret-color: currentColor;
    }}
    .lk entry {{ padding: 4px 11px; min-height: 29px; border-radius: 13px; }}
    .lk entry:focus {{ box-shadow: inset 0 0 0 1px alpha({accent},0.8); }}
    .lk calendar {{ padding: 5px; }}
    .lk calendar:selected, .lk selection, .lk switch:checked {{ background: {accent}; color: {ink(accent)}; }}
    .lk scale highlight {{ background: {accent}; border: 0; }}
    .lk scale slider {{ min-width: 14px; min-height: 14px; }}
    .lk .swatch {{ min-width: 27px; min-height: 27px; border-radius: 18px; }}
    .lk .swatch:hover {{ box-shadow: inset 0 0 0 2px {accent}; }}
    .lk .filebox {{ padding: 3px 4px; }}
    .lk .note {{ padding: 8px; border-radius: 12px; }}
    .lk .dock:selected, .lk .dock:drop(active), .lk .drop {{ background-color: alpha({accent},0.32); }}
    """]
    for name in BLOCKS:
        material = prefs["overrides"].get(name, prefs)
        col = material["color"]
        text = ink(col)
        bg = opacity(col, material["opacity"])
        soft = opacity(text, 7)
        rules.append(f"""
        .lk .isle.{name}, .lk .sheet.{name} {{ background-color: {bg}; color: {text}; }}
        .lk .sheet.{name} {{
            border: 1px solid alpha({text}, 0.15); border-radius: 21px; padding: 15px;
        }}
        .lk .sheet.{name} entry, .lk .sheet.{name} .tile, .lk .sheet.{name} .card,
        .lk .sheet.{name} .note, .lk .sheet.{name} .smallaction {{
            background-color: {soft};
        }}
        .lk .sheet.{name} .smallaction:hover {{ background-color: alpha({text},0.15); }}
        .lk .sheet.{name} calendar.tile:selected {{ background-color: {accent}; color: {ink(accent)}; }}
        .lk .sheet.{name} button.primary {{ background-color: {accent}; color: {ink(accent)}; }}
        """)
    return "\n".join(rules).encode()
