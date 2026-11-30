#!/usr/bin/env python3
"""Generate the #105 (M6-15) Application Shell wireframes as SVG.

Colours are read from the #87 tokens in crates/desktop/src/ui/theme/mod.rs (LIGHT / DARK),
so the wireframes cannot drift from the palette. Sizes are the shell defaults of
docs/ADR/application-shell.md (GPUI logical px). Run from anywhere:

    python3 docs/design/shell/wireframes.py

and commit the regenerated *.svg files. The output is deterministic.
"""
from html import escape
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
THEME = ROOT / "crates/desktop/src/ui/theme/mod.rs"


def palette(name):
    source = THEME.read_text()
    block = re.search(r"pub const %s: Palette = Palette \{(.*?)\};" % name, source, re.S)
    tokens = {}
    for key, value in re.findall(r"(\w+): 0x([0-9a-fA-F]+),", block.group(1)):
        if len(value) == 8:
            r, g, b, a = (int(value[i:i + 2], 16) for i in range(0, 8, 2))
            tokens[key] = "rgba(%d,%d,%d,%.3f)" % (r, g, b, a / 255)
        else:
            tokens[key] = "#" + value.lower()
    return tokens


LIGHT, DARK = palette("LIGHT"), palette("DARK")

# Shell metrics per density (ADR "既定値"). Row/font/bar values are the #87 `metrics()`;
# toolbar/tab/chrome-icon are the shell values proposed for `ui::theme::Metrics`.
COMFORTABLE = dict(name="Comfortable", header=36, tabs=32, toolbar=36, status=34, row=32,
                   control=28, body=13, small=12, caption=11, title=15, icon=16, glyph=14)
COMPACT = dict(name="Compact", header=32, tabs=28, toolbar=32, status=28, row=24,
               control=24, body=12, small=11, caption=10, title=14, icon=16, glyph=13)
RADIUS = 6  # RADIUS.md
FONT = "Inter, -apple-system, 'Segoe UI', 'Noto Sans', 'Noto Sans CJK JP', sans-serif"
MARGIN_L, MARGIN_T = 100, 76


class Svg:
    def __init__(self, p):
        self.p = p
        self.items = []

    def add(self, s):
        self.items.append(s)

    def rect(self, x, y, w, h, fill, stroke=None, rx=0, sw=1, dash=None, opacity=None):
        attrs = 'x="%g" y="%g" width="%g" height="%g" fill="%s"' % (x, y, max(w, 0), max(h, 0), fill)
        if rx:
            attrs += ' rx="%g"' % rx
        if stroke:
            attrs += ' stroke="%s" stroke-width="%g"' % (stroke, sw)
        if dash:
            attrs += ' stroke-dasharray="%s"' % dash
        if opacity is not None:
            attrs += ' opacity="%g"' % opacity
        self.add("<rect %s/>" % attrs)

    def line(self, x1, y1, x2, y2, stroke, sw=1, dash=None):
        extra = ' stroke-dasharray="%s"' % dash if dash else ""
        self.add('<line x1="%g" y1="%g" x2="%g" y2="%g" stroke="%s" stroke-width="%g"%s/>'
                 % (x1, y1, x2, y2, stroke, sw, extra))

    def text(self, x, y, s, size=13, fill=None, weight=None, anchor=None, italic=False, length=None):
        fill = fill or self.p["text"]
        attrs = 'x="%g" y="%g" font-size="%g" fill="%s"' % (x, y, size, fill)
        if length:
            # Pin runs that must line up with a drawn box (search hit highlights).
            attrs += ' textLength="%g" lengthAdjust="spacingAndGlyphs"' % length
        if weight:
            attrs += ' font-weight="%s"' % weight
        if anchor:
            attrs += ' text-anchor="%s"' % anchor
        if italic:
            attrs += ' font-style="italic"'
        self.add("<text %s>%s</text>" % (attrs, escape(s)))

    def path(self, d, stroke, sw=1.5, fill="none"):
        self.add('<path d="%s" fill="%s" stroke="%s" stroke-width="%g" stroke-linecap="round" '
                 'stroke-linejoin="round"/>' % (d, fill, stroke, sw))

    def icon(self, name, x, y, color, size=16):
        """Simplified Lucide-like glyphs on a 16 px grid (wireframe stand-ins)."""
        s = size / 16
        P = lambda pts: " ".join("%s%g %g" % (c, x + a * s, y + b * s) for c, a, b in pts)
        if name == "chev-r":
            self.path(P([("M", 6, 4), ("L", 10, 8), ("L", 6, 12)]), color)
        elif name == "chev-d":
            self.path(P([("M", 4, 6), ("L", 8, 10), ("L", 12, 6)]), color)
        elif name == "left":
            self.path(P([("M", 10, 3), ("L", 5, 8), ("L", 10, 13)]), color)
        elif name == "right":
            self.path(P([("M", 6, 3), ("L", 11, 8), ("L", 6, 13)]), color)
        elif name == "search":
            self.add('<circle cx="%g" cy="%g" r="%g" fill="none" stroke="%s" stroke-width="1.5"/>'
                     % (x + 7 * s, y + 7 * s, 4.5 * s, color))
            self.path(P([("M", 10.5, 10.5), ("L", 14, 14)]), color)
        elif name == "plus":
            self.path(P([("M", 8, 3), ("L", 8, 13), ("M", 3, 8), ("L", 13, 8)]), color)
        elif name == "x":
            self.path(P([("M", 4, 4), ("L", 12, 12), ("M", 12, 4), ("L", 4, 12)]), color)
        elif name == "folder":
            self.path(P([("M", 2, 4), ("L", 6, 4), ("L", 7.5, 5.5), ("L", 14, 5.5), ("L", 14, 13),
                         ("L", 2, 13), ("L", 2, 4)]), color)
        elif name == "smart":
            self.path(P([("M", 2, 4), ("L", 6, 4), ("L", 7.5, 5.5), ("L", 14, 5.5), ("L", 14, 13),
                         ("L", 2, 13), ("L", 2, 4)]), color)
            self.path(P([("M", 6, 9.5), ("L", 10, 9.5), ("M", 8, 7.5), ("L", 8, 11.5)]), color, 1.2)
        elif name == "file":
            self.path(P([("M", 4, 2), ("L", 10, 2), ("L", 13, 5), ("L", 13, 14), ("L", 4, 14),
                         ("L", 4, 2), ("M", 6.5, 8), ("L", 10.5, 8), ("M", 6.5, 11), ("L", 10.5, 11)]), color)
        elif name == "library":
            self.path(P([("M", 3, 3), ("L", 3, 13), ("M", 6, 3), ("L", 6, 13), ("M", 9, 4),
                         ("L", 12.5, 12.5)]), color)
        elif name == "clock":
            self.add('<circle cx="%g" cy="%g" r="%g" fill="none" stroke="%s" stroke-width="1.5"/>'
                     % (x + 8 * s, y + 8 * s, 6 * s, color))
            self.path(P([("M", 8, 5), ("L", 8, 8), ("L", 10.5, 9.5)]), color)
        elif name == "star":
            self.path(P([("M", 8, 2), ("L", 9.8, 6), ("L", 14, 6.3), ("L", 10.8, 9.2), ("L", 11.8, 13.5),
                         ("L", 8, 11.2), ("L", 4.2, 13.5), ("L", 5.2, 9.2), ("L", 2, 6.3), ("L", 6.2, 6),
                         ("L", 8, 2)]), color, 1.3)
        elif name == "gear":
            self.add('<circle cx="%g" cy="%g" r="%g" fill="none" stroke="%s" stroke-width="1.5"/>'
                     % (x + 8 * s, y + 8 * s, 2.2 * s, color))
            self.add('<circle cx="%g" cy="%g" r="%g" fill="none" stroke="%s" stroke-width="1.5" '
                     'stroke-dasharray="2.2 1.6"/>' % (x + 8 * s, y + 8 * s, 5.6 * s, color))
        elif name == "trash":
            self.path(P([("M", 3, 4.5), ("L", 13, 4.5), ("M", 6, 4.5), ("L", 6.5, 2.5), ("L", 9.5, 2.5),
                         ("L", 10, 4.5), ("M", 4.5, 4.5), ("L", 5.2, 14), ("L", 10.8, 14), ("L", 11.5, 4.5)]), color)
        elif name == "tag":
            self.path(P([("M", 2, 2), ("L", 8, 2), ("L", 14, 8), ("L", 8, 14), ("L", 2, 8), ("L", 2, 2)]), color, 1.3)
        elif name == "note":
            self.path(P([("M", 3, 2), ("L", 13, 2), ("L", 13, 10), ("L", 9, 14), ("L", 3, 14), ("L", 3, 2),
                         ("M", 9, 14), ("L", 9, 10), ("L", 13, 10)]), color, 1.3)
        elif name == "split":
            self.rect(x + 2 * s, y + 3 * s, 12 * s, 10 * s, "none", color, rx=1.5, sw=1.4)
            self.line(x + 8 * s, y + 3 * s, x + 8 * s, y + 13 * s, color, 1.4)
        elif name == "panel":
            self.rect(x + 2 * s, y + 3 * s, 12 * s, 10 * s, "none", color, rx=1.5, sw=1.4)
            self.line(x + 10 * s, y + 3 * s, x + 10 * s, y + 13 * s, color, 1.4)
        elif name == "sidebar":
            self.rect(x + 2 * s, y + 3 * s, 12 * s, 10 * s, "none", color, rx=1.5, sw=1.4)
            self.line(x + 6 * s, y + 3 * s, x + 6 * s, y + 13 * s, color, 1.4)
        elif name == "more":
            for cx in (4, 8, 12):
                self.add('<circle cx="%g" cy="%g" r="%g" fill="%s"/>' % (x + cx * s, y + 8 * s, 1.2 * s, color))
        elif name == "pin":
            self.path(P([("M", 6, 2), ("L", 10, 2), ("L", 9.5, 7), ("L", 12, 9.5), ("L", 4, 9.5),
                         ("L", 6.5, 7), ("L", 6, 2), ("M", 8, 9.5), ("L", 8, 14)]), color, 1.3)
        elif name == "alert":
            self.path(P([("M", 8, 2), ("L", 14.5, 13.5), ("L", 1.5, 13.5), ("L", 8, 2), ("M", 8, 6.5),
                         ("L", 8, 9.5)]), color, 1.4)
            self.add('<circle cx="%g" cy="%g" r="%g" fill="%s"/>' % (x + 8 * s, y + 11.6 * s, 0.9 * s, color))
        elif name == "refresh":
            self.path("M%g %g A%g %g 0 1 1 %g %g" % (x + 13 * s, y + 8 * s, 5 * s, 5 * s, x + 11.5 * s, y + 4.5 * s)
                      + " " + P([("M", 13, 2.5), ("L", 12, 5), ("L", 9.5, 4.5)]), color)
        elif name == "minus":
            self.path(P([("M", 3, 8), ("L", 13, 8)]), color)
        elif name == "pencil":
            self.path(P([("M", 3, 13), ("L", 3.5, 10.5), ("L", 11, 3), ("L", 13, 5), ("L", 5.5, 12.5),
                         ("L", 3, 13)]), color, 1.3)
        elif name == "maximize":
            self.path(P([("M", 9.5, 2.5), ("L", 13.5, 2.5), ("L", 13.5, 6.5), ("M", 6.5, 13.5), ("L", 2.5, 13.5),
                         ("L", 2.5, 9.5), ("M", 13.5, 2.5), ("L", 9, 7), ("M", 2.5, 13.5), ("L", 7, 9)]), color, 1.3)
        elif name == "dot":
            self.add('<circle cx="%g" cy="%g" r="%g" fill="%s"/>' % (x + 8 * s, y + 8 * s, 3.5 * s, color))
        else:
            self.rect(x + 2 * s, y + 2 * s, 12 * s, 12 * s, "none", color, rx=3, sw=1.3)

    def render(self, width, height):
        return ('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="0 0 %d %d" '
                'font-family="%s">\n%s\n</svg>\n' % (width, height, width, height, escape(FONT, quote=True),
                                                    "\n".join(self.items)))


