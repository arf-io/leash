"""Leash mock kit: design tokens and scene-document builders.

Every screen in design/mock is a Nocturne SDK 2 scene document
({"size": [columns, rows], "steps": [commands]}) built from stock ops only.
This module holds what the screens share: the palette, the agent identities
(sigil and hue), the event-kind marks, the evidence grades, and small builders
that write correct layout records so a screen module reads as a layout.

Nothing here is Leash runtime code. It is the executable form of the design
language in design/SPEC.md section 6, and the triad ports these tokens to the
real front end in milestone M0.
"""
import json
import math

# --------------------------------------------------------------------------
# Palette: the "leash" colour story. Roles follow <nocturne/page_palette.h>
# (ink, deep, raised, line, faint, dim, text, bright, five accents) so a
# screen re-themes by swapping this table. Proposed to the SDK as a ninth
# page palette (design/NOCTURNE-CONTRIBUTIONS.md, C6).
# --------------------------------------------------------------------------
P = {
    "ink": "#0a0d14", "deep": "#0e121b", "raised": "#151a26", "line": "#252c3d",
    "faint": "#394258", "dim": "#68748f", "text": "#b4bfd6", "bright": "#eef2fb",
    "mint": "#7fe0c0", "lilac": "#b9a3f5", "amber": "#e8b86d", "rose": "#e88a9a", "sky": "#6fb7e9",
    "good": "#7fd1a6", "warn": "#e2b46a", "bad": "#e07a86",
    # tinted grounds for diff and selection
    "add_bg": "#10261f", "del_bg": "#2a151b", "sel_bg": "#1b2233", "hold_bg": "#2a1820",
    "glass": "#0e121bd9",
}


def oklch(l, c, h):
    """OKLCH to an sRGB hex string (gamut clipped)."""
    a, b = c * math.cos(math.radians(h)), c * math.sin(math.radians(h))
    l_, m_, s_ = l + 0.3963377774 * a + 0.2158037573 * b, l - 0.1055613458 * a - 0.0638541728 * b, l - 0.0894841775 * a - 1.2914855480 * b
    l3, m3, s3 = l_ ** 3, m_ ** 3, s_ ** 3
    rgb = (4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3,
           -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3,
           -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3)

    def enc(x):
        x = min(1.0, max(0.0, x))
        return round(255 * (12.92 * x if x <= 0.0031308 else 1.055 * x ** (1 / 2.4) - 0.055))
    return "#%02x%02x%02x" % tuple(enc(v) for v in rgb)


def mix(a, b, t):
    """Mix two #rrggbb colours in encoded sRGB; t=0 gives a."""
    pa, pb = [int(a[i:i + 2], 16) for i in (1, 3, 5)], [int(b[i:i + 2], 16) for i in (1, 3, 5)]
    return "#%02x%02x%02x" % tuple(round(x + (y - x) * t) for x, y in zip(pa, pb))


# --------------------------------------------------------------------------
# Agent identity. Hue = who. A stable sigil and an OKLCH hue at constant
# lightness and chroma, stepped by the golden angle so any number of agents
# stay distinguishable and no agent is "louder" than another.
# --------------------------------------------------------------------------
SIGILS = ["◆", "●", "▲", "■", "⬢", "◈", "▼", "◐", "◉", "⬣", "◇", "○"]
GOLDEN = 137.508
# The first agents take hand-spaced hues; later ones continue by the golden angle.
HUES = [165, 75, 235, 320, 25, 130, 280, 200]


def identity(index, seed_hue=165.0):
    hue = HUES[index] if index < len(HUES) else (seed_hue + index * GOLDEN) % 360
    return {"sigil": SIGILS[index % len(SIGILS)], "hue": oklch(0.80, 0.115, hue),
            "dim": oklch(0.52, 0.075, hue), "ground": oklch(0.24, 0.035, hue)}


# --------------------------------------------------------------------------
# Event kinds. Shape = what. One narrow glyph per kind, the same in every
# feed, list, graph card and 3D plane.
# --------------------------------------------------------------------------
MARK = {
    "prompt": "❯", "prose": "¶", "think": "∴", "tool": "ƒ", "shell": "$", "edit": "±",
    "wire": "⇄", "net": "⌁", "os": "⚙", "hold": "⚑", "msg": "»", "plan": "≡",
    "usage": "Σ", "memory": "⊛", "record": "§", "git": "⎇", "result": "↳",
}
KIND_INK = {
    "prompt": P["bright"], "prose": P["text"], "think": P["dim"], "tool": P["lilac"], "shell": P["amber"],
    "edit": P["mint"], "wire": P["sky"], "net": P["sky"], "os": P["dim"], "hold": P["rose"], "msg": P["bright"],
    "plan": P["text"], "usage": P["dim"], "memory": P["lilac"], "record": P["good"], "git": P["amber"], "result": P["dim"],
}

