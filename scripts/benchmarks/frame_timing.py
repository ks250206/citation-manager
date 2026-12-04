#!/usr/bin/env python3
"""#86 perceived performance: frame times and named spans of the real release GUI.

Opt-in only (never part of `cargo test` or PR CI). Builds the release GUI and `papersd`,
generates and indexes the #30 representative library (10,000 papers / 1,000 PDFs / 20,000
pages by default, scripts/benchmarks/representative.py primitives), starts the GUI with the
recorder enabled (`CM_FRAME_TIMING=<this run>/frames.json`, see crates/desktop/src/frame_timing.rs)
and GPUI's own per-frame draw+present log (`ZED_MEASUREMENTS=1`, stderr), then drives
scripted input and reports p50/p95/max against the 60 Hz (16.7 ms) and 120 Hz (8.3 ms)
frame budgets.

Input: Linux uses an X server (`--xvfb` starts a private Xvfb) and xdotool/xclip. macOS posts
Quartz events through ctypes; if the process lacks the Accessibility permission macOS drops
them silently, which shows up as phases without the expected spans (reported, never
counted as measured). Results go to target/frame-timing-benchmark/<NAME>.

    python3 scripts/benchmarks/frame_timing.py --xvfb --out linux            # 10k/1k/20k
    python3 scripts/benchmarks/frame_timing.py --xvfb --small --out smoke    # tiny smoke
    python3 scripts/benchmarks/frame_timing.py --xvfb --reuse linux --out again  # same library
    python3 scripts/benchmarks/frame_timing.py --xvfb --list-only --pdfs 20 --out list  # #93 lists

#93 (M6-10) replaced the explicit list pages with continuous keyset scrolling: `list_pages`
(clicks on "Next ›") became `list_far_wheel` (long wheel scrolls across page boundaries, each
next page prefetched) and `list_to_end` (vim `G` repeatedly until all papers are loaded), plus
`list_compact` / `list_cards` (the same wheel scrolling in the other two list forms).
`--list-only` stops after the list phases (no PDF needed beyond the seeded corpus).

#94 (M6-11) the PDF opens in its own tab (no longer in the Inspector): the reading layout that
`Expand` gave is Focus mode (Ctrl/⌘+Shift+Return), and the page field moved accordingly. After
the PDF phases, `pdf_tabs_open` opens `--tabs - 1` more corpus PDFs through their `paper://`
links (each in its own PDF tab) and `tab_switch` cycles through every tab with Ctrl+Tab
(`tab_switch` span: input → first frame of the new tab; a PDF tab's pages are rendered again
when it is shown, `pdf_first_page`). The GUI and its papersd are sampled with `ps` (the #30 /
M6-2 method) throughout; `rss.json` has the RSS after one PDF, after all PDF tabs, and after
the switches.

#95 (M6-12) `--split`: after the one-PDF phases a second corpus PDF is opened by its link
(`second_pdf_open`) and Ctrl/⌘+backslash puts the two side by side (`split_open`: Split View of the
second PDF and the first). Each side is then paged through every page with vim `J`
(`split_page_left` / `split_page_right`; both sides render from one shared cache), and with
scroll sync on (Ctrl/⌘+Alt+S) the left side is wheeled up and down while the right follows
(`split_sync_wheel`). `rss.json` adds the RSS with two PDF tabs, the split just opened, both
sides paged and after the synced scrolling.

#96 (M6-13) `--smart`: three smart collections are added to the library (`smart_rows`: the
"needle" titles, ~1/7 of the papers; "transport", which every paper matches; a filter-only one,
years 2010-2014 with one tag) and the window session opens tabs Library, two normal collections
and the three smart collections (`smart_session`). After the list phases, `smart_switch` cycles
through those tabs with Ctrl+Tab; every switch loads a new list, timed by the `list_first_page`
span (request to the frame that shows its first page, the smart collection's saved search
evaluated by papersd included). `summary.json` `smart_switch` has the per-tab-kind p50/p95/max
(`switch_latencies`).
"""
import argparse
import ctypes
import ctypes.util
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'scripts'))
from benchmarks import pdfgen  # noqa: E402
from benchmarks import representative as rep  # noqa: E402
from benchmarks.run import quantile  # noqa: E402

BUDGETS_MS = {'60hz': 1000 / 60, '120hz': 1000 / 120}
PARENT = ROOT / 'target/frame-timing-benchmark'
# Points in the window's content area (logical px), measured from screenshots of this build.
# A negative coordinate counts from the right/bottom edge: the window is 1320x860 on the
# 1400x900 Xvfb screen but clamped to its 1000x680 minimum-ish on the 1024x768 macOS runner.
LIST_CENTER = (430, 400)
# #93: the list forms by their shortcuts (⌥⌘1–3 / Ctrl+Alt+1–3), not by screen position.
LIST_FORMS = {'table': '1', 'compact': '2', 'cards': '3'}
# #93 continuous scrolling: wheel ticks per burst and `G` presses to reach the end of 10k rows.
FAR_WHEEL_TICKS = 300
END_PRESSES = 120
PDF_PAGE = (500, 520)  # page column of the PDF tab in Focus mode
# #95 the two sides of a Split View (default 220 px navigation and 320 px sidebar, 1320 px window).
SPLIT_LEFT = (420, 520)
SPLIT_RIGHT = (805, 520)
PAGE_FIELD = (72, 123)  # #94 the PDF tab's page number field in Focus mode
PALETTE_FIRST = (0.5, 147)  # first Command Palette row (centred overlay)
# #96 Ctrl+Tab rounds through `SMART_TABS` in the smart_switch phase.
SMART_CYCLES = 8
# Far jumps through the page field: mostly pages outside the render cache and prefetch.
JUMPS = (10, 20, 5, 15, 1, 12, 18, 3)
GPUI_FRAME = re.compile(r'^frame duration: ([0-9.]+)(ns|µs|us|ms|s)$')
UNITS_MS = {'ns': 1e-6, 'µs': 1e-3, 'us': 1e-3, 'ms': 1.0, 's': 1000.0}