def text_width(s, size):
    return len(s) * size * 0.6


# ---------------------------------------------------------------- components


def button(svg, x, y, label, m, kind="secondary", icon=None, key=None):
    p = svg.p
    h = m["control"]
    w = 12 + (18 if icon else 0) + text_width(label, m["body"]) + (text_width(key, m["small"]) + 10 if key else 0) + 12
    if not label:
        w = h
    fill, stroke, fg = p["surface"], p["button_border"], p["accent_text"]
    if kind == "primary":
        fill, stroke, fg = p["accent"], p["accent"], p["on_accent"]
    elif kind == "ghost":
        fill, stroke, fg = "none", None, p["text"]
    svg.rect(x, y, w, h, fill, stroke, rx=RADIUS)
    cx = x + (w - 16) / 2 if not label else x + 10
    if icon:
        svg.icon(icon, cx, y + (h - 16) / 2, fg)
        cx += 20
    if label:
        svg.text(cx, y + h / 2 + m["body"] * 0.36, label, m["body"], fg, 500 if kind == "primary" else None)
    if key:
        svg.text(x + w - 10, y + h / 2 + m["small"] * 0.36, key, m["small"], p["muted"], anchor="end")
    return w


def chip(svg, x, y, label, m, active=False, close=False, h=None):
    p = svg.p
    h = h or m["control"] - 4
    w = 10 + text_width(label, m["small"]) + (16 if close else 0) + 10
    svg.rect(x, y, w, h, p["accent_soft"] if active else p["sidebar"], None, rx=h / 2)
    svg.text(x + 10, y + h / 2 + m["small"] * 0.36, label, m["small"], p["accent_text"] if active else p["text"])
    if close:
        svg.icon("x", x + w - 20, y + (h - 12) / 2, p["accent_text"] if active else p["muted"], 12)
    return w


def segmented(svg, x, y, labels, active, m):
    p = svg.p
    h = m["control"]
    widths = [text_width(l, m["small"]) + 20 for l in labels]
    svg.rect(x, y, sum(widths) + 4, h, p["sidebar"], None, rx=RADIUS)
    cx = x + 2
    for label, w in zip(labels, widths):
        if label == active:
            svg.rect(cx, y + 2, w, h - 4, p["surface"], p["border"], rx=RADIUS - 2)
        svg.text(cx + w / 2, y + h / 2 + m["small"] * 0.36, label, m["small"],
                 p["text"] if label == active else p["muted"], 500 if label == active else None, "middle")
        cx += w
    return sum(widths) + 4


def badge(svg, x, y, n):
    """Annotation marker: inverted text colours so it reads as a note on the wireframe."""
    p = svg.p
    svg.add('<circle cx="%g" cy="%g" r="10" fill="%s" stroke="%s" stroke-width="2"/>' % (x, y, p["text"], p["surface"]))
    svg.text(x, y + 4, str(n), 11, p["surface"], 700, "middle")


def dim_v(svg, x, y1, y2, label):
    p = svg.p
    svg.line(x, y1 + 1, x, y2 - 1, p["muted"], 1)
    svg.line(x - 4, y1 + 0.5, x + 4, y1 + 0.5, p["muted"], 1)
    svg.line(x - 4, y2 - 0.5, x + 4, y2 - 0.5, p["muted"], 1)
    svg.text(x - 7, (y1 + y2) / 2 + 4, label, 11, p["muted"], anchor="end")


def dim_h(svg, x1, x2, y, label):
    p = svg.p
    svg.line(x1 + 1, y, x2 - 1, y, p["muted"], 1)
    svg.line(x1 + 0.5, y - 4, x1 + 0.5, y + 4, p["muted"], 1)
    svg.line(x2 - 0.5, y - 4, x2 - 0.5, y + 4, p["muted"], 1)
    svg.text((x1 + x2) / 2, y - 6, label, 11, p["muted"], anchor="middle")


# ---------------------------------------------------------------- sample data

PAPERS = [
    ("Tanaka et al.", "Grain boundary transport in garnet electrolytes", "2024", "Electrochimica Acta", True),
    ("Jones et al.", "Dendrite suppression by interlayers", "2022", "", True),
    ("Novak", "High-entropy oxides for cathodes", "2016", "Nature Energy", False),
    ("Kowalski", "Sodium-ion cathodes: a review", "2021", "Solid State Ionics", False),
    ("Abe", "Solid electrolyte interphase on lithium", "2018", "J. Power Sources", True),
    ("Larsen et al.", "Interfacial impedance of LLZO", "2023", "ACS Nano", False),
    ("Lopez", "Garnet LLZO stability in air", "2019", "J. Power Sources", True),
    ("Ito et al.", "Operando X-ray imaging of plating", "2018", "Electrochimica Acta", False),
    ("Brown", "Magnesium plating and stripping", "2025", "Electrochimica Acta", False),
    ("Kim et al.", "Machine-learned interatomic potentials", "2020", "Solid State Ionics", True),
    ("Chen et al.", "Solid electrolyte interphase chemistry", "2023", "", False),
    ("Müller et al.", "Sodium-ion cathodes in pouch cells", "2024", "", False),
    ("Fischer et al.", "Garnet LLZO stability under cycling", "2016", "Nature Energy", True),
    ("Hansen et al.", "Interfacial impedance spectroscopy", "2025", "Nature Energy", False),
    ("Sato", "Lithium metal anodes at low temperature", "2021", "Joule", True),
    ("Weber et al.", "Polymer electrolytes for solid cells", "2022", "Macromolecules", False),
    ("Garcia", "Cathode coatings by ALD", "2020", "Chem. Mater.", True),
    ("Rossi et al.", "Sulfide electrolytes and moisture", "2024", "ACS Energy Lett.", False),
    ("Nguyen", "Pressure effects in solid-state cells", "2023", "Joule", True),
    ("Olsen et al.", "Thermal runaway of solid cells", "2019", "J. Power Sources", False),
]


def fit(s, width, size):
    max_chars = int(width / (size * 0.6))
    return s if len(s) <= max_chars else s[:max(max_chars - 1, 1)] + "…"


# ---------------------------------------------------------------- shell frame


