#!/usr/bin/env python3
"""#88 Screenshots of the Component Gallery: every group in Light and Dark and both densities.

Each screen runs in its own private Xvfb sized exactly like the gallery window (the window
opens at the screen origin), waits for the gallery's ready file (written after the second
drawn frame), and captures the whole screen with ImageMagick `import`. Nothing in the gallery
depends on time or the pointer, so the same build, fonts and Mesa driver give the same PNGs.

    python3 scripts/gallery_screenshots.py --binary target/debug/component-gallery --out DIR
    python3 scripts/gallery_screenshots.py --binary BIN --out DIR --group menus --scheme dark

Needs Xvfb and ImageMagick (`import`). Linux only (CI: the `linux-native` job). Fonts: the
gallery draws with GPUI's system UI font, IBM Plex Sans on Linux (`fonts-ibm-plex`).
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

GROUPS = ['buttons', 'navigation', 'menus', 'inputs', 'feedback', 'layout']
SCHEMES = ['light', 'dark']
DENSITIES = ['comfortable', 'compact']
WIDTH, HEIGHT = 1280, 900


def screen_name(group, scheme, density):
    return f'{group}-{scheme}-{density}.png'


def plan(groups, schemes, densities):
    """Every (group, scheme, density) to capture, in a stable order."""
    return [(g, s, d) for g in groups for s in schemes for d in densities]


def free_display():
    for number in range(91, 160):
        if not Path(f'/tmp/.X11-unix/X{number}').exists() and not Path(f'/tmp/.X{number}-lock').exists():
            return number
    raise RuntimeError('no free X display number')


def capture(binary, out, group, scheme, density, timeout):
    number = free_display()
    display = f':{number}'
    server = subprocess.Popen(['Xvfb', display, '-screen', '0', f'{WIDTH}x{HEIGHT}x24', '-nolisten', 'tcp'],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    ready = out / f'.ready-{group}-{scheme}-{density}'
    ready.unlink(missing_ok=True)
    env = dict(os.environ, DISPLAY=display)
    env.pop('WAYLAND_DISPLAY', None)
    log = (out / f'{group}-{scheme}-{density}.log').open('w')
    app = None
    try:
        deadline = time.monotonic() + 10
        while not Path(f'/tmp/.X11-unix/X{number}').exists():
            if time.monotonic() > deadline or server.poll() is not None:
                raise RuntimeError(f'Xvfb {display} did not start')
            time.sleep(0.1)
        app = subprocess.Popen([str(binary), '--group', group, '--scheme', scheme, '--density', density,
                                '--size', f'{WIDTH}x{HEIGHT}', '--ready-file', str(ready)],
                               env=env, stdout=log, stderr=subprocess.STDOUT)
        deadline = time.monotonic() + timeout
        while not ready.exists():
            if app.poll() is not None:
                raise RuntimeError(f'gallery exited with {app.returncode} ({group} {scheme} {density})')
            if time.monotonic() > deadline:
                raise RuntimeError(f'gallery not ready after {timeout}s ({group} {scheme} {density})')
            time.sleep(0.1)
        # The ready file is written after the second frame; give the compositor-less X
        # server a moment to receive the presented buffer.
        time.sleep(0.5)
        target = out / screen_name(group, scheme, density)
        subprocess.run(['import', '-display', display, '-window', 'root', str(target)], check=True, env=env)
        return target
    finally:
        if app is not None and app.poll() is None:
            app.terminate()
            try:
                app.wait(10)
            except subprocess.TimeoutExpired:
                app.kill()
        log.close()
        server.terminate()
        server.wait(10)
        ready.unlink(missing_ok=True)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('--binary', required=True, help='component-gallery executable')
    parser.add_argument('--out', required=True, help='directory for the PNGs and logs')
    parser.add_argument('--group', choices=GROUPS, action='append')
    parser.add_argument('--scheme', choices=SCHEMES, action='append')
    parser.add_argument('--density', choices=DENSITIES, action='append')
    parser.add_argument('--timeout', type=float, default=60)
    args = parser.parse_args(argv)
    for tool in ('Xvfb', 'import'):
        if shutil.which(tool) is None:
            parser.error(f'{tool} is required')
    binary = Path(args.binary).resolve()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    shots = []
    for group, scheme, density in plan(args.group or GROUPS, args.scheme or SCHEMES, args.density or DENSITIES):
        shots.append(capture(binary, out, group, scheme, density, args.timeout))
        print(f'captured {shots[-1]}')
    print(f'{len(shots)} gallery screenshots in {out}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