# ---------------------------------------------------------------- summary (pure, tested)

def stats(values, budgets=BUDGETS_MS):
    """Nearest-rank p50/p95 plus max and, for frame durations, the share over each budget (ms)."""
    if not values:
        return None
    row = dict(n=len(values), p50_ms=quantile(values, .5), p95_ms=quantile(values, .95), max_ms=max(values))
    for name, budget in budgets.items():
        over = sum(1 for v in values if v > budget)
        row[f'over_{name}'] = over
        row[f'over_{name}_share'] = over / len(values)
    return row


def parse_gpui_frame(line):
    """One GPUI `measure("frame duration")` stderr line (a Rust Debug duration) in ms, or None."""
    match = GPUI_FRAME.match(line.strip())
    return float(match.group(1)) * UNITS_MS[match.group(2)] if match else None


def summarize(doc, gpui, phases, budgets=BUDGETS_MS):
    """`doc`: the recorder file. `gpui`: [unix time the line arrived, draw+present ms] for GPUI's
    own per-draw log, timestamped by the harness as each stderr line arrived (frame end). GPUI
    also draws outside its frame callback (window open, resize), so the two series are not
    paired one-to-one; both are attributed to phases by time."""
    origin = doc['origin_unix_us']
    frames = [((origin + start) / 1e6, duration / 1000) for start, duration in doc['frames']]
    spans = [dict(s, start_unix=(origin + s['start_us']) / 1e6,
                  end_unix=None if s['end_us'] is None else (origin + s['end_us']) / 1e6)
             for s in doc['spans']]

    def in_window(t, phase):
        return phase['start_unix'] <= t <= phase['end_unix']

    def span_stats(rows):
        done = [s['duration_us'] / 1000 for s in rows if s['completed'] and s['duration_us'] is not None]
        return dict(completed=len(done), incomplete=sum(1 for s in rows if not s['completed']),
                    duration=stats(done, budgets={}))

    by_phase = {}
    for name, phase in phases.items():
        index = [i for i, (t, _) in enumerate(frames) if in_window(t, phase)]
        rows = [s for s in spans if in_window(s['start_unix'], phase)]
        kinds = sorted({s['kind'] for s in rows})
        entry = dict(window_s=phase['end_unix'] - phase['start_unix'],
                     app_frame=stats([frames[i][1] for i in index], budgets),
                     gpui_draw_present=stats([ms for t, ms in gpui if in_window(t, phase)], budgets),
                     spans={k: span_stats([s for s in rows if s['kind'] == k]) for k in kinds},
                     expected=phase.get('expect'))
        expect = phase.get('expect')
        entry['observed'] = (expect is None
                             or entry['spans'].get(expect, {}).get('completed', 0) > 0)
        if 'input_unix' in phase:
            first = sorted(s['end_unix'] for s in spans if s['kind'] == 'pdf_first_page'
                           and s['completed'] and s['end_unix'] and s['end_unix'] >= phase['input_unix'])
            entry['input_to_first_page_ms'] = (first[0] - phase['input_unix']) * 1000 if first else None
        by_phase[name] = entry
    kinds = sorted({s['kind'] for s in spans})
    return dict(
        quantile='nearest rank sorted[ceil(p*N)-1]',
        budgets_ms=budgets,
        frame_count=doc['frame_count'], recorded_frames=len(frames), dropped_frames=doc['dropped_frames'],
        gpui_logged_frames=len(gpui),
        all_frames=dict(app_frame=stats([d for _, d in frames], budgets),
                        gpui_draw_present=stats([ms for _, ms in gpui], budgets)),
        spans={k: span_stats([s for s in spans if s['kind'] == k]) for k in kinds},
        open_spans=len(doc.get('open_spans', [])),
        phases=by_phase)


# ---------------------------------------------------------------- #96 smart collections

# Fixed IDs, so a reused library is recognised (inserted once).
SMART_IDS = {
    'smart:needle': '00000000-0000-7000-8000-00000000a961',
    'smart:all': '00000000-0000-7000-8000-00000000a962',
    'smart:filters': '00000000-0000-7000-8000-00000000a963',
}
ALL_SOURCES = dict(bibliographic=True, annotations=True, pages=True)


def bench_id(kind, index):
    """`representative_seed::id`: collections are kind 2, tags kind 3."""
    return str(uuid.UUID(int=(kind << 96) | (index + 1)))


def smart_rows():
    """Rows of `smart_collections` (definition version 1, canonical query text, options JSON
    as papersd stores them): `(id, name, query, options_json)`."""
    def options(**filter_):
        return json.dumps(dict(sources=ALL_SOURCES, filter=filter_), separators=(',', ':'))
    return [
        (SMART_IDS['smart:needle'], 'Bench smart needle', 'needle', options()),
        (SMART_IDS['smart:all'], 'Bench smart transport (every paper)', 'transport', options()),
        (SMART_IDS['smart:filters'], 'Bench smart 2010-2014 tag 1', '',
         options(year_from=2010, year_to=2014, tags=[bench_id(3, 1)])),
    ]


def seed_smart(library):
    """Adds the `smart_rows` to the library database (papersd not running); idempotent."""
    import sqlite3
    db = sqlite3.connect(str(Path(library) / 'library.sqlite'))
    try:
        with db:
            for row in smart_rows():
                db.execute("INSERT OR IGNORE INTO smart_collections(id,name,sort_order,revision,query_version,"
                           "query,options_json,created_at,updated_at) VALUES (?,?,0,1,1,?,?,"
                           "'2026-12-04T00:00:00.000Z','2026-12-04T00:00:00.000Z')", row)
    finally:
        db.close()


# Ctrl+Tab order of the session's tabs; each neighbour lists other papers, so every switch
# loads a new list.
SMART_TABS = ('library', 'collection:0', 'smart:needle', 'collection:1', 'smart:all', 'smart:filters')