def shell(svg, ox, oy, W, H, m, *, nav="docked", nav_w=220, inspector="docked", ins_w=320,
          tabs=(), breadcrumb=(), actions=None, main=None, inspector_fn=None, status=("", ""),
          search_scope="Reading list", search_text="", search_focus=False, nav_active="Library",
          tree_active="Reading list", badges=True, narrow=False):
    p = svg.p
    hh, th, tb, sh = m["header"], m["tabs"], m["toolbar"], m["status"]
    left = nav_w if nav == "docked" else 48
    right = ins_w if inspector == "docked" else 0
    # window
    svg.rect(ox, oy, W, H, p["canvas"], p["border"], rx=10)
    svg.add('<clipPath id="win%d"><rect x="%g" y="%g" width="%g" height="%g" rx="10"/></clipPath>'
            % (len(svg.items), ox, oy, W, H))
    clip = "win%d" % (len(svg.items) - 1)
    svg.add('<g clip-path="url(#%s)">' % clip)

    # 1 global header
    svg.rect(ox, oy, W, hh, p["surface"])
    svg.line(ox, oy + hh - 0.5, ox + W, oy + hh - 0.5, p["border"])
    for i in range(3):
        svg.add('<circle cx="%g" cy="%g" r="6" fill="%s"/>' % (ox + 18 + i * 20, oy + hh / 2, p["border"]))
    cy = oy + (hh - m["control"]) / 2
    bx = ox + 80
    for icon_name, enabled in (("left", True), ("right", False)):
        svg.rect(bx, cy, m["control"], m["control"], "none", None, rx=RADIUS)
        svg.icon(icon_name, bx + (m["control"] - 16) / 2, cy + (m["control"] - 16) / 2,
                 p["text"] if enabled else p["disabled_text"])
        bx += m["control"] + 4
    # search field (one component; scope chip on the left)
    fw = 520 if not narrow else W - 80 - 64 - 2 * m["control"] - 96
    fx = ox + max(left + 16, (W - fw) / 2) if not narrow else bx + 8
    svg.rect(fx, cy, fw, m["control"], p["surface"], p["accent"] if search_focus else p["input_border"],
             rx=RADIUS, sw=2 if search_focus else 1)
    svg.icon("search", fx + 8, cy + (m["control"] - 16) / 2, p["muted"])
    scope_label = ("In: " + search_scope + " ▾") if search_scope else "All library ▾"
    cw = chip(svg, fx + 30, cy + 3, scope_label, m, active=True, h=m["control"] - 6)
    if search_text:
        svg.text(fx + 38 + cw, cy + m["control"] / 2 + m["body"] * 0.36, search_text, m["body"])
        if search_focus:
            tx = fx + 38 + cw + text_width(search_text, m["body"]) + 1
            svg.line(tx, cy + 6, tx, cy + m["control"] - 6, p["text"], 1.2)
    else:
        svg.text(fx + 38 + cw, cy + m["control"] / 2 + m["body"] * 0.36,
                 fit("Search papers, PDF text and notes", fw - cw - 90, m["body"]), m["body"], p["muted"])
    svg.text(fx + fw - 10, cy + m["control"] / 2 + m["small"] * 0.36, "⌘F", m["small"], p["muted"], anchor="end")
    rx = ox + W - 12
    if narrow:
        rx -= m["control"]
        svg.rect(rx, cy, m["control"], m["control"], p["accent"], None, rx=RADIUS)
        svg.icon("plus", rx + (m["control"] - 16) / 2, cy + (m["control"] - 16) / 2, p["on_accent"])
        rx -= m["control"] + 8
        svg.rect(rx, cy, m["control"], m["control"], p["surface"], p["button_border"], rx=RADIUS)
        svg.text(rx + m["control"] / 2, cy + m["control"] / 2 + 4, "⌘K", 11, p["accent_text"], anchor="middle")
    else:
        w = text_width("Add", m["body"]) + 46
        rx -= w
        button(svg, rx, cy, "Add", m, "primary", "plus")
        w = text_width("Commands", m["body"]) + text_width("⌘K", m["small"]) + 34
        rx -= w + 8
        button(svg, rx, cy, "Commands", m, key="⌘K")

    # 2/3 navigation
    ny = oy + hh
    svg.rect(ox, ny, left, H - hh - sh, p["sidebar"])
    svg.line(ox + left - 0.5, ny, ox + left - 0.5, oy + H - sh, p["border"])
    global_nav = [("library", "Library"), ("search", "Search"), ("clock", "Recents"), ("star", "Favorites")]
    if nav == "docked":
        y = ny + 8
        for icon_name, label in global_nav:
            active = label == nav_active
            if active:
                svg.rect(ox + 8, y, left - 16, m["row"], p["accent_soft"], None, rx=RADIUS)
            svg.icon(icon_name, ox + 18, y + (m["row"] - 16) / 2, p["accent_text"] if active else p["text"])
            svg.text(ox + 42, y + m["row"] / 2 + m["body"] * 0.36, label, m["body"],
                     p["accent_text"] if active else p["text"], 600 if active else None)
            y += m["row"]
        y += 8
        svg.line(ox + 16, y, ox + left - 16, y, p["border"])
        y += 12
        svg.text(ox + 18, y + 10, "COLLECTIONS", m["caption"], p["muted"], 600)
        svg.icon("plus", ox + left - 32, y, p["muted"], 14)
        y += 20
        tree = [(0, "chev-d", "folder", "Reading list"), (0, "chev-d", "folder", "Thesis"),
                (1, None, "folder", "Chapter 2"), (1, None, "folder", "Chapter 3"),
                (0, "chev-r", "folder", "Group meeting"), (0, None, "smart", "2024 · SEI (smart)"),
                (0, None, "trash", "Trash")]
        for depth, chev, icon_name, label in tree:
            active = label == tree_active
            if active:
                svg.rect(ox + 8, y, left - 16, m["row"], p["accent_soft"], None, rx=RADIUS)
            ix = ox + 14 + depth * 16
            if chev:
                svg.icon(chev, ix, y + (m["row"] - 14) / 2, p["muted"], 14)
            svg.icon(icon_name, ix + 16, y + (m["row"] - m["glyph"]) / 2, p["accent_text"] if active else p["muted"], m["glyph"])
            svg.text(ix + 36, y + m["row"] / 2 + m["body"] * 0.36, fit(label, left - (ix - ox) - 44, m["body"]),
                     m["body"], p["accent_text"] if active else p["text"], 600 if active else None)
            y += m["row"]
        y += 8
        svg.text(ox + 18, y + 10, "TAGS", m["caption"], p["muted"], 600)
        y += 20
        for label in ("#battery", "#sei", "#review"):
            svg.icon("tag", ox + 30, y + (m["row"] - m["glyph"]) / 2, p["muted"], m["glyph"])
            svg.text(ox + 50, y + m["row"] / 2 + m["body"] * 0.36, label, m["body"])
            y += m["row"]
        sy = oy + H - sh - 8 - m["row"]
        svg.line(ox + 16, sy - 8, ox + left - 16, sy - 8, p["border"])
        settings_active = nav_active == "Settings"
        if settings_active:
            svg.rect(ox + 8, sy, left - 16, m["row"], p["accent_soft"], None, rx=RADIUS)
        svg.icon("gear", ox + 18, sy + (m["row"] - 16) / 2, p["text"])
        svg.text(ox + 42, sy + m["row"] / 2 + m["body"] * 0.36, "Settings", m["body"])
        svg.text(ox + left - 16, sy + m["row"] / 2 + m["small"] * 0.36, "⌘,", m["small"], p["muted"], anchor="end")
    else:
        y = ny + 8
        for icon_name, label in global_nav + [("folder", "Collections")]:
            active = label == nav_active
            if active:
                svg.rect(ox + 8, y, 32, 32, p["accent_soft"], None, rx=RADIUS)
            svg.icon(icon_name, ox + 16, y + 8, p["accent_text"] if active else p["text"])
            y += 40
        svg.icon("gear", ox + 16, oy + H - sh - 40, p["text"])

    # 4 tab strip
    tx0 = ox + left
    ty = oy + hh
    svg.rect(tx0, ty, W - left, th, p["surface_alt"])
    svg.line(tx0, ty + th - 0.5, ox + W, ty + th - 0.5, p["border"])
    x = tx0 + 4
    tab_area = W - left - 4 - 40
    for t in tabs:
        icon_name, label, active, pinned = t
        w = 200 if not narrow else 150
        if pinned:
            w = 40
        if x + w > tx0 + tab_area:
            break
        if active:
            svg.rect(x, ty + 3, w, th - 3, p["accent_soft"], None, rx=RADIUS)
            svg.rect(x, ty + 3 + th - 3 - 2, w, 2, p["accent"])
        svg.icon(icon_name, x + 12, ty + (th - 16) / 2 + 1, p["accent_text"] if active else p["muted"])
        if not pinned:
            svg.text(x + 34, ty + th / 2 + m["small"] * 0.36 + 1, fit(label, w - 60, m["small"] + 1), m["small"] + 1,
                     p["accent_text"] if active else p["text"], 600 if active else None)
            svg.icon("x", x + w - 22, ty + (th - 12) / 2 + 1, p["muted"], 12)
        else:
            svg.icon("pin", x + 26, ty + 4, p["muted"], 10)
        if not active:
            svg.line(x + w + 0.5, ty + 9, x + w + 0.5, ty + th - 8, p["divider"] if p is DARK else p["border"])
        x += w + 2
    svg.icon("plus", x + 8, ty + (th - 16) / 2, p["muted"])
    svg.icon("more" if narrow else "chev-d", ox + W - 28, ty + (th - 16) / 2, p["muted"])

    # 5/6 contextual toolbar with breadcrumb
    by = ty + th
    bw = W - left - right
    svg.rect(tx0, by, bw, tb, p["surface"])
    svg.line(tx0, by + tb - 0.5, tx0 + bw, by + tb - 0.5, p["divider"])
    x = tx0 + 12
    for i, crumb in enumerate(breadcrumb):
        last = i == len(breadcrumb) - 1
        svg.text(x, by + tb / 2 + m["body"] * 0.36, crumb, m["body"], p["text"] if last else p["muted"], 600 if last else None)
        x += text_width(crumb, m["body"]) + 6
        if not last:
            svg.icon("chev-r", x, by + (tb - 12) / 2, p["muted"], 12)
            x += 18
    crumb_end = x
    if actions:
        actions(svg, tx0, by, bw, tb, crumb_end)

    # 7 main pane
    my = by + tb
    mh = H - hh - th - tb - sh
    svg.rect(tx0, my, bw, mh, p["surface"])
    if main:
        main(svg, tx0, my, bw, mh)

    # 8 inspector
    if inspector == "docked":
        ix = ox + W - ins_w
        svg.rect(ix, ty + th, ins_w, H - hh - th - sh, p["surface"])
        svg.line(ix + 0.5, ty + th, ix + 0.5, oy + H - sh, p["border"])
        if inspector_fn:
            inspector_fn(svg, ix, ty + th, ins_w, H - hh - th - sh)
    elif inspector == "overlay":
        ix = ox + W - ins_w
        iy = ty + th
        svg.rect(tx0, iy, W - left, H - hh - th - sh, p["scrim_rgba"])
        sh_ = "0 4px 16px"
        svg.add('<rect x="%g" y="%g" width="%g" height="%g" fill="%s" filter="url(#floating)"/>'
                % (ix, iy, ins_w, H - hh - th - sh, p["surface"]))
        svg.line(ix + 0.5, iy, ix + 0.5, oy + H - sh, p["border"])
        if inspector_fn:
            inspector_fn(svg, ix, iy, ins_w, H - hh - th - sh)

    # 9 status bar
    sy = oy + H - sh
    svg.rect(ox, sy, W, sh, p["surface_alt"])
    svg.line(ox, sy + 0.5, ox + W, sy + 0.5, p["border"])
    svg.icon("dot", ox + 12, sy + (sh - 16) / 2, p["accent"])
    svg.text(ox + 34, sy + sh / 2 + m["small"] * 0.36, status[0], m["small"], p["muted"])
    svg.text(ox + W - 12, sy + sh / 2 + m["small"] * 0.36, status[1], m["small"], p["muted"], anchor="end")
    svg.add("</g>")

    geometry = dict(left=left, right=right, hh=hh, th=th, tb=tb, sh=sh, tx0=tx0, ty=ty, by=by, my=my, mh=mh)
    if badges:
        b = lambda n, x, y: badge(svg, x, y, n)
        b(1, ox + 80 + 2 * m["control"] + 20, oy + hh / 2)
        if nav == "docked":
            b(2, ox + left - 22, ny + 8 + m["row"] / 2)
            b(3, ox + left - 50, ny + 8 + 4 * m["row"] + 26)
        else:
            b(2, ox + left - 4, ny + 28)
        b(4, ox + W - 56, ty + th / 2)
        b(5, crumb_end + 4, by + tb / 2)
        b(6, crumb_end + 30, by + tb / 2)
        b(7, tx0 + bw / 2, my + mh - 24)
        if inspector != "hidden":
            b(8, ox + W - 16, ty + th + 16)
        b(9, ox + W / 2, sy + sh / 2)
    return geometry


