"""Configuration and small display-independent rules shared by every display."""
from __future__ import annotations

import json
import os
import re
import tempfile
from pathlib import Path

BLOCKS = ("apps", "media", "system", "clock")
THEMES = (
    ("Lunokray", "#131625", "#b397f9"),
    ("Graphite", "#17171b", "#dee5fa"),
    ("Arctic", "#103448", "#77c8ff"),
    ("Plum", "#351b45", "#ff99bf"),
    ("Amber", "#3b241b", "#ffd184"),
    ("Pine", "#103932", "#7cdbc8"),
    ("Ink", "#080b17", "#94b2ff"),
)
LANGUAGES = ("auto", "en", "ru", "zh")
RANGES = {"height": (34, 84), "icon": (16, 64), "gap": (2, 24),
          "bottom": (0, 64), "opacity": (12, 100)}
DEFAULTS = dict(height=48, icon=30, gap=8, bottom=8, opacity=95, color="#101018",
                accent="#b397f9", language="auto", reserve=True, fullscreen=True,
                previews=True, animations=True, seconds=False, media=True, primary=False,
                files=True, home_only=False, clock24=True, order=list(BLOCKS), pins=[],
                initialized=False, overrides={}, groups={}, notes="")
COLOR = re.compile(r"#[a-fA-F0-9]{6}")


def language(choice="auto"):
    if choice in LANGUAGES[1:]:
        return choice
    for name in ("LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"):
        val = os.environ.get(name, "")
        if val:
            lang = re.split(r"[_:.\-]", val.lower())[0]
            return lang if lang in LANGUAGES[1:] else "en"
    return "en"


def config_dir():
    dest = os.environ.get("XDG_CONFIG_HOME")
    base = Path(dest) if dest and os.path.isabs(dest) else Path.home() / ".config"
    return base / "lunokray"


def installed_ids(values, maximum=128):
    if not isinstance(values, list):
        return []
    ids = []
    for key in values:
        if (isinstance(key, str) and key.endswith(".desktop") and len(key) <= 255
                and "/" not in key and not any(ord(c) < 32 for c in key) and key not in ids):
            ids.append(key)
            if len(ids) == maximum:
                break
    return ids


def clean(raw):
    raw = raw if isinstance(raw, dict) else {}
    p = {}
    for key, default in DEFAULTS.items():
        v = raw.get(key, default)
        p[key] = v if type(v) is type(default) else default
    for name, (lo, hi) in RANGES.items():
        p[name] = max(lo, min(hi, p[name]))
    for key in ("color", "accent"):
        if not COLOR.fullmatch(p[key]):
            p[key] = DEFAULTS[key]
    p["language"] = p["language"] if p["language"] in LANGUAGES else "auto"
    p["order"] = list(dict.fromkeys([k for k in p["order"] if k in BLOCKS] + list(BLOCKS)))
    p["pins"] = installed_ids(p["pins"])
    p["groups"] = {str(n): installed_ids(p["groups"].get(str(n)), 16)
                   for n in range(1, 10)}
    p["notes"] = p["notes"][:8192]
    p["overrides"] = {k: {"color": v["color"], "opacity": max(12, min(100, v["opacity"]))}
                      for k, v in p["overrides"].items()
                      if k in BLOCKS and isinstance(v, dict) and isinstance(v.get("color"), str)
                      and COLOR.fullmatch(v["color"]) and type(v.get("opacity")) is int}
    return p


class Preferences:
    def __init__(self, path=None):
        self.path = Path(path) if path else config_dir() / "settings.json"
        self.broken = False
        try:
            if self.path.stat().st_size > 512 * 1024:
                raise ValueError("Unexpected configuration size")
            data = json.loads(self.path.read_text(encoding="utf-8"))
            if not isinstance(data, dict):
                raise ValueError("Unexpected configuration format")
        except FileNotFoundError:
            data = {}
        except (OSError, ValueError, RecursionError):
            data, self.broken = {}, True
        self.data = clean(data)

    def save(self):
        if self.broken:
            return False
        self.data.update(clean(self.data))
        tmp = None
        try:
            self.path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
            with tempfile.NamedTemporaryFile(mode="w", dir=self.path.parent,
                                             encoding="utf-8", delete=False) as out:
                tmp = out.name
                json.dump(self.data, out, ensure_ascii=False, indent=2)
                out.write("\n")
                out.flush()
                os.fsync(out.fileno())
            os.replace(tmp, self.path)
            return True
        except (ValueError, OSError):
            if tmp:
                try:
                    os.unlink(tmp)
                except OSError:
                    pass
            return False


def metrics(p, width):
    """Cap dimensions on narrow monitors while preserving the saved values."""
    h = min(p["height"], max(36, width // 13))
    size = min(p["icon"], h - 10)
    step = max(size + 10, round(h * 0.78))
    return h, size, step


def insert_pin(ids, key, before=None):
    if key == before or (len(ids) >= 128 and key not in ids):
        return list(ids)
    next_ids = [k for k in ids if k != key]
    if before in next_ids:
        next_ids.insert(next_ids.index(before), key)
    else:
        next_ids.append(key)
    return next_ids


def match_score(words, title, other):
    if not words:
        return 0
    name = title.casefold().replace("ё", "е")
    keywords = name + " " + other.casefold().replace("ё", "е")
    if any(w not in keywords for w in words):
        return None
    joined = " ".join(words)
    return (0 if joined == name else 1 if name.startswith(joined)
            else 2 if all(w in name for w in words) else 3)


def workarea(x, y, width, height, root_height, reserve, scale=1):
    """EWMH uses physical pixels, measured inward from the root screen."""
    if reserve <= 0 or y + height < root_height:
        return [0] * 12
    return [0, 0, 0, reserve * scale] + [0] * 6 + [max(x * scale, 0),
                                                   max((x + width) * scale - 1, 0)]