def smart_session():
    """`ui-session.json` (UiSession version 1) with the `SMART_TABS` open, the Library active."""
    def obj(tab):
        if tab == 'library':
            return {'List': 'Library'}
        if tab.startswith('collection:'):
            return {'List': {'Collection': bench_id(2, int(tab.split(':')[1]))}}
        return {'List': {'Smart': SMART_IDS[tab]}}
    tabs = [dict(object=obj(t), pinned=False) for t in SMART_TABS]
    return dict(version=1, workspace=dict(version=1, tabs=tabs, active=0, history=[obj('library')],
                                          history_index=0))


def switch_latencies(doc, switches):
    """Pairs each Ctrl+Tab (`switches`: [{'unix', 'tab'}], in order) with the first completed
    `list_first_page` span that starts after it and before the next switch; reports per tab
    kind ('collection', each smart tab) the span durations and input-to-shown times (ms)."""
    origin = doc['origin_unix_us']
    spans = sorted(((origin + s['start_us']) / 1e6, (origin + s['end_us']) / 1e6, s['duration_us'] / 1000)
                   for s in doc['spans']
                   if s['kind'] == 'list_first_page' and s['completed'] and s['end_us'] is not None)
    rows = []
    for i, switch in enumerate(switches):
        until = switches[i + 1]['unix'] if i + 1 < len(switches) else float('inf')
        found = next(((start, end, ms) for start, end, ms in spans if switch['unix'] <= start < until), None)
        kind = 'collection' if switch['tab'].startswith('collection') else switch['tab']
        rows.append(dict(tab=switch['tab'], kind=kind, span_ms=found[2] if found else None,
                         input_to_shown_ms=(found[1] - switch['unix']) * 1000 if found else None))
    by_kind = {}
    for kind in sorted({r['kind'] for r in rows}):
        mine = [r for r in rows if r['kind'] == kind]
        by_kind[kind] = dict(
            switches=len(mine), missing=sum(1 for r in mine if r['span_ms'] is None),
            span=stats([r['span_ms'] for r in mine if r['span_ms'] is not None], budgets={}),
            input_to_shown=stats([r['input_to_shown_ms'] for r in mine if r['input_to_shown_ms'] is not None],
                                 budgets={}))
    return dict(rows=rows, by_kind=by_kind)


# ---------------------------------------------------------------- input drivers

def resolve(point, origin, size):
    """Screen position of a content-area point: negative coordinates count from the far edge,
    a float strictly between 0 and 1 is a fraction of the extent."""
    def one(p, o, extent):
        if isinstance(p, float) and 0 < p < 1:
            return o + extent * p
        return o + (p if p >= 0 else extent + p)
    return tuple(one(p, o, extent) for p, o, extent in zip(point, origin, size))


class X11:
    """xdotool/xclip on the X display in $DISPLAY (window-relative coordinates)."""
    name = 'xdotool'

    def __init__(self, pid):
        out = subprocess.check_output(['xdotool', 'search', '--sync', '--onlyvisible', '--pid', str(pid)],
                                      text=True, timeout=60)
        self.window = out.split()[0]
        subprocess.run(['xdotool', 'windowactivate', '--sync', self.window], check=False, timeout=10)
        geometry = subprocess.check_output(['xdotool', 'getwindowgeometry', '--shell', self.window], text=True)
        values = dict(line.split('=', 1) for line in geometry.split())
        self.origin = (int(values['X']), int(values['Y']))
        self.size = (int(values['WIDTH']), int(values['HEIGHT']))

    def _at(self, point):
        x, y = resolve(point, self.origin, self.size)
        return [str(round(x)), str(round(y))]

    def wheel(self, point, down, count, delay_ms):
        subprocess.run(['xdotool', 'mousemove', *self._at(point)], check=True)
        subprocess.run(['xdotool', 'click', '--repeat', str(count), '--delay', str(delay_ms), '5' if down else '4'],
                       check=True)

    def click(self, point):
        subprocess.run(['xdotool', 'mousemove', *self._at(point), 'click', '1'], check=True)

    def key(self, key, count=1, delay_ms=50):
        subprocess.run(['xdotool', 'key', '--repeat', str(count), '--delay', str(delay_ms), key], check=True)

    def primary(self, key):
        self.key(f'ctrl+{key}')

    def primary_alt(self, key):
        self.key(f'ctrl+alt+{key}')

    def primary_shift(self, key):
        self.key(f'ctrl+shift+{key}')

    def next_tab(self):
        self.key('ctrl+Tab')

    def split_view(self):
        # #95 Split View (Ctrl+\ off macOS).
        self.key('ctrl+backslash')

    def type(self, text):
        subprocess.run(['xdotool', 'type', '--delay', '30', text], check=True)

    def clipboard(self, text):
        subprocess.run(['xclip', '-selection', 'clipboard'], input=text.encode(), check=True)

    def screenshot(self, path):
        if shutil.which('import'):
            subprocess.run(['import', '-window', 'root', str(path)], check=False, timeout=30)