# ---------------------------------------------------------------- main panes

COLS = [("Author", 160), ("Title", None), ("Year", 60), ("Journal", 170), ("PDF", 50)]


def library_main_factory(selected=(0,), focus=0, draft=(), rows=None, sort="Year"):
    def draw(svg, x, y, w, h):
        library_table(svg, x, y, w, h, selected, focus, draft, rows, sort)
    draw.__name__ = "library_main"
    return draw


def library_main(svg, x, y, w, h):
    library_table(svg, x, y, w, h, (0,), 0, (), None, "Year")


def library_table(svg, x, y, w, h, selected, focus, draft, rows, sort, m=None):
    p = svg.p
    m = m or CURRENT_M[0]
    rh = m["row"]
    fixed = sum(c[1] for c in COLS if c[1])
    title_w = max(w - fixed, 120)
    widths = [c[1] or title_w for c in COLS]
    if w < fixed + 120:  # narrow: drop Journal first
        widths = [140, w - 140 - 60 - 50, 60, 0, 50]
    svg.rect(x, y, w, rh, p["surface_alt"])
    svg.line(x, y + rh - 0.5, x + w, y + rh - 0.5, p["border"])
    cx = x
    for (name, _), cw in zip(COLS, widths):
        if cw == 0:
            continue
        svg.text(cx + 12, y + rh / 2 + m["small"] * 0.36, name, m["small"], p["muted"], 600)
        if name == sort:
            svg.icon("chev-d", cx + 14 + text_width(name, m["small"]), y + (rh - 12) / 2, p["muted"], 12)
        cx += cw
    ry = y + rh
    data = rows or PAPERS
    i = 0
    while ry + rh <= y + h and i < len(data):
        author, title, year, journal, has_pdf = data[i]
        fill = p["row_alt"] if i % 2 else p["surface"]
        if i in selected:
            fill = p["accent_soft"]
        svg.rect(x, ry, w, rh, fill)
        if i == focus and selected:
            svg.rect(x + 1, ry + 1, w - 2, rh - 2, "none", p["accent"], rx=2, sw=1.5)
        cells = [author, title, year, journal, ""]
        cx = x
        for k, (cell, cw) in enumerate(zip(cells, widths)):
            if cw == 0:
                continue
            color = p["text"] if k == 1 or i in selected else p["muted"]
            if k == 1 and i in draft:
                chip(svg, cx + 8, ry + (rh - 18) / 2, "Draft", m, active=False, h=18)
                svg.text(cx + 58, ry + rh / 2 + m["body"] * 0.36, fit(cell, cw - 66, m["body"]), m["body"], color)
            elif cell:
                svg.text(cx + 12, ry + rh / 2 + m["body"] * 0.36, fit(cell, cw - 20, m["body"]), m["body"], color)
            if k == 4 and has_pdf:
                svg.rect(cx + 10, ry + (rh - 16) / 2, 30, 16, p["danger_soft"], p["danger_border"], rx=3)
                svg.text(cx + 25, ry + rh / 2 + 3.5, "PDF", 9.5, p["danger"], 600, "middle")
            cx += cw
        ry += rh
        i += 1
    return ry


CURRENT_M = [COMFORTABLE]


def library_actions(labels, count):
    def draw(svg, x, y, w, h, crumb_end):
        p, m = svg.p, CURRENT_M[0]
        by = y + (h - m["control"]) / 2
        svg.text(crumb_end + 48, by + m["control"] / 2 + m["small"] * 0.36, "%d of 24 selected" % count,
                 m["small"], p["muted"])
        rx = x + w - 12 - (text_width("Table", m["body"]) + 42)
        button(svg, rx, by, "Table", m, icon="library")
        svg.icon("chev-d", rx + text_width("Table", m["body"]) + 24, by + (m["control"] - 12) / 2, p["muted"], 12)
        rx -= 12
        svg.line(rx, by + 4, rx, by + m["control"] - 4, p["border"])
        rx -= 8 + m["control"]
        button(svg, rx, by, "", m, icon="more")
        for label, icon_name in reversed(labels):
            bw = 12 + (18 if icon_name else 0) + text_width(label, m["body"]) + 12
            rx -= bw + 8
            button(svg, rx, by, label, m, icon=icon_name)
    return draw


library_actions_single = library_actions([("Open", "file"), ("Cite", None), ("Edit", "pencil")], 1)
library_actions_multi = library_actions([("Add to…", "folder"), ("Tag", "tag"), ("Cite", None)], 3)


# ---------------------------------------------------------------- inspector


def section(svg, x, y, w, title, m, open_=True, count=None, empty=None):
    p = svg.p
    rh = m["row"]
    svg.line(x, y + 0.5, x + w, y + 0.5, p["divider"])
    svg.icon("chev-d" if open_ else "chev-r", x + 12, y + (rh - 14) / 2, p["muted"], 14)
    svg.text(x + 32, y + rh / 2 + m["body"] * 0.36, title, m["body"], p["text"], 600)
    if count is not None:
        svg.text(x + w - 16, y + rh / 2 + m["small"] * 0.36, str(count), m["small"], p["muted"], anchor="end")
    y += rh
    if empty and open_:
        svg.text(x + 32, y + 14, empty, m["small"], p["muted"], italic=True)
        y += 26
    return y


def kv(svg, x, y, w, rows, m):
    p = svg.p
    for k, v in rows:
        svg.text(x + 32, y + 15, k, m["small"], p["muted"])
        svg.text(x + 120, y + 15, fit(v, w - 136, m["small"]), m["small"], p["text"])
        y += 22
    return y + 6