# --------------------------------------------------------------------------
# Evidence grade. Finish = how sure. Shown beside anything Leash asserts.
#   observed  : read from a transcript or a scan; no bytes held
#   held      : original bytes are in custody under their SHA-256
#   signed    : an arfd receipt binds the record into the ledger
#   witnessed : an independent witness co-signed the ledger head
#   gap       : Leash knows something is missing and says so
# --------------------------------------------------------------------------
GRADE = {
    "observed": ("·", P["dim"]), "held": ("▪", P["text"]), "signed": ("✓", P["good"]),
    "witnessed": ("✓✓", P["mint"]), "gap": ("?", P["warn"]), "failed": ("✗", P["bad"]),
}


def rich(lines):
    """Lines of (text, colour[, background]) segments -> (text, spans) for text-effect."""
    text, spans = "", []
    for i, line in enumerate(lines):
        if i:
            text += "\n"
        for seg in line:
            begin = len(text.encode())
            text += seg[0]
            span = {"begin": begin, "end": len(text.encode()), "foreground": seg[1]}
            if len(seg) > 2 and seg[2]:
                span["background"] = seg[2]
            if span["end"] > span["begin"]:
                spans.append(span)
    return text, spans


def fit(text, width):
    """Cut or pad plain text to exactly width cells (all glyphs here are one cell)."""
    return text[:width - 1] + "…" if len(text) > width else text.ljust(width)


def rows(n, grow_columns=True):
    return {"rows": {"min": n, "max": n, "bounded": True}, "growColumns": grow_columns}


def cols(n, grow_rows=True):
    return {"columns": {"min": n, "max": n, "bounded": True}, "growRows": grow_rows}


def cell(c, r):
    return {"columns": {"min": c, "max": c, "bounded": True}, "rows": {"min": r, "max": r, "bounded": True}}


GROW = {"growColumns": True, "growRows": True}
GONE_COLS = {"columns": {"min": 0, "max": 0, "bounded": True}, "growRows": True}
GONE_ROWS = {"rows": {"min": 0, "max": 0, "bounded": True}, "growColumns": True}
# Size classes. compact: 80-119 columns. regular: 120-159. wide: 160 and up. short: under 36 rows.
COMPACT = {"lessThan": [{"path": "/view/columns"}, 120]}
BELOW_WIDE = {"lessThan": [{"path": "/view/columns"}, 150]}
SHORT = {"lessThan": [{"path": "/view/rows"}, 36]}
TIGHT = {"lessThan": [{"path": "/view/rows"}, 46]}   # rows are scarce: lists lose their spacer rows