class Quartz:
    """macOS: Quartz events posted with ctypes (no third-party module). Without the
    Accessibility permission macOS drops them silently; the summary then shows the phases
    as not observed instead of pretending they were measured."""
    name = 'quartz-cgevent'
    # ANSI (US) virtual key codes; shifted characters map to their base key + Shift.
    CODES = dict(zip('asdfhgzxcv', (0, 1, 2, 3, 4, 5, 6, 7, 8, 9)),
                 **dict(zip('bqweryt123465', (11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23))),
                 **{'9': 25, '7': 26, '8': 28, '0': 29, 'o': 31, 'u': 32, 'i': 34, 'p': 35, 'l': 37,
                    'j': 38, 'k': 40, ';': 41, '\\': 42, '/': 44, 'n': 45, 'm': 46, '.': 47, ' ': 49})
    SHIFTED = {':': ';'}
    SHIFT, CONTROL, COMMAND, ALT = 0x20000, 0x40000, 0x100000, 0x80000

    class Point(ctypes.Structure):
        _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double)]

    class Rect(ctypes.Structure):
        _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double), ('w', ctypes.c_double), ('h', ctypes.c_double)]

    def __init__(self, pid, size=(1320, 860)):
        cg = ctypes.cdll.LoadLibrary(ctypes.util.find_library('ApplicationServices'))
        cf = ctypes.cdll.LoadLibrary(ctypes.util.find_library('CoreFoundation'))
        self.cg, self.cf = cg, cf
        cg.CGMainDisplayID.restype = ctypes.c_uint32
        cg.CGDisplayBounds.restype = self.Rect
        cg.CGDisplayBounds.argtypes = [ctypes.c_uint32]
        cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
        cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, self.Point, ctypes.c_uint32]
        # The non-variadic variant (macOS 13+): variadic ctypes calls are unreliable on arm64.
        cg.CGEventCreateScrollWheelEvent2.restype = ctypes.c_void_p
        cg.CGEventCreateScrollWheelEvent2.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32,
                                                      ctypes.c_int32, ctypes.c_int32, ctypes.c_int32]
        cg.CGEventCreateKeyboardEvent.restype = ctypes.c_void_p
        cg.CGEventCreateKeyboardEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint16, ctypes.c_bool]
        cg.CGEventSetFlags.argtypes = [ctypes.c_void_p, ctypes.c_uint64]
        cg.CGEventKeyboardSetUnicodeString.argtypes = [ctypes.c_void_p, ctypes.c_ulong,
                                                       ctypes.POINTER(ctypes.c_uint16)]
        cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
        cf.CFRelease.argtypes = [ctypes.c_void_p]
        cg.AXIsProcessTrusted.restype = ctypes.c_bool
        self.trusted = bool(cg.AXIsProcessTrusted())
        display = cg.CGDisplayBounds(cg.CGMainDisplayID())
        self.display = (display.w, display.h)
        frame = self._window_frame(pid)
        if frame:
            # The standard title bar sits above the content view.
            self.origin, self.size = (frame.x, frame.y + self.TITLE_BAR), (frame.w, frame.h - self.TITLE_BAR)
        else:
            self.origin, self.size = ((display.w - size[0]) / 2, (display.h - size[1]) / 2), size
        self.window_found = frame is not None
        subprocess.run(['osascript', '-e', f'tell application "System Events" to set frontmost of '
                        f'(first process whose unix id is {pid}) to true'], check=False, timeout=20,
                       capture_output=True)

    TITLE_BAR = 28

    def _window_frame(self, pid):
        """Bounds of the GUI's on-screen layer-0 window (CGWindowListCopyWindowInfo)."""
        cg, cf = self.cg, self.cf
        cf.CFStringCreateWithCString.restype = ctypes.c_void_p
        cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
        cf.CFArrayGetCount.restype = ctypes.c_long
        cf.CFArrayGetCount.argtypes = [ctypes.c_void_p]
        cf.CFArrayGetValueAtIndex.restype = ctypes.c_void_p
        cf.CFArrayGetValueAtIndex.argtypes = [ctypes.c_void_p, ctypes.c_long]
        cf.CFDictionaryGetValue.restype = ctypes.c_void_p
        cf.CFDictionaryGetValue.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
        cf.CFNumberGetValue.restype = ctypes.c_bool
        cf.CFNumberGetValue.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p]
        cg.CGWindowListCopyWindowInfo.restype = ctypes.c_void_p
        cg.CGWindowListCopyWindowInfo.argtypes = [ctypes.c_uint32, ctypes.c_uint32]
        cg.CGRectMakeWithDictionaryRepresentation.restype = ctypes.c_bool
        cg.CGRectMakeWithDictionaryRepresentation.argtypes = [ctypes.c_void_p, ctypes.POINTER(self.Rect)]
        key = {name: cf.CFStringCreateWithCString(None, name.encode(), 0x08000100)
               for name in ('kCGWindowOwnerPID', 'kCGWindowLayer', 'kCGWindowBounds')}

        def number(info, name):
            value = ctypes.c_int32()
            ref = cf.CFDictionaryGetValue(info, key[name])
            return value.value if ref and cf.CFNumberGetValue(ref, 3, ctypes.byref(value)) else None

        for _ in range(40):
            windows = cg.CGWindowListCopyWindowInfo(1, 0)  # on-screen only
            try:
                for i in range(cf.CFArrayGetCount(windows) if windows else 0):
                    info = cf.CFArrayGetValueAtIndex(windows, i)
                    if number(info, 'kCGWindowOwnerPID') == pid and number(info, 'kCGWindowLayer') == 0:
                        rect = self.Rect()
                        bounds = cf.CFDictionaryGetValue(info, key['kCGWindowBounds'])
                        if bounds and cg.CGRectMakeWithDictionaryRepresentation(bounds, ctypes.byref(rect)):
                            return rect
            finally:
                if windows:
                    cf.CFRelease(windows)
            time.sleep(0.5)
        return None

    def _post(self, event):
        self.cg.CGEventPost(0, event)
        self.cf.CFRelease(event)

    def _point(self, point):
        return self.Point(*resolve(point, self.origin, self.size))

    def click(self, point):
        at = self._point(point)
        self._post(self.cg.CGEventCreateMouseEvent(None, 5, at, 0))  # moved
        time.sleep(0.05)
        self._post(self.cg.CGEventCreateMouseEvent(None, 1, at, 0))  # left down
        self._post(self.cg.CGEventCreateMouseEvent(None, 2, at, 0))  # left up

    def wheel(self, point, down, count, delay_ms):
        self._post(self.cg.CGEventCreateMouseEvent(None, 5, self._point(point), 0))
        for _ in range(count):
            self._post(self.cg.CGEventCreateScrollWheelEvent2(None, 1, 1, -3 if down else 3, 0, 0))
            time.sleep(delay_ms / 1000)

    def _stroke(self, char, flags=0):
        """One key press with a real key code, the Shift flag when needed and the produced
        character set explicitly (an event's characters are otherwise fixed at creation)."""
        if char == 'Return':
            code, text = 36, '\r'
        elif char == 'Tab':
            code, text = 48, '\t'
        else:
            base = self.SHIFTED.get(char, char.lower())
            code, text = self.CODES[base], char
            if char != base:
                flags |= self.SHIFT
        for down in (True, False):
            event = self.cg.CGEventCreateKeyboardEvent(None, code, down)
            if flags:
                self.cg.CGEventSetFlags(event, flags)
            if not flags & self.COMMAND:
                units = (ctypes.c_uint16 * 1)(ord(text))
                self.cg.CGEventKeyboardSetUnicodeString(event, 1, units)
            self._post(event)

    def key(self, key, count=1, delay_ms=50):
        for _ in range(count):
            self._stroke(key)
            time.sleep(delay_ms / 1000)

    def primary(self, key):
        self._stroke(key, self.COMMAND)

    def primary_alt(self, key):
        self._stroke(key, self.COMMAND | self.ALT)

    def primary_shift(self, key):
        self._stroke(key, self.COMMAND | self.SHIFT)

    def next_tab(self):
        # ⌃Tab on macOS too (ADR §7), not ⌘Tab (the system app switcher).
        self._stroke('Tab', self.CONTROL)

    def split_view(self):
        # #95 Split View (⌘\).
        self._stroke('\\', self.COMMAND)

    def type(self, text):
        for char in text:
            self._stroke(char)
            time.sleep(0.03)

    def clipboard(self, text):
        subprocess.run(['pbcopy'], input=text.encode(), check=True)

    def screenshot(self, path):
        subprocess.run(['screencapture', '-x', str(path)], check=False, timeout=30)