def inspector_single(svg, x, y, w, h, draft=False, m=None, paper=0):
    p = svg.p
    m = m or CURRENT_M[0]
    author, title, year, journal, _ = PAPERS[paper]
    pad = 16
    cy = y + pad
    if draft:
        svg.rect(x + pad, cy, w - 2 * pad, 28, p["warn_bg"], p["warn_border"], rx=RADIUS)
        svg.text(x + pad + 10, cy + 18, "Unsaved draft", m["small"], p["warn_text"], 600)
        svg.text(x + w - pad - 10, cy + 18, "Review & save · Discard", m["small"], p["warn_text"], anchor="end")
        cy += 40
    words = title.split()
    lines, line = [], ""
    for word in words:
        if text_width(line + " " + word, m["title"]) > w - 2 * pad:
            lines.append(line)
            line = word
        else:
            line = (line + " " + word).strip()
    lines.append(line)
    for l in lines[:2]:
        cy += m["title"] + 5
        svg.text(x + pad, cy, l, m["title"], p["text"], 600)
    cy += 20
    svg.text(x + pad, cy, "Tanaka H., Sato K., Weber L. et al.", m["small"], p["muted"])
    cy += 18
    svg.text(x + pad, cy, "%s · %s" % (year, journal or "—"), m["small"], p["muted"])
    cy += 14
    bx = x + pad
    bx += button(svg, bx, cy, "Open PDF", m, "primary", "file") + 8
    bx += button(svg, bx, cy, "Copy citation", m) + 8
    button(svg, bx, cy, "", m, icon="more")
    cy += m["control"] + 14
    cy = section(svg, x, cy, w, "Metadata", m, True)
    cy = kv(svg, x, cy, w, [("Type", "Journal article"), ("DOI", "10.1016/j.electacta.2024.0142"),
                            ("Volume", "431"), ("Pages", "1–12"), ("Added", "2026-11-02")], m)
    cy = section(svg, x, cy, w, "Abstract", m, False)
    cy = section(svg, x, cy, w, "Attachments", m, True, 2)
    for name, note in (("main.pdf", "14 pages"), ("supporting-info.pdf", "Supporting information")):
        svg.icon("file", x + 32, cy + 3, p["muted"], m["glyph"])
        svg.text(x + 54, cy + 14, name, m["small"], p["accent_text"])
        svg.text(x + w - 16, cy + 14, note, m["small"], p["muted"], anchor="end")
        cy += 24
    cy += 4
    cy = section(svg, x, cy, w, "Collections", m, True, 2)
    svg.text(x + 32, cy + 14, "Reading list · Thesis › Chapter 2", m["small"], p["text"])
    cy += 26
    cy = section(svg, x, cy, w, "Tags", m, True, 2)
    tx = x + 32
    for t in ("#battery", "#sei"):
        tx += chip(svg, tx, cy + 2, t, m, h=20) + 6
    tx += chip(svg, tx, cy + 2, "+", m, h=20)
    cy += 30
    cy = section(svg, x, cy, w, "Notes & annotations", m, False, 3)
    cy = section(svg, x, cy, w, "Related papers", m, True, empty="Not available yet (M7)")
    return cy


def inspector_multi(svg, x, y, w, h, m=None):
    p = svg.p
    m = m or CURRENT_M[0]
    pad = 16
    cy = y + pad + m["title"]
    svg.text(x + pad, cy, "3 papers selected", m["title"], p["text"], 600)
    cy += 20
    svg.text(x + pad, cy, "Select one paper to edit its fields.", m["small"], p["muted"])
    cy += 14
    bx = x + pad
    bx += button(svg, bx, cy, "Copy 3 citations", m) + 8
    button(svg, bx, cy, "Export…", m)
    cy += m["control"] + 8
    bx = x + pad
    bx += button(svg, bx, cy, "Add to collection", m, icon="folder") + 8
    button(svg, bx, cy, "Tag", m, icon="tag")
    cy += m["control"] + 14
    cy = section(svg, x, cy, w, "Selection", m, True, 3)
    for author, title, year, *_ in (PAPERS[0], PAPERS[4], PAPERS[6]):
        svg.text(x + 32, cy + 14, fit("%s (%s) %s" % (author, year, title), w - 48, m["small"]), m["small"])
        cy += 22
    cy += 4
    cy = section(svg, x, cy, w, "In common", m, True)
    cy = kv(svg, x, cy, w, [("Collections", "Reading list"), ("Tags", "#battery"), ("Years", "2018–2024"),
                            ("With PDF", "3 of 3")], m)
    cy = section(svg, x, cy, w, "Danger zone", m, False)
    return cy


def inspector_empty(svg, x, y, w, h, m=None):
    p = svg.p
    m = m or CURRENT_M[0]
    cy = y + h * 0.32
    svg.rect(x + w / 2 - 20, cy, 40, 40, p["sidebar"], None, rx=RADIUS * 2)
    svg.icon("panel", x + w / 2 - 8, cy + 12, p["muted"])
    cy += 62
    svg.text(x + w / 2, cy, "No paper selected", m["body"], p["text"], 600, "middle")
    svg.text(x + w / 2, cy + 20, "Select a row to see its details here.", m["small"], p["muted"], anchor="middle")
    svg.text(x + w / 2, cy + 38, "↑↓ select · ↩ open · ⌘B / ⌥⌘B panes", m["small"], p["muted"], anchor="middle")


# ---------------------------------------------------------------- pages


def page(name, title, subtitle, p, W, H, draw, legend, extra_h=0):
    svg = Svg(p)
    width = max(MARGIN_L + W + 40, 1000)
    columns = 2 if W >= 900 else 1
    rows = (len(legend) + columns - 1) // columns
    height = MARGIN_T + H + 40 + 22 * rows + 24 + extra_h
    svg.rect(0, 0, width, height, p["canvas"])
    # #87 shadow(scheme, Elevation::Floating): offset 4, blur 16, 0x0f172a33 / 0x00000099.
    color, opacity = ("#0f172a", "0.2") if p is LIGHT else ("#000000", "0.6")
    svg.add('<defs><filter id="floating" x="-20%%" y="-20%%" width="140%%" height="140%%">'
            '<feDropShadow dx="0" dy="4" stdDeviation="8" flood-color="%s" flood-opacity="%s"/></filter></defs>'
            % (color, opacity))
    svg.text(MARGIN_L, 28, title, 18, p["text"], 700)
    svg.text(MARGIN_L, 50, subtitle, 12, p["muted"])
    draw(svg)
    ly = MARGIN_T + H + 40
    svg.text(MARGIN_L, ly, "Regions and sizes (GPUI logical px; colours: #87 %s palette)"
             % ("LIGHT" if p is LIGHT else "DARK"), 12, p["text"], 700)
    for i, item in enumerate(legend):
        col, row = divmod(i, rows)
        lx = MARGIN_L + col * (W / 2 + 10)
        yy = ly + 24 + row * 22
        if item[0]:
            badge(svg, lx + 10, yy - 4, item[0])
        svg.text(lx + 28, yy, item[1], 12, p["text"])
    (HERE / ("%s.svg" % name)).write_text(svg.render(int(width), int(height)))


STD_LEGEND = [
    (1, "Global header 36 · Back/Forward ⌘[ ⌘] · search ⌘F / ⇧⌘F · Commands ⌘K · Add"),
    (2, "Global navigation 220 (160–360) · Library, Search, Recents, Favorites; Settings ⌘,"),
    (3, "Collection tree · tree_item = row 32 · indent 16 · smart collections, Trash"),
    (4, "Tab strip 32 · tab 200 max / 96 min · pinned 40 · overflow menu"),
    (5, "Breadcrumb · in the toolbar, left; each crumb navigates"),
    (6, "Contextual toolbar 36 · controls 28 · actions follow selection (M6-17)"),
    (7, "Main pane ≥ 480 · tab content (list row 32, header row 32)"),
    (8, "Inspector 320 (300–700) · padding 16 · section header row 32"),
    (9, "Status bar 34 (#87 bar_height) · status, counts, jobs"),
]


def std_tabs(active):
    tabs = [("library", "Reading list", False, False), ("file", "Tanaka 2024 — main.pdf", False, False),
            ("search", "“interphase” in Reading list", False, False), ("note", "Note · Abe 2018 p. 4", False, False)]
    tabs = [(i, l, l == active, pn) for i, l, _, pn in tabs]
    return [("star", "Favorites", False, True)] + tabs


def write_library(name, p, mode="single"):
    CURRENT_M[0] = COMFORTABLE
    W, H = 1280, 800

    def draw(svg):
        sel = (0,) if mode == "single" else (0, 4, 6)
        foc = 0 if mode == "single" else 6
        g = shell(svg, MARGIN_L, MARGIN_T, W, H, COMFORTABLE,
                  tabs=std_tabs("Reading list"), breadcrumb=["Library", "Reading list"],
                  actions=library_actions_single if mode == "single" else library_actions_multi,
                  main=library_main_factory(sel, foc, draft=(1,)),
                  inspector_fn=inspector_single if mode == "single" else inspector_multi,
                  status=("Library ready · 24 papers in Reading list · %d selected" % len(sel),
                          "Local only — no network unless you ask · ⌘K commands · F6 regions"))
        dim_h(svg, MARGIN_L, MARGIN_L + 220, MARGIN_T - 8, "220")
        dim_h(svg, MARGIN_L + 220, MARGIN_L + W - 320, MARGIN_T - 8, "main (flex, ≥ 480)")
        dim_h(svg, MARGIN_L + W - 320, MARGIN_L + W, MARGIN_T - 8, "320")
        y = MARGIN_T
        for h, label in ((36, "header 36"), (32, "tabs 32"), (36, "toolbar 36"), (32, "head 32"), (32, "row 32")):
            dim_v(svg, MARGIN_L - 12, y, y + h, label)
            y += h
        dim_v(svg, MARGIN_L - 12, MARGIN_T + H - 34, MARGIN_T + H, "status 34")

    scheme = "Light" if p is LIGHT else "Dark"
    if mode == "single":
        title = "Library — one paper selected (%s, Comfortable, 1280 × 800)" % scheme
        sub = "Click selects and shows the paper in the Inspector; ↩ opens its PDF (or its Paper tab if it has none). Row 2 has an unsaved draft (M6-6)."
    else:
        title = "Library — several papers selected (%s, Comfortable, 1280 × 800)" % scheme
        sub = "⌘-click / ⇧-click select several; the toolbar and Inspector switch to bulk actions; single-paper editing is unavailable."
    page(name, title, sub, p, W, H, draw, STD_LEGEND)