class Scene:
    """Accumulates the steps of one scene document."""

    def __init__(self, name, title, size=(160, 48), time_us=2500000):
        self.name, self.heading, self.size, self.time_us = name, title, size, time_us
        self.steps, self.feeds, self.notes = [], [], []
        self._rules = 0
        # Reactive layout: the host writes the window's size into two scene values on every
        # resize, and guarded style rules (Scene.react) re-arrange the boxes. One document,
        # every size from 80 x 25 up.
        self.steps.append({"op": "define", "path": "/view/columns", "value": size[0]})
        self.steps.append({"op": "define", "path": "/view/rows", "value": size[1]})

    def add(self, op, id, parent=None, **fields):
        step = {"op": op, "id": id}
        if parent:
            step["parent"] = parent
        step.update({k: v for k, v in fields.items() if v is not None})
        self.steps.append(step)
        return id

    def react(self, box, when, **style):
        """While `when` holds, the box `box` takes these fields instead (items, item, gap, padding)."""
        self._rules += 1
        self.steps.append({"op": "style-rule", "id": self._rules, "selector": {"op": "box", "id": box},
                           "style": style, "whenExpression": when})

    # -- structure ----------------------------------------------------------
    def ground(self, haze=True):
        """The screen: ink, under a slow aurora so large quiet areas are never dead."""
        if haze:
            self.add("paint", "haze", kind="palette",
                     field={"pattern": "aurora", "scaleX": 120, "scaleY": 40, "rotation": "swing",
                            "rotationPeriodUs": 36000000, "swingDegrees": 14},
                     palette={"colors": [P["ink"], "#0c1220", "#10111f", P["ink"]], "address": "reflect"})
            self.add("material", "haze-mat", fill="haze", repaintUs=100000)
            self.add("panel", "screen", fill=P["ink"], material="haze-mat")
        else:
            self.add("panel", "screen", fill=P["ink"])
        return "screen"

    def box(self, id, parent, kind, items=None, item=None, gap=0, padding=None, **kw):
        if isinstance(padding, (tuple, list)):
            padding = dict(zip(("left", "top", "right", "bottom"), padding))
        return self.add("box", id, parent, kind=kind, items=items, item=item, gap=gap or None, padding=padding, **kw)

    def panel(self, id, parent, title=None, hue=None, fill=None, padding=(1, 0, 1, 0), framed=True, style="rounded",
              title_ink=None):
        if isinstance(padding, (tuple, list)):
            padding = dict(zip(("left", "top", "right", "bottom"), padding))
        fields = {"fill": fill or P["glass"], "padding": padding}
        if framed:
            fields.update(framed=True, glyphs={"style": style}, border={"foreground": hue or P["line"]})
            if title:
                fields["title"] = {"text": " " + title + " ", "style": {"foreground": title_ink or hue or P["dim"]}}
        return self.add("panel", id, parent, **fields)

    # -- text ---------------------------------------------------------------
    def label(self, id, parent, text, color=None, **kw):
        return self.add("label", id, parent, text=text, foreground=color or P["text"], **kw)

    def rich(self, id, parent, lines, reveal=None, wrap="none", height=None, **kw):
        """Coloured lines. reveal=(start_us, per_glyph_us) inks them in; None is settled text."""
        text, spans = rich(lines)
        fields = {"text": text, "spans": spans, "foreground": P["text"], "layout": {"wrap": wrap},
                  "preferred": {"columns": 0, "rows": height or len(lines)}, "hitTestable": False}
        if reveal:
            start, stagger = reveal
            fields.update(effect={"visibility": "reveal", "durationUs": 220000, "schedule": {"staggerUs": stagger},
                                  "opacityEasing": "smooth"}, startUs=start, frameUs=33000,
                          doneUs=220000 + stagger * max(1, len(text)) + 400000)
        fields.update(kw)
        return self.add("text-effect", id, parent, **fields)

    def title(self, id, parent, text, color=None, start=0, width=None):
        """Letter-spaced capitals that resolve out of static, once."""
        return self.add("text-effect", id, parent, text=text, foreground=color or P["bright"],
                        layout={"wrap": "none"}, hitTestable=False,
                        effect={"visibility": "reveal", "durationUs": 600000, "schedule": {"staggerUs": 30000},
                                "opacityEasing": "smooth",
                                "glyphs": {"kind": "scramble", "alphabet": ["░", "▒", "·", "•"], "intervalUs": 55000},
                                "seed": 7},
                        startUs=start, frameUs=33000, doneUs=2400000,
                        preferred={"columns": width or len(text), "rows": 1})

    def rule(self, id, parent, color=None, travelling=False, vertical=False):
        fields = {"foreground": color or P["line"], "vertical": vertical or None}
        if travelling:
            fields["pattern"] = {"glyphs": ["─", "─", "─", "─", "─", "─", "╌", "·"], "stepUs": 90000}
        return self.add("rule", id, parent, **fields)

    # -- data ---------------------------------------------------------------
    def spark(self, id, parent, values, color, start=400000, ymax=None):
        return self.add("plot", id, parent, kind="line", sampling="braille", foreground=color,
                        domain={"x": {"min": 0, "max": len(values) - 1}, "y": {"min": 0, "max": ymax or max(values) or 1}},
                        reveal={"startUs": start, "durationUs": 900000, "easing": "smooth", "style": "wipe"},
                        data=[{"x": i, "y": v} for i, v in enumerate(values)], hitTestable=False)

    def bar(self, id, parent, value, maximum, color, ground=None):
        return self.add("progress", id, parent, value=value, maximum=maximum,
                        filled={"foreground": color, "background": ground or P["raised"]},
                        remaining={"foreground": P["line"], "background": ground or P["raised"]},
                        ramp={"kind": "eighths-right"})

    def spinner(self, id, parent, color):
        return self.add("wait", id, parent, foreground=color, phaseUs=90000,
                        sequence="⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏")

    def table(self, id, parent, header, body, widths, reveal=None, head_ink=None):
        """A fixed-column table. body rows are lists of (text, colour[, ground]) cells, or None for a gap."""
        lines = [[(fit(h, w), head_ink or P["faint"]) for h, w in zip(header, widths)]] if header else []
        for row in body:
            if row is None:
                lines.append([("", P["dim"])])
                continue
            lines.append([(fit(c[0], w),) + tuple(c[1:]) for c, w in zip(row, widths)])
        return self.rich(id, parent, lines, reveal=reveal)

    # -- output -------------------------------------------------------------
    def document(self):
        return {"size": list(self.size), "timeUs": self.time_us, "steps": self.steps}

    def write(self, directory):
        path = "%s/%s.json" % (directory, self.name)
        with open(path, "w") as handle:
            json.dump(self.document(), handle, ensure_ascii=False, separators=(",", ":"))
            handle.write("\n")
        if self.feeds:
            with open("%s/%s.feed.json" % (directory, self.name), "w") as handle:
                json.dump(self.feeds, handle, ensure_ascii=False, indent=1)
                handle.write("\n")
        return path