# ---------------------------------------------------------------- run

@contextmanager
def xvfb(enabled):
    if not enabled:
        yield
        return
    for number in range(91, 120):
        if not Path(f'/tmp/.X11-unix/X{number}').exists():
            break
    server = subprocess.Popen(['Xvfb', f':{number}', '-screen', '0', '1400x900x24', '-nolisten', 'tcp'],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    previous = os.environ.get('DISPLAY')
    os.environ['DISPLAY'] = f':{number}'
    try:
        time.sleep(1.5)
        yield
    finally:
        server.terminate()
        server.wait(10)
        if previous is None:
            os.environ.pop('DISPLAY', None)
        else:
            os.environ['DISPLAY'] = previous


def prepare_library(out, args, env):
    """#30 dataset in `out`: release binaries staged with the pinned PDFium, the seeded
    library and its full-text index (so no extraction job competes with the GUI)."""
    papersd, papersd_build = rep.build(['-p', 'cm-daemon', '--bin', 'papersd', '--features', 'pdf-metadata'],
                                       'papersd')
    seeder, seed_build = rep.build(['-p', 'cm-storage', '--example', 'bench_representative_seed'],
                                   'bench_representative_seed')
    gui, gui_build = build_gui()
    env['artifacts'] = dict(papersd=papersd_build, seed=seed_build, gui=gui_build)
    if args.pdfium:
        pdfium = Path(args.pdfium).resolve()
    else:
        target = 'linux-x64' if platform.system() == 'Linux' else 'macos'
        pdfium = Path(subprocess.check_output([sys.executable, 'scripts/pdfium/fetch.py', '--platform', target,
                                               str(out / 'pdfium')], cwd=ROOT, text=True).strip())
    env['pdfium_sha256'] = hashlib.sha256(pdfium.read_bytes()).hexdigest()
    bin_dir = rep.stage(papersd, pdfium, out, gui)
    print(f'generating corpus: {args.pdfs} PDFs x {args.pages} pages', flush=True)
    pdfgen.write_corpus(out / 'corpus', 30, args.pdfs, args.pages)
    library = out / 'library'
    print(f'seeding {args.papers} papers', flush=True)
    with (out / 'seed.json').open('w') as fh:
        rep.run([str(seeder), 'seed', str(library), str(out / 'corpus'), str(args.papers), str(args.pdfs)],
                stdout=fh)
    print('indexing (automatic extraction by papersd)', flush=True)
    runtime = Path(tempfile.mkdtemp(prefix='cm86-', dir='/tmp')).resolve()
    try:
        with (out / 'papersd-index.log').open('w') as log:
            started = time.monotonic()
            code, _ = rep.wait_rusage(rep.spawn_papersd(bin_dir, library, runtime, 2000, log), 6 * 3600)
        if code != 0:
            raise ValueError(f'indexing papersd exited {code}')
        env['index_wall_s'] = time.monotonic() - started
    finally:
        shutil.rmtree(runtime, ignore_errors=True)
    shutil.rmtree(out / 'corpus', ignore_errors=True)  # imported copies live in the library
    return bin_dir, library


def pdf_link(seed, k, papers, pdfs):
    """`paper://` link to page 1 of corpus PDF `k` (its owner as `representative_seed::pdf_owner`
    places it; paper IDs are `(1 << 96) | (index + 1)`)."""
    step = max(1, papers // max(1, pdfs))
    owner = k * step + k % step
    paper = uuid.UUID(int=(1 << 96) | (owner + 1))
    return f"paper://{paper}/attachment/{seed['attachments'][k]}/page/1"


def split_partner_link(seed, papers, pdfs):
    """#95 the PDF the Split View phases put beside the first one: the last corpus PDF, so it
    is not one of the `--tabs` PDFs (None with a single PDF)."""
    count = min(pdfs, len(seed['attachments']))
    return pdf_link(seed, count - 1, papers, pdfs) if count > 1 else None


def build_gui():
    return rep.build(['-p', 'cm-daemon', '--bin', 'citation-manager', '--features', 'desktop-bootstrap'],
                     'citation-manager')


def load(path):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


def wait_span(path, kind, after_unix, timeout):
    """Polls the recorder file until a completed span of `kind` ends after `after_unix`."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        doc = load(path)
        if doc:
            for span in doc['spans']:
                end = span['end_us']
                if span['kind'] == kind and span['completed'] and end is not None \
                        and (doc['origin_unix_us'] + end) / 1e6 >= after_unix:
                    return True
        time.sleep(0.5)
    return False


class ListOnlyDone(Exception):
    """`--list-only`: the list phases are done; the GUI was asked to quit."""


def open_link(driver, frames_path, link, entry):
    """Open a `paper://` link with the palette (Return, else a click on its first row) and
    wait for the PDF's first page; records the input time and whether the page was seen."""
    driver.clipboard(link)
    driver.primary('k')
    time.sleep(1)
    driver.type('Open paper:// Link')
    time.sleep(1)
    # Return runs the highlighted command. On the macOS runner a posted Return did not
    # reach the palette, so fall back to clicking the first row; the input time is the
    # step that actually opened the PDF.
    for method in ('return', 'click'):
        entry['input_unix'], entry['input_method'] = time.time(), method
        if method == 'return':
            driver.key('Return')
        else:
            driver.click(PALETTE_FIRST)
        entry['first_page_seen'] = wait_span(frames_path, 'pdf_first_page', entry['input_unix'],
                                             60 if method == 'click' else 15)
        if entry['first_page_seen']:
            return


def drive(bin_dir, library, out, link, settle_s, list_only=False, links=(), library_path=None,
          split_link=None, smart=False):
    frames_path = out / 'frames.json'
    if smart:
        # #96 the session opens the collection and smart collection tabs (`smart_session`).
        (out / 'ui-session.json').write_text(json.dumps(smart_session()) + '\n')
    runtime = Path(tempfile.mkdtemp(prefix='cmf-', dir='/tmp'))
    env = dict(os.environ, CM_FRAME_TIMING=str(frames_path), ZED_MEASUREMENTS='1', XDG_RUNTIME_DIR=str(runtime))
    log = (out / 'gui.log').open('w')
    started = time.time()
    gui = subprocess.Popen([str(bin_dir / 'citation-manager'), '--library', str(library),
                            '--settings', str(out / 'gui-settings.json')],
                           stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.PIPE, env=env,
                           text=True, errors='replace', bufsize=1)
    gpui = []

    def read_stderr():
        # GPUI prints each draw+present duration with eprintln (unbuffered): the arrival time
        # of the line is the frame's end within pipe latency.
        for line in gui.stderr:
            ms = parse_gpui_frame(line)
            if ms is None:
                log.write(line)
            else:
                gpui.append([time.time(), ms])

    reader = threading.Thread(target=read_stderr, daemon=True)
    reader.start()
    phases = {}
    notes = []
    driver = None
    # #94 the GUI and the papersd it starts, sampled with `ps` (the #30 / M6-2 method).
    daemon_pid = {}

    def pids():
        found = dict(gui=gui.pid)
        if 'papersd' not in daemon_pid and library_path is not None:
            listing = rep.capture(['pgrep', '-f', f'papersd --library {library_path}'])
            if listing:
                daemon_pid['papersd'] = int(listing.split()[0])
        found.update(daemon_pid)
        return found

    sampler = rep.Sampler(pids, 0.5)
    sampler.__enter__()
    rss = {}

    def rss_now(name):
        time.sleep(3)  # settle: renders and texture uploads of the step are done
        last = {k: sampler.last(k) for k in ('gui', 'papersd')}
        rss[name] = dict(t_unix=time.time(), **{f'{k}_rss_mib': (v['rss_kib'] / 1024 if v else None)
                                                for k, v in last.items()})
        values = [rss[name][f'{k}_rss_mib'] for k in ('gui', 'papersd')]
        rss[name]['total_rss_mib'] = sum(values) if None not in values else None

    @contextmanager
    def phase(name, expect=None, tail_s=1.5):
        entry = dict(start_unix=time.time(), expect=expect)
        try:
            yield entry
        finally:
            time.sleep(tail_s)
            entry['end_unix'] = time.time()
            phases[name] = entry

    try:
        driver = X11(gui.pid) if platform.system() == 'Linux' else Quartz(gui.pid)
        if isinstance(driver, Quartz):
            notes.append(f'macOS AXIsProcessTrusted={driver.trusted}, main display {driver.display}, '
                         f'window found={driver.window_found}')
        notes.append(f'window content origin {driver.origin}, size {driver.size}')
        with phase('startup', tail_s=0) as entry:
            entry['start_unix'] = started
            time.sleep(settle_s)
        driver.screenshot(out / 'shot-idle.png')
        with phase('list_wheel', expect='list_scroll'):
            for _ in range(3):
                driver.wheel(LIST_CENTER, True, 40, 40)
                driver.wheel(LIST_CENTER, False, 40, 40)
        with phase('list_keys', expect='list_scroll'):
            driver.click(LIST_CENTER)
            time.sleep(1)
            driver.key('j', 80, 60)   # vim Normal mode (default on): next row, details follow
            driver.key('k', 80, 60)
        with phase('list_far_wheel', expect='list_scroll', tail_s=2):
            # Far past the first 100-paper page: each next page is prefetched while scrolling.
            driver.wheel(LIST_CENTER, True, FAR_WHEEL_TICKS, 20)
        driver.screenshot(out / 'shot-list-far.png')
        with phase('list_to_end', expect='list_scroll', tail_s=3):
            driver.click(LIST_CENTER)
            time.sleep(0.5)
            # vim `G`: the last loaded row; the next page arrives and `G` goes further.
            driver.key('G', END_PRESSES, 150)
        driver.screenshot(out / 'shot-list-end.png')
        driver.key('g', 2, 100)  # `gg`: back to the top
        time.sleep(1)
        for form in ('compact', 'cards'):
            driver.primary_alt(LIST_FORMS[form])
            time.sleep(1.5)
            with phase(f'list_{form}', expect='list_scroll'):
                for _ in range(2):
                    driver.wheel(LIST_CENTER, True, 60, 30)
                    driver.wheel(LIST_CENTER, False, 60, 30)
            driver.screenshot(out / f'shot-list-{form}.png')
        driver.primary_alt(LIST_FORMS['table'])
        time.sleep(1)
        driver.screenshot(out / 'shot-list.png')
        if smart:
            # #96 every tab switch loads another list: Library, collections, smart collections.
            with phase('smart_switch', expect='list_first_page', tail_s=2) as entry:
                entry['switches'] = []
                at = 0
                for _ in range(SMART_CYCLES * len(SMART_TABS)):
                    at = (at + 1) % len(SMART_TABS)
                    entry['switches'].append(dict(unix=time.time(), tab=SMART_TABS[at]))
                    driver.next_tab()
                    time.sleep(1.5)
                    if SMART_TABS[at] == 'smart:needle' and not (out / 'shot-smart.png').exists():
                        driver.screenshot(out / 'shot-smart.png')
            driver.screenshot(out / 'shot-smart-end.png')
            rss_now('after_smart_switches')
        if list_only:
            with phase('idle', tail_s=0):
                time.sleep(3)
            driver.primary('q')
            try:
                gui.wait(15)
            except subprocess.TimeoutExpired:
                notes.append('quit shortcut did not end the GUI; terminated')
            raise ListOnlyDone
        rss_now('list_idle')
        with phase('pdf_open', expect='pdf_first_page', tail_s=1) as entry:
            driver.click(LIST_CENTER)  # focus the table so the palette shortcut is in scope
            time.sleep(0.5)
            open_link(driver, frames_path, link, entry)
        time.sleep(2)
        driver.screenshot(out / 'shot-pdf-open.png')
        rss_now('one_pdf_tab')
        # #94 Focus mode: the PDF tab's page column across the window (what Expand did).
        driver.primary_shift('Return')
        time.sleep(3)
        driver.screenshot(out / 'shot-pdf-expanded.png')
        driver.click(PDF_PAGE)  # focus the page column for the vim J/K/j/k keys
        time.sleep(1)
        with phase('page_turn_forward', expect='page_turn'):
            driver.key('J', 19, 700)
        driver.screenshot(out / 'shot-pdf-last.png')
        with phase('page_turn_back', expect='page_turn'):
            driver.key('K', 19, 700)
        with phase('page_jump', expect='page_turn'):
            for page in JUMPS:
                driver.click(PAGE_FIELD)
                time.sleep(0.3)
                driver.type(str(page))
                driver.key('Return')
                time.sleep(1.5)
        driver.click(PDF_PAGE)  # the page field had focus; j/k below need the page column
        time.sleep(1)
        with phase('pdf_wheel', expect='pdf_scroll'):
            for _ in range(2):
                driver.wheel(PDF_PAGE, True, 60, 40)
                driver.wheel(PDF_PAGE, False, 60, 40)
        with phase('pdf_keys', expect='pdf_scroll'):
            driver.key('j', 60, 50)
            driver.key('k', 60, 50)
        driver.screenshot(out / 'shot-pdf-end.png')
        rss_now('one_pdf_tab_paged')
        if split_link:
            # #95 a second PDF, then Split View of it (left) and the first PDF (right).
            with phase('second_pdf_open', expect='pdf_first_page', tail_s=1) as entry:
                open_link(driver, frames_path, split_link, entry)
            time.sleep(2)
            rss_now('two_pdf_tabs')
            with phase('split_open', expect='pdf_first_page', tail_s=1) as entry:
                entry['input_unix'] = time.time()
                driver.split_view()
                entry['first_page_seen'] = wait_span(frames_path, 'pdf_first_page', entry['input_unix'], 15)
            time.sleep(2)
            driver.screenshot(out / 'shot-split.png')
            rss_now('split_view')
            for side, point in (('left', SPLIT_LEFT), ('right', SPLIT_RIGHT)):
                driver.click(point)  # a press in a side gives it the keyboard
                time.sleep(1)
                with phase(f'split_page_{side}', expect='page_turn'):
                    driver.key('J', 19, 700)
            driver.screenshot(out / 'shot-split-paged.png')
            rss_now('split_view_paged')
            driver.click(SPLIT_LEFT)
            time.sleep(0.5)
            driver.primary_alt('s')  # scroll sync on
            time.sleep(1)
            with phase('split_sync_wheel', expect='pdf_scroll'):
                for _ in range(2):
                    driver.wheel(SPLIT_LEFT, False, 60, 40)
                    driver.wheel(SPLIT_LEFT, True, 60, 40)
            driver.screenshot(out / 'shot-split-sync.png')
            rss_now('split_view_synced')
        if links:
            # #94 more PDF tabs; only the active one renders, the others keep their state.
            with phase('pdf_tabs_open', expect='pdf_first_page', tail_s=1) as entry:
                entry['opened'] = []
                for extra in links:
                    step = {}
                    open_link(driver, frames_path, extra, step)
                    entry['opened'].append(step)
                    time.sleep(1.5)
            driver.screenshot(out / 'shot-pdf-tabs.png')
            rss_now('pdf_tabs_open')
            with phase('tab_switch', expect='tab_switch', tail_s=2) as entry:
                entry['switches'] = 2 * (len(links) + 2)
                for _ in range(entry['switches']):
                    driver.next_tab()
                    time.sleep(1.5)
            driver.screenshot(out / 'shot-tab-switch.png')
            rss_now('after_tab_switches')
        with phase('idle', tail_s=0):
            time.sleep(5)
        driver.primary('q')  # Quit: the app writes the recorder file once more on exit
        try:
            gui.wait(15)
        except subprocess.TimeoutExpired:
            notes.append('quit shortcut did not end the GUI; terminated (last <1 s of frames may be missing)')
    except ListOnlyDone:
        notes.append('--list-only: PDF phases skipped')
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        notes.append(f'driver error: {error!r}')
    finally:
        sampler.__exit__(None, None, None)
        if gui.poll() is None:
            gui.terminate()
            try:
                gui.wait(20)
            except subprocess.TimeoutExpired:
                gui.kill()
                gui.wait()
        reader.join(10)
        log.close()
        shutil.rmtree(runtime, ignore_errors=True)
    (out / 'rss.json').write_text(json.dumps(dict(
        method='ps RSS of the GUI and of the papersd it started, 0.5 s samples, last sample 3 s after '
               'each step (#30 / M6-2)', steps=rss, samples=sampler.samples), indent=2) + '\n')
    return dict(started_unix=started, phases=phases, notes=notes, exit_code=gui.returncode,
                driver=getattr(driver, 'name', None), rss=rss), gpui


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--out', required=True, help='new directory name under target/frame-timing-benchmark')
    parser.add_argument('--papers', type=int, default=10000)
    parser.add_argument('--pdfs', type=int, default=1000)
    parser.add_argument('--pages', type=int, default=20)
    parser.add_argument('--small', action='store_true', help='smoke scale: 200 papers, 20 PDFs x 4 pages')
    parser.add_argument('--pdfium', help='pinned PDFium library; default: fetch with scripts/pdfium/fetch.py')
    parser.add_argument('--reuse', help='earlier --out of this script: same library, rebuilt GUI')
    parser.add_argument('--xvfb', action='store_true', help='Linux: run on a private Xvfb 1400x900x24')
    parser.add_argument('--settle', type=float, default=15.0, help='seconds after launch before input')
    parser.add_argument('--list-only', action='store_true', help='#93: stop after the list phases')
    parser.add_argument('--tabs', type=int, default=5,
                        help='#94: PDF tabs open for the tab-switch phase (1 = no extra tabs)')
    parser.add_argument('--split', action='store_true',
                        help='#95: Split View phases (a second PDF beside the first) after the PDF phases')
    parser.add_argument('--smart', action='store_true',
                        help='#96: smart collection tab switches (list_first_page) after the list phases')
    args = parser.parse_args()
    if args.small:
        args.papers, args.pdfs, args.pages = 200, 20, 4
    if Path(args.out).name != args.out or args.out in ('.', '..'):
        parser.error('--out must be a single new directory name')
    os.umask(0o077)
    PARENT.mkdir(parents=True, exist_ok=True)
    out = PARENT / args.out
    out.mkdir()  # refuse to overwrite earlier evidence
    env = rep.environment()
    env['parameters'] = dict(papers=args.papers, pdfs=args.pdfs, pages_per_pdf=args.pages, seed=30,
                             reuse=args.reuse, xvfb=args.xvfb, settle_s=args.settle,
                             list_only=args.list_only, split=args.split, tabs=args.tabs,
                             smart=args.smart)
    if args.reuse:
        source = PARENT / args.reuse
        bin_dir = next(p for p in (source / 'prefix/bin', source / 'Bench.app/Contents/MacOS') if p.exists())
        gui, env['artifacts'] = build_gui()
        shutil.copy2(gui, bin_dir / 'citation-manager')
        library = source / 'library'
        env['parameters'].update(json.loads((source / 'environment.json').read_text())['parameters'],
                                 reuse=args.reuse)
        seed = json.loads((source / 'seed.json').read_text())
    else:
        bin_dir, library = prepare_library(out, args, env)
        seed = json.loads((out / 'seed.json').read_text())
    paper = uuid.UUID(int=(1 << 96) | (int(seed.get('first_pdf_owner', 0)) + 1))
    link = f"paper://{paper}/attachment/{seed['attachments'][0]}/page/1"
    links = [pdf_link(seed, k, env['parameters']['papers'], env['parameters']['pdfs'])
             for k in range(1, max(1, min(args.tabs, len(seed['attachments']))))]
    if platform.system() == 'Linux':
        env['x_tools'] = {t: shutil.which(t) is not None for t in ('Xvfb', 'xdotool', 'xclip', 'import')}
        env['dev_dri_present'] = Path('/dev/dri').exists()  # no GPU node: software rendering
        env['vulkan_icds'] = sorted(p.name for p in Path('/usr/share/vulkan/icd.d').glob('*.json')) \
            if Path('/usr/share/vulkan/icd.d').exists() else []
    (out / 'environment.json').write_text(json.dumps(env, indent=2) + '\n')
    if args.smart:
        seed_smart(library)
    print('driving the GUI', flush=True)
    with xvfb(args.xvfb):
        env['display'] = os.environ.get('DISPLAY')
        split_link = split_partner_link(seed, env['parameters']['papers'], env['parameters']['pdfs']) \
            if args.split else None
        run, gpui = drive(bin_dir, library, out, link, args.settle, args.list_only, links, library,
                          split_link, args.smart)
    (out / 'environment.json').write_text(json.dumps(env, indent=2) + '\n')
    (out / 'phases.json').write_text(json.dumps(run, indent=2) + '\n')
    (out / 'gpui-frames.json').write_text(json.dumps(dict(
        format=['arrival_unix_s', 'draw_present_ms'],
        source='GPUI ZED_MEASUREMENTS=1 "frame duration" (Window::draw + present), stderr', frames=gpui)) + '\n')
    doc = load(out / 'frames.json')
    if doc is None:
        raise ValueError('the GUI wrote no frames.json (recorder not enabled or GUI failed); see gui.log')
    summary = summarize(doc, gpui, run['phases'])
    summary.update(notes=run['notes'], driver=run['driver'], gui_exit_code=run['exit_code'],
                   environment_file='environment.json')
    if 'smart_switch' in run['phases']:
        summary['smart_switch'] = switch_latencies(doc, run['phases']['smart_switch'].get('switches', []))
    (out / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
    for name, entry in summary['phases'].items():
        frame = entry['app_frame'] or {}
        present = entry['gpui_draw_present'] or {}
        print(f"{name}: frames={frame.get('n')} app p50/p95/max={frame.get('p50_ms')}/{frame.get('p95_ms')}/"
              f"{frame.get('max_ms')} ms; draw+present p95={present.get('p95_ms')}; "
              f"spans={ {k: v['duration'] for k, v in entry['spans'].items()} }; observed={entry['observed']}")
    print(out)


if __name__ == '__main__':
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        print(f'benchmark failed: {error}', file=sys.stderr)
        sys.exit(1)