def write_search(p):
    CURRENT_M[0] = COMFORTABLE
    W, H = 1280, 800
    m = COMFORTABLE

    def actions(svg, x, y, w, h, crumb_end):
        by = y + (h - m["control"]) / 2
        cx = crumb_end + 48
        cx += segmented(svg, cx, by, ["All", "Papers", "PDF text", "Notes"], "All", m) + 12
        for label in ("2020–2024", "Has PDF"):
            cx += chip(svg, cx, by + 2, label, m, active=True, close=True) + 6
        chip(svg, cx, by + 2, "+ Filter", m)

    def main(svg, x, y, w, h):
        p = svg.p
        svg.rect(x + 12, y + 10, w - 24, 32, p["info_bg"], None, rx=RADIUS)
        first = "Searching in Reading list (24 papers)."
        svg.text(x + 24, y + 30, first, m["small"], p["text"], 600, length=text_width(first, m["small"]))
        link = "Search the whole library instead (⇧⌘F)"
        svg.text(x + 32 + text_width(first, m["small"]), y + 30, link, m["small"], p["accent_text"],
                 length=text_width(link, m["small"]))
        svg.text(x + w - 24, y + 30, "12 papers · 31 hits", m["small"], p["muted"], anchor="end")
        cy = y + 54
        groups = [
            (PAPERS[4], [("p. 4", "…the ", "solid electrolyte interphase", " forms within the first cycle…"),
                         ("p. 7", "…thickness of the ", "interphase", " grows with temperature…")], 3),
            (PAPERS[10], [("Title", "Solid electrolyte ", "interphase", " chemistry")], 0),
            (PAPERS[0], [("p. 2", "…grain boundaries act as an ", "interphase", " for Li⁺…"),
                         ("Note", "my note: compare ", "interphase", " thickness with Abe 2018")], 1),
        ]
        for gi, ((author, title, year, journal, _), hits, more) in enumerate(groups):
            gh = 30 + 24 * len(hits) + (22 if more else 0) + 8
            if gi == 0:
                svg.rect(x, cy, w, gh, p["accent_soft"])
            svg.icon("file", x + 16, cy + 8, p["accent_text"] if gi == 0 else p["muted"])
            svg.text(x + 40, cy + 21, title, m["body"], p["text"], 600, length=text_width(title, m["body"]))
            svg.text(x + 40 + text_width(title, m["body"]) + 16, cy + 21, "%s · %s · %s" % (author, year, journal or "—"),
                     m["small"], p["muted"])
            svg.text(x + w - 16, cy + 21, "%d hits" % (len(hits) + more), m["small"], p["muted"], anchor="end")
            hy = cy + 30
            for where, pre, hit, post in hits:
                svg.text(x + 56, hy + 15, where, m["small"], p["accent_text"], 600)
                tx = x + 104
                pw_ = text_width(pre, m["small"])
                svg.text(tx, hy + 15, pre, m["small"], p["muted"], length=pw_)
                tx += pw_
                hw = text_width(hit, m["small"])
                svg.rect(tx - 1, hy + 2, hw + 2, 18, p["match_bg"], None, rx=2)
                svg.text(tx, hy + 15, hit, m["small"], p["text"], length=hw)
                svg.text(tx + hw, hy + 15, post, m["small"], p["muted"], length=text_width(post, m["small"]))
                hy += 24
            if more:
                svg.icon("chev-r", x + 52, hy + 4, p["muted"], 12)
                svg.text(x + 68, hy + 14, "%d more page%s" % (more, "s" if more > 1 else ""), m["small"], p["accent_text"])
                hy += 22
            cy += gh
            svg.line(x, cy - 0.5, x + w, cy - 0.5, p["divider"])
        svg.text(x + w / 2, cy + 28, "Enter on a hit opens the PDF at that page (adds to history). Short 1–2 character",
                 m["small"], p["muted"], anchor="middle")
        svg.text(x + w / 2, cy + 46, "Japanese terms run only on Enter (M6-7).", m["small"], p["muted"], anchor="middle")

    def draw(svg):
        shell(svg, MARGIN_L, MARGIN_T, W, H, m, tabs=std_tabs("“interphase” in Reading list"),
              breadcrumb=["Search", "Reading list"], actions=actions, main=main,
              inspector_fn=lambda s, *a: inspector_single(s, *a, paper=4), search_text="interphase",
              search_focus=True, nav_active="Search",
              status=("Search · 12 papers · 31 hits · history kept locally (clearable)", "Esc returns focus to the list"))

    page("search", "Search — scoped to a collection (Light, Comfortable, 1280 × 800)",
         "One search field (header) with a scope chip; results open in a Search tab keyed by its scope. ⌘K is the Command Palette, not search.",
         p, W, H, draw, STD_LEGEND[:4] + [
             (5, "Breadcrumb shows the scope: Search › Reading list"),
             (6, "Toolbar: target (All / Papers / PDF text / Notes) + filter chips (M6-7)"),
             (7, "Grouped hits: one row per paper, pages beneath, match_bg"),
             (8, "Inspector shows the paper of the selected result"),
             (9, "Status bar")])


def pdf_page(svg, x, y, w, h, p, highlight=True, number="3"):
    light = LIGHT
    svg.add('<rect x="%g" y="%g" width="%g" height="%g" fill="%s" filter="url(#floating)"/>'
            % (x, y, w, h, light["surface"]))
    cy = y + 40
    svg.rect(x + 40, cy, w * 0.6, 12, light["border"])
    cy += 30
    for i in range(int((h - 100) / 16)):
        lw = (w - 80) * (0.55 if i % 9 == 8 else 1)
        if highlight and i in (6, 7):
            svg.rect(x + 38, cy - 3, (w - 76) * (0.7 if i == 7 else 1), 12, light["match_bg"], opacity=0.85)
        svg.rect(x + 40, cy, lw, 6, light["divider"] if i % 9 != 8 else light["border"])
        cy += 16
        if i == 12:
            svg.rect(x + 40, cy, (w - 80) * 0.8, 110, light["surface_alt"], light["border"])
            cy += 126
        if cy > y + h - 40:
            break
    svg.text(x + w / 2, y + h - 16, number, 10, light["muted"], anchor="middle")


def write_pdf(p, name="pdf-dark"):
    CURRENT_M[0] = COMFORTABLE
    W, H = 1280, 800
    m = COMFORTABLE

    def actions(svg, x, y, w, h, crumb_end):
        p = svg.p
        c = m["control"]
        by = y + (h - c) / 2
        cx = crumb_end + 52
        button(svg, cx, by, "", m, icon="left")
        button(svg, cx + c + 4, by, "", m, icon="right")
        cx += 2 * c + 12
        svg.rect(cx, by, 40, c, p["surface"], p["input_border"], rx=RADIUS)
        svg.text(cx + 20, by + c / 2 + 4, "3", m["small"], anchor="middle")
        svg.text(cx + 46, by + c / 2 + 4, "/ 14", m["small"], p["muted"])
        cx += 84
        button(svg, cx, by, "", m, icon="minus")
        svg.rect(cx + c + 2, by, 56, c, p["surface"], p["input_border"], rx=RADIUS)
        svg.text(cx + c + 30, by + c / 2 + 4, "125 %", m["small"], anchor="middle")
        button(svg, cx + c + 60, by, "", m, icon="plus")
        rx = x + w - 12
        for icon_name in ("maximize", "split", "note", "pencil", "search"):
            rx -= c
            button(svg, rx, by, "", m, icon=icon_name)
            rx -= 6

    def main(svg, x, y, w, h):
        p = svg.p
        ow = 200
        svg.rect(x, y, ow, h, p["surface_alt"])
        svg.line(x + ow - 0.5, y, x + ow - 0.5, y + h, p["border"])
        svg.text(x + 14, y + 24, "OUTLINE", m["caption"], p["muted"], 600)
        cy = y + 36
        for depth, label, active in ((0, "1 Introduction", False), (0, "2 Methods", False), (1, "2.1 Synthesis", False),
                                     (1, "2.2 Impedance", True), (0, "3 Results", False), (0, "4 Discussion", False),
                                     (0, "References", False)):
            if active:
                svg.rect(x + 6, cy, ow - 12, m["row"], p["accent_soft"], None, rx=RADIUS)
            svg.text(x + 16 + depth * 14, cy + m["row"] / 2 + 4, label, m["small"] + 1,
                     p["accent_text"] if active else p["text"])
            cy += m["row"]
        cx = x + ow
        cw = w - ow
        svg.rect(cx, y, cw, h, p["pdf_canvas"])
        pw = min(520, cw - 80)
        px = cx + (cw - pw) / 2
        pdf_page(svg, px, y + 24, pw, h + 200, p)
        # floating annotation toolbar over the selection (M6-11 / M6-17)
        fx, fy = px + 120, y + 24 + 70 + 6 * 16 - 44
        labels = ("Highlight", "Add note", "Copy", "Cite")
        fw = sum(text_width(l, m["small"]) + 22 for l in labels) + 4
        svg.add('<rect x="%g" y="%g" width="%g" height="%g" rx="%g" fill="%s" stroke="%s" filter="url(#floating)"/>'
                % (fx, fy, fw, 34, RADIUS, p["surface"], p["border"]))
        bx = fx + 4
        for label in labels:
            bw = text_width(label, m["small"]) + 18
            svg.text(bx + bw / 2, fy + 21, label, m["small"], p["accent_text"], anchor="middle")
            bx += bw + 4
        svg.rect(px + pw - 60, y + 24 + 10, 50, 20, p["badge_rgba"], None, rx=RADIUS)
        svg.text(px + pw - 35, y + 24 + 24, "3 / 14", 10, p["on_accent"], anchor="middle")

    def inspector(svg, x, y, w, h):
        p = svg.p
        cy = y + 16
        svg.text(x + 16, cy + 12, "Annotations", m["title"], p["text"], 600)
        segmented(svg, x + w - 16 - 120, cy - 4, ["Page", "All"], "All", m)
        cy += 32
        for color, page_no, quote, comment, ai in (
                (LIGHT["match_bg"], "p. 3", "solid electrolyte interphase forms…", "Compare with Abe 2018", False),
                (LIGHT["warn_border"], "p. 5", "impedance rises after 50 cycles", "", False),
                (LIGHT["accent"], "p. 7", "grain boundary resistance…", "AI proposal — not yet confirmed", True),
                (LIGHT["note_border"], "p. 9", "(page note)", "Check SI table S3", False)):
            ch = 64 if comment else 44
            svg.rect(x + 12, cy, w - 24, ch, p["surface_alt"], p["border"], rx=RADIUS)
            svg.rect(x + 12, cy, 4, ch, color, None)
            svg.text(x + 26, cy + 18, page_no, m["small"], p["accent_text"], 600)
            svg.text(x + 64, cy + 18, fit("“" + quote + "”", w - (170 if ai else 96), m["small"]), m["small"], p["text"],
                     italic=True)
            if comment:
                svg.text(x + 26, cy + 40, comment, m["small"], p["warn_text"] if ai else p["muted"])
            if ai:
                chip(svg, x + w - 90, cy + 8, "Confirm", m, active=True, h=18)
            cy += ch + 8
        svg.text(x + 16, cy + 16, "Clicking a card jumps to its page (PDF history).", m["small"], p["muted"])

    def draw(svg):
        shell(svg, MARGIN_L, MARGIN_T, W, H, m, tabs=std_tabs("Tanaka 2024 — main.pdf"),
              breadcrumb=["Tanaka 2024", "main.pdf"], actions=actions, main=main,
              inspector_fn=inspector, search_scope="", nav_active="",
              status=("PDF · page 3 of 14 · 125 % · render cache 41 / 64 MiB", "⌘[ ⌘] app history · ⌥← ⌥→ page history · ⌘F find in PDF"))

    page(name, "PDF tab — reading with annotations (%s, Comfortable, 1280 × 800)" % ("Dark" if p is DARK else "Light"),
         "PDF pages keep their own colours on the pdf_canvas token. Outline (M6-11) and annotation sidebar in the Inspector slot. Floating toolbar on text selection.",
         p, W, H, draw, STD_LEGEND[:4] + [
             (5, "Breadcrumb: paper › attachment (the list it came from is in history)"),
             (6, "PDF toolbar 36: page, zoom | Find, Highlight, Note, Split, Focus mode"),
             (7, "Outline 200 + pdf_canvas; page shadow = Elevation::Raised"),
             (8, "Annotations sidebar (Inspector slot, 320)"),
             (9, "Status: page, zoom, render cache")])


def write_split(p):
    CURRENT_M[0] = COMFORTABLE
    W, H = 1280, 800
    m = COMFORTABLE

    def actions(svg, x, y, w, h, crumb_end):
        by = y + (h - m["control"]) / 2
        rx = x + w - 12
        for label, icon_name in (("Close split", "x"), ("Swap sides", None), ("Sync scroll", "panel")):
            bw = 12 + (18 if icon_name else 0) + text_width(label, m["body"]) + 12
            rx -= bw + 8
            button(svg, rx, by, label, m, icon=icon_name)

    def main(svg, x, y, w, h):
        p = svg.p
        half = (w - 8) / 2
        for side, (sx, label, page_no, active) in enumerate(((x, "Tanaka 2024 · main.pdf", "3", True),
                                                             (x + half + 8, "Lopez 2019 · main.pdf", "5", False))):
            svg.rect(sx, y, half, 32, p["surface_alt"])
            svg.line(sx, y + 31.5, sx + half, y + 31.5, p["border"])
            if active:
                svg.rect(sx, y, half, 2, p["accent"])
            svg.icon("file", sx + 10, y + 8, p["accent_text"] if active else p["muted"])
            svg.text(sx + 32, y + 21, label, m["small"] + 1, p["text"], 600 if active else None)
            svg.text(sx + half - 12, y + 21, "p. %s / 14 · 100 %% · Find" % page_no, m["small"], p["muted"], anchor="end")
            svg.rect(sx, y + 32, half, h - 32, p["pdf_canvas"])
            pw = half - 72
            pdf_page(svg, sx + 36, y + 56, pw, h, p, highlight=side == 0, number=page_no)
        svg.rect(x + half, y, 8, h, p["surface_alt"])
        svg.line(x + half + 4, y, x + half + 4, y + h, p["border"])
        svg.rect(x + half + 2, y + h / 2 - 16, 4, 32, p["muted"], None, rx=2)

    def draw(svg):
        shell(svg, MARGIN_L, MARGIN_T, W, H, m,
              tabs=[("star", "", False, True), ("library", "Reading list", False, False),
                    ("split", "Tanaka 2024 ⇄ Lopez 2019", True, False), ("file", "Tanaka 2024 — main.pdf", False, False)],
              breadcrumb=["Split View", "Tanaka 2024 ⇄ Lopez 2019"], actions=actions, main=main, inspector="hidden",
              search_scope="", nav_active="",
              status=("Split View · left active · scroll sync off", "⌥⌘B shows the Inspector for the active side"))
        dim_h(svg, MARGIN_L + 220, MARGIN_L + 220 + (W - 228) / 2, MARGIN_T + 36 + 32 + 36 + 48, "each side (main − 8) / 2, resizable")

    page("split-view", "Split View — two PDFs side by side (Light, Comfortable, 1280 × 800)",
         "A Split tab is identified by (left PDF, right PDF); both sides may be one attachment at different pages. Each side keeps its own page, zoom and find.",
         p, W, H, draw, STD_LEGEND[:4] + [
             (5, "Breadcrumb names both sides"),
             (6, "Toolbar: Sync scroll, Swap sides, Close split (keeps the active side as a PDF tab)"),
             (7, "Two panes; 8 px splitter; per-side header 32 (active side: accent top border)"),
             (0, "Inspector hidden by the user here (⌥⌘B); docked or overlay otherwise"),
             (9, "Status bar")])


def write_inspector(p):
    CURRENT_M[0] = COMFORTABLE
    m = COMFORTABLE
    W, H = 3 * 320 + 2 * 40, 760

    def draw(svg):
        p = svg.p
        for i, (label, fn) in enumerate((("One paper (with draft)", lambda s, *a: inspector_single(s, *a, draft=True)),
                                         ("Several papers", inspector_multi), ("Nothing selected", inspector_empty))):
            x = MARGIN_L + i * 360
            svg.text(x, MARGIN_T + 4, label, 13, p["text"], 700)
            svg.rect(x, MARGIN_T + 16, 320, H - 16, p["surface"], p["border"], rx=RADIUS)
            fn(svg, x, MARGIN_T + 16, 320, H - 16)
        x = MARGIN_L
        dim_h(svg, x, x + 320, MARGIN_T + H + 14, "320 (300–700, user resizable)")
        dim_v(svg, x - 12, MARGIN_T + 32 + 40, MARGIN_T + 32 + 40 + 44, "title 15 ×2")

    page("inspector", "Inspector — read-first, collapsible sections (Light, Comfortable)",
         "Header (title, authors, year · journal), primary actions, then sections. Editing is inline and saved through the preview (M6-18 / M6-6).",
         p, W, H + 20, draw, [
             (0, "Padding 16 · header title font_title 15 (2 lines) · authors/journal font_small 12 muted"),
             (0, "Actions: Open PDF (primary), Copy citation, ⋯ (Edit, Reveal, Trash) · controls 28"),
             (0, "Section header = row 32 · chevron 14 · count right-aligned muted · divider token"),
             (0, "Sections: Metadata, Abstract, Attachments, Collections, Tags, Notes & annotations, Related"),
             (0, "Empty data shows an explicit empty text; nothing is shown as fetched when it is not"),
             (0, "Several selected: count, common values, bulk actions; no single-paper editor"),
             (0, "Draft banner: warn_bg / warn_text / warn_border; Review & save opens the preview"),
             (0, "Expanded sections are remembered per section (private UI settings)")])


def write_states(p):
    CURRENT_M[0] = COMFORTABLE
    m = COMFORTABLE
    PW, PH = 600, 360
    W, H = 2 * PW + 40, 2 * PH + 72

    def panel(svg, x, y, label):
        svg.text(x, y - 10, label, 13, svg.p["text"], 700)
        svg.rect(x, y, PW, PH, svg.p["surface"], svg.p["border"], rx=RADIUS)

    def draw(svg):
        p = svg.p
        # empty
        x, y = MARGIN_L, MARGIN_T + 20
        panel(svg, x, y, "Empty — new library (main pane)")
        svg.rect(x + PW / 2 - 24, y + 70, 48, 48, p["sidebar"], None, rx=RADIUS * 2)
        svg.icon("library", x + PW / 2 - 12, y + 82, p["muted"], 24)
        svg.text(x + PW / 2, y + 146, "Your library is empty", m["title"], p["text"], 600, "middle")
        svg.text(x + PW / 2, y + 168, "Add a paper by DOI, import BibTeX / RIS, or drop PDFs here.", m["small"], p["muted"], anchor="middle")
        svg.text(x + PW / 2, y + 186, "Nothing is fetched from the network until you choose an action.", m["small"], p["muted"], anchor="middle")
        bx = x + PW / 2 - 200
        bx += button(svg, bx, y + 206, "Add by DOI…", m, "primary", "plus") + 8
        bx += button(svg, bx, y + 206, "Import BibTeX / RIS…", m) + 8
        button(svg, bx, y + 206, "Add PDFs…", m, icon="file")
        svg.rect(x + 40, y + 258, PW - 80, 70, "none", p["border"], rx=RADIUS, dash="5 4")
        svg.text(x + PW / 2, y + 298, "Drop PDFs or .bib / .ris files — they open in review, never saved directly",
                 m["small"], p["muted"], anchor="middle")
        # empty collection variant note
        # loading
        x = MARGIN_L + PW + 40
        panel(svg, x, y, "Loading — first page or a new filter")
        svg.rect(x, y, PW, m["row"], p["surface_alt"])
        for k, (cx, cw) in enumerate(((12, 90), (172, 120), (452, 30), (512, 60))):
            svg.rect(x + cx, y + 12, cw, 8, p["border"], None, rx=4)
        for r in range(9):
            ry = y + m["row"] * (r + 1)
            svg.rect(x, ry, PW, m["row"], p["row_alt"] if r % 2 else p["surface"])
            for cx, cw in ((12, 70 + (r * 13) % 40), (172, 160 + (r * 37) % 100), (452, 30), (512, 50)):
                svg.rect(x + cx, ry + 12, cw, 8, p["divider"] if p is LIGHT else p["border"], None, rx=4)
        svg.rect(x, y + PH - 34, PW, 34, p["surface_alt"])
        svg.icon("refresh", x + 12, y + PH - 25, p["muted"])
        svg.text(x + 34, y + PH - 13, "Loading Reading list… (old rows are cleared, never shown under a new filter)",
                 m["small"], p["muted"])
        # error
        x, y = MARGIN_L, MARGIN_T + 20 + PH + 44
        panel(svg, x, y, "Error — the query failed")
        svg.rect(x + 12, y + 12, PW - 24, 56, p["error_bg"], None, rx=RADIUS)
        svg.icon("alert", x + 24, y + 22, p["error_text"])
        svg.text(x + 48, y + 34, "Could not load page 2 of Reading list", m["body"], p["error_text"], 600)
        svg.text(x + 48, y + 54, "The library service did not answer (timeout). Page 1 stays visible.", m["small"], p["error_text"])
        button(svg, x + PW - 100, y + 26, "Retry", m)
        library_table(svg, x, y + 80, PW, PH - 80, (), -1, (), None, "Year", m)
        # missing object / restore notice
        x = MARGIN_L + PW + 40
        panel(svg, x, y, "Missing object — restored tab or deleted PDF")
        svg.rect(x + 12, y + 12, PW - 24, 56, p["warn_bg"], p["warn_border"], rx=RADIUS)
        svg.icon("alert", x + 24, y + 22, p["warn_text"])
        svg.text(x + 48, y + 34, "2 tabs could not be restored", m["body"], p["warn_text"], 600)
        svg.text(x + 48, y + 54, "“main.pdf” is no longer attached — showing its paper instead. Details…", m["small"], p["warn_text"])
        svg.rect(x + PW / 2 - 24, y + 110, 48, 48, p["sidebar"], None, rx=RADIUS * 2)
        svg.icon("file", x + PW / 2 - 12, y + 122, p["muted"], 24)
        svg.text(x + PW / 2, y + 186, "This PDF is no longer attached", m["title"], p["text"], 600, "middle")
        svg.text(x + PW / 2, y + 208, "It was removed or its file failed the checksum. Nothing was replaced.",
                 m["small"], p["muted"], anchor="middle")
        bx = x + PW / 2 - 130
        bx += button(svg, bx, y + 228, "Open paper", m, "primary") + 8
        button(svg, bx, y + 228, "Attach a PDF…", m, icon="file")

    page("states", "Empty, loading and error states (Light, Comfortable)",
         "Each state replaces only the affected pane; the shell, navigation and other tabs stay usable.",
         p, W, H, draw, [
             (0, "Empty: icon 48 box (sidebar), title font_title, hint font_small muted, actions"),
             (0, "Empty collection: same component, “Drag papers here or use Add to collection”"),
             (0, "Loading: skeleton rows at row height, header kept; status text names what loads"),
             (0, "Error: error_bg / error_text banner with Retry; the last good page stays"),
             (0, "Missing: warn_bg notice + fallback within the same paper (never another paper)"),
             (0, "Daemon starting / unavailable: the status bar shows it; the shell stays usable")])


def write_narrow(p):
    CURRENT_M[0] = COMFORTABLE
    m = COMFORTABLE
    W, H = 680, 800

    def actions(svg, x, y, w, h, crumb_end):
        by = y + (h - m["control"]) / 2
        rx = x + w - 12 - m["control"]
        button(svg, rx, by, "", m, icon="more")
        rx -= 8 + 60
        button(svg, rx, by, "Open", m)

    def draw(svg):
        shell(svg, MARGIN_L, MARGIN_T, W, H, m, nav="rail", inspector="overlay",
              tabs=std_tabs("Reading list"), breadcrumb=["…", "Reading list"], actions=actions,
              main=library_main_factory((0,), 0), inspector_fn=inspector_single,
              status=("24 papers · 1 selected", "⌘B / ⌥⌘B"), narrow=True)
        dim_h(svg, MARGIN_L, MARGIN_L + 48, MARGIN_T - 8, "48")
        dim_h(svg, MARGIN_L + 48, MARGIN_L + W - 320, MARGIN_T - 8, "main")
        dim_h(svg, MARGIN_L + W - 320, MARGIN_L + W, MARGIN_T - 8, "320 overlay")

    page("narrow-collapsed", "Narrow window — 680 × 800 (Light, Comfortable)",
         "< 1020: Inspector → overlay drawer; < 700: navigation → 48 px rail. Saved widths untouched. Minimum 640 × 400.",
         p, W, H, draw, [
             (1, "Header: search shrinks first; Commands → ⌘K icon; Add → +"),
             (2, "Rail 48: global navigation icons; Collections opens the tree as an overlay"),
             (4, "Tabs shrink to 150, then overflow (⋯)"),
             (5, "Breadcrumb collapses from the left (…)"),
             (6, "Toolbar keeps the primary action; the rest go to ⋯"),
             (7, "Main pane ≥ 480: Journal column is hidden first"),
             (8, "Inspector overlay: scrim, Floating shadow, Esc closes"),
             (9, "Status bar: short texts")])


def write_density(p):
    W, H = 600, 420

    def draw(svg):
        for i, m in enumerate((COMFORTABLE, COMPACT)):
            CURRENT_M[0] = m
            ox = MARGIN_L + i * (W + 60)
            svg.text(ox, MARGIN_T - 8, "%s — row %d, toolbar %d, tab %d, status %d, body %d"
                     % (m["name"], m["row"], m["toolbar"], m["tabs"], m["status"], m["body"]), 13, svg.p["text"], 700)
            shell(svg, ox, MARGIN_T, W, H, m, nav="rail", inspector="hidden",
                  tabs=[("library", "Reading list", True, False), ("file", "Tanaka 2024", False, False)],
                  breadcrumb=["Library", "Reading list"], main=library_main_factory((1,), 1),
                  status=("24 papers", ""), badges=False, narrow=True)
            y = MARGIN_T
            for h in (m["header"], m["tabs"], m["toolbar"], m["row"], m["row"]):
                dim_v(svg, ox - 10, y, y + h, str(h))
                y += h
            dim_v(svg, ox - 10, MARGIN_T + H - m["status"], MARGIN_T + H, str(m["status"]))
        CURRENT_M[0] = COMFORTABLE

    page("density", "Density — Comfortable vs Compact (Light)",
         "Row, font and status-bar values are #87 metrics(); toolbar/tab are the shell values, one 4 px unit smaller in Compact.",
         p, 2 * W + 60, H, draw, [
             (0, "Comfortable (default): row 32, body 13, small 12, caption 11, control 28"),
             (0, "Compact: row 24, body 12, small 11, caption 10, control 24"),
             (0, "Toolbar / header 36 → 32; tab strip 32 → 28 (one 4 px unit)"),
             (0, "Status bar = #87 bar_height (34 → 28); text field = field_height (32 → 26)"),
             (0, "Chrome icons 16 in both; inline glyphs = #87 icon (14 → 13)"),
             (0, "Pane widths do not change with density")])


def main():
    write_library("library-single-light", LIGHT, "single")
    write_library("library-single-dark", DARK, "single")
    write_library("library-multi-light", LIGHT, "multi")
    write_search(LIGHT)
    write_pdf(DARK, "pdf-dark")
    write_split(LIGHT)
    write_inspector(LIGHT)
    write_states(LIGHT)
    write_narrow(LIGHT)
    write_density(LIGHT)


if __name__ == "__main__":
    main()
