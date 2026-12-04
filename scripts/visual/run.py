#!/usr/bin/env python3
"""#110 (M6-20) visual regression of the real desktop app: fixed scenes, compared with baselines.

Linux only: each scene runs the real GUI (`citation-manager` + `papersd`, debug or release) on
its own private Xvfb, sized exactly like the window, with software Vulkan (Mesa lavapipe), a
private font set (`environment.json`: IBM Plex Sans, IPAGothic for Japanese, DejaVu Sans for
symbols such as ⁺), DPI 96 / scale factor 1, `C.UTF-8`, `TZ=UTC` and a private HOME. The app
starts in capture mode (`CM_VISUAL_SCENE`, see crates/desktop/src/visual.rs): it reaches the
scene's state through its own key bindings and commands, waits until nothing is in flight and
nothing is drawn, and writes a ready file. The root window is then grabbed with ImageMagick
`import` (twice, until two grabs agree) and compared with
tests/visual/linux-xvfb-lavapipe/<scene>.png.

Every scene starts from a copy of one fixed library (scripts/visual/fixture.rs, indexed once by
papersd) and a settings file with the scene's theme and density (settings.json).

    # CI / check: build first, then
    cargo build -p cm-daemon --bins --features desktop-bootstrap
    cargo build -p cm-storage --example visual_fixture
    python3 scripts/visual/run.py --build-dir target/debug \\
        --pdfium target/pdfium-linux/lib/libpdfium.so --out target/visual
    # One scene, three captures that must agree with each other and with the baseline:
    python3 scripts/visual/run.py ... --scene library-single-light-comfortable --repeat 3
    # Intentional UI change: regenerate, then review the PNG diff in the PR.
    python3 scripts/visual/run.py ... --update --reason "M6-19 tab strip: drag handle"

Exit status: 0 all scenes match, 1 a scene differs (expected / actual / diff PNGs under
<out>/diff), 2 the run itself failed (environment, fixture, app error or timeout).
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
from visual import imagediff  # noqa: E402

SCENES = HERE / 'scenes.json'
SETTINGS = HERE / 'settings.json'
ENVIRONMENT = HERE / 'environment.json'
BASELINES = ROOT / 'tests/visual/linux-xvfb-lavapipe'
MANIFEST = BASELINES / 'manifest.json'
SCENE_SCHEMA = 'cm-visual-scene/1'
THEMES = {'light': 'Light', 'dark': 'Dark'}
DENSITIES = {'comfortable': 'Comfortable', 'compact': 'Compact'}
# Marks a directory as this script's output: only such a directory is deleted for a new run.
OUT_MARKER = '.cm-visual-out'


class RunError(Exception):
    """The run could not produce a screenshot (not a visual difference)."""


# ---------------------------------------------------------------- scenes (pure, tested)

def scene_name(base, theme, density, width, standard_width):
    name = f'{base}-{theme}-{density}'
    return name if width == standard_width else f'{name}-w{width}'


def load_scenes(path=SCENES):
    """Expand every scene into its variants: one dict per screenshot, in file order."""
    spec = json.loads(Path(path).read_text(encoding='utf-8'))
    if spec.get('schema') != 'cm-visual-scenes/1':
        raise ValueError('scenes.json: unknown schema')
    standard_w, height = spec['standard_window']
    tolerance = spec['tolerance']
    out, seen = [], set()
    for scene in spec['scenes']:
        for variant in scene['variants']:
            theme, density, width = variant
            if theme not in THEMES or density not in DENSITIES:
                raise ValueError(f"{scene['name']}: unknown variant {variant}")
            name = scene_name(scene['name'], theme, density, width, standard_w)
            if name in seen:
                raise ValueError(f'duplicate scene {name}')
            seen.add(name)
            masks = scene.get('masks', [])
            imagediff.validate_masks(masks, width, height, tolerance['max_mask_share'])
            out.append(dict(name=name, base=scene['name'], screen=scene['screen'], theme=THEMES[theme],
                            density=DENSITIES[density], width=width, height=height,
                            steps=scene['steps'], masks=masks,
                            channel_tolerance=tolerance['channel'], pixel_budget=tolerance['pixels']))
    return out


def settings_for(scene, template=SETTINGS):
    settings = json.loads(Path(template).read_text(encoding='utf-8'))
    settings['theme'] = scene['theme']
    settings['density'] = scene['density']
    return settings


def scene_file(scene, ready):
    return dict(schema=SCENE_SCHEMA, window=dict(width=scene['width'], height=scene['height']),
                ready_file=str(ready), steps=scene['steps'])


def select(scenes, names):
    if not names:
        return scenes
    by_name = {s['name']: s for s in scenes}
    unknown = [n for n in names if n not in by_name and not any(s['base'] == n for s in scenes)]
    if unknown:
        raise ValueError(f'unknown scenes: {unknown}')
    return [s for s in scenes if s['name'] in names or s['base'] in names]


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def manifest_entry(png):
    image = imagediff.read_png(png)
    return dict(sha256=sha256(png), width=image.width, height=image.height)


# ---------------------------------------------------------------- environment

def fonts(out):
    """Copy the pinned font files (SHA-256 checked) into a private directory and write the
    fontconfig file that names only it, so no other installed font can be picked."""
    spec = json.loads(ENVIRONMENT.read_text(encoding='utf-8'))['fonts']
    directory = out / 'fonts'
    directory.mkdir(parents=True, exist_ok=True)
    for entry in spec:
        source = Path(entry['path'])
        if not source.is_file():
            raise RunError(f"font {source} is missing: install the {entry['package']} package")
        digest = sha256(source)
        if digest != entry['sha256']:
            raise RunError(f"font {source} has SHA-256 {digest}, expected {entry['sha256']} "
                           f"({entry['package']} {entry['version']}): the baselines would not apply")
        shutil.copyfile(source, directory / source.name)
    cache = out / 'fontconfig-cache'
    cache.mkdir(exist_ok=True)
    conf = out / 'fonts.conf'
    conf.write_text('<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "fonts.dtd">\n<fontconfig>\n'
                    f'  <dir>{directory}</dir>\n  <cachedir>{cache}</cachedir>\n</fontconfig>\n')
    return conf


def environment_record():
    packages = json.loads(ENVIRONMENT.read_text(encoding='utf-8'))['packages']
    versions = {}
    for package in packages:
        result = subprocess.run(['dpkg-query', '-W', '-f', '${Version}', package], capture_output=True, text=True)
        versions[package] = result.stdout.strip() if result.returncode == 0 else None
    release = Path('/etc/os-release')
    os_name = next((line.split('=', 1)[1].strip('"') for line in release.read_text().splitlines()
                    if line.startswith('PRETTY_NAME=')), None) if release.exists() else None
    return dict(os=os_name, packages=versions)


def prepare_prefix(build_dir, pdfium, out):
    """<prefix>/bin and <prefix>/lib/citation-manager/libpdfium.so, the layout papersd loads
    PDFium from (copies: the executables find their siblings by their real path)."""
    prefix = out / 'prefix'
    (prefix / 'bin').mkdir(parents=True, exist_ok=True)
    (prefix / 'lib/citation-manager').mkdir(parents=True, exist_ok=True)
    for name in ('citation-manager', 'papersd'):
        source = build_dir / name
        if not source.is_file():
            raise RunError(f'{source} is missing: cargo build -p cm-daemon --bins --features desktop-bootstrap')
        shutil.copy2(source, prefix / 'bin' / name)
    if not pdfium.is_file():
        raise RunError(f'{pdfium} is missing: python3 scripts/pdfium/fetch.py --platform linux-x64 DIR')
    shutil.copy2(pdfium, prefix / 'lib/citation-manager/libpdfium.so')
    return prefix


def private_dir(path):
    path.mkdir(parents=True, exist_ok=True)
    path.chmod(0o700)
    return path


def base_env(out, fonts_conf):
    home = private_dir(out / 'home')
    env = {k: v for k, v in os.environ.items() if k in ('PATH',)}
    env.update(HOME=str(home), XDG_CONFIG_HOME=str(home / '.config'), XDG_DATA_HOME=str(home / '.local/share'),
               XDG_CACHE_HOME=str(home / '.cache'), FONTCONFIG_FILE=str(fonts_conf), LANG='C.UTF-8',
               LC_ALL='C.UTF-8', TZ='UTC', GPUI_X11_SCALE_FACTOR='1',
               VK_ICD_FILENAMES='/usr/share/vulkan/icd.d/lvp_icd.json')
    return env


def kill_papersd(library):
    """papersd outlives the GUI until its idle timeout; stop the one serving `library`."""
    needle = f'--library\0{library}\0'.encode()
    for proc in Path('/proc').iterdir():
        if not proc.name.isdigit():
            continue
        try:
            cmdline = (proc / 'cmdline').read_bytes()
        except OSError:
            continue
        if b'papersd' in cmdline.split(b'\0', 1)[0] and needle in cmdline + b'\0':
            try:
                os.kill(int(proc.name), signal.SIGTERM)
            except ProcessLookupError:
                pass


def build_fixture(prefix, seeder, out, env):
    """Seed the fixed library, then let papersd index its PDFs (it extracts pending PDFs on
    start and exits after the idle timeout)."""
    library = out / 'fixture/library'
    if library.exists():
        shutil.rmtree(library)
    library.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run([str(seeder), 'seed', str(library), str(out / 'fixture/pdfs')], check=True,
                   stdout=subprocess.DEVNULL)
    runtime = private_dir(Path(tempfile.mkdtemp(prefix='cmv-', dir='/tmp')))
    try:
        with (out / 'fixture/papersd-index.log').open('w') as log:
            daemon = subprocess.Popen([str(prefix / 'bin/papersd'), '--library', str(library), '--runtime-dir',
                                       str(runtime), '--idle-timeout-ms', '1500'],
                                      stdin=subprocess.DEVNULL, stdout=log, stderr=log, env=env)
            try:
                code = daemon.wait(180)
            except subprocess.TimeoutExpired:
                daemon.kill()
                raise RunError('papersd did not finish indexing the fixture in 180 s')
        if code != 0:
            raise RunError(f'indexing papersd exited {code} (see fixture/papersd-index.log)')
    finally:
        shutil.rmtree(runtime, ignore_errors=True)
    import sqlite3
    db = sqlite3.connect(f'file:{library}/library.sqlite?mode=ro', uri=True)
    try:
        states = dict(db.execute('SELECT status, count(*) FROM fulltext_extractions GROUP BY status').fetchall())
    finally:
        db.close()
    if set(states) != {'complete'}:
        raise RunError(f'fixture PDFs not fully indexed: {states}')
    return library


def free_display():
    for number in range(91, 300):
        if not Path(f'/tmp/.X11-unix/X{number}').exists() and not Path(f'/tmp/.X{number}-lock').exists():
            return number
    raise RunError('no free X display number')


def grab(display, path, env):
    subprocess.run(['import', '-display', display, '-window', 'root', '-depth', '8', f'ppm:{path}'],
                   check=True, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return imagediff.decode_ppm(path.read_bytes())


def capture(scene, prefix, fixture, work, env_base, timeout):
    """Run the scene in a fresh library copy on a private Xvfb; the screenshot as an Image."""
    if work.exists():
        shutil.rmtree(work)
    private_dir(work)
    library = work / 'library'
    shutil.copytree(fixture, library, symlinks=True)
    ui = private_dir(work / 'ui')
    settings = ui / 'settings.json'
    settings.write_text(json.dumps(settings_for(scene), indent=2) + '\n')
    settings.chmod(0o600)
    ready = work / 'ready.json'
    (work / 'scene.json').write_text(json.dumps(scene_file(scene, ready), ensure_ascii=False, indent=2) + '\n')
    number = free_display()
    display = f':{number}'
    runtime = private_dir(Path(tempfile.mkdtemp(prefix='cmv-', dir='/tmp')))
    env = dict(env_base, DISPLAY=display, XDG_RUNTIME_DIR=str(runtime), CM_VISUAL_SCENE=str(work / 'scene.json'))
    server = subprocess.Popen(['Xvfb', display, '-screen', '0', f"{scene['width']}x{scene['height']}x24",
                               '-dpi', '96', '-nolisten', 'tcp', '-nocursor'],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    log = (work / 'app.log').open('w')
    app = None
    try:
        deadline = time.monotonic() + 10
        while not Path(f'/tmp/.X11-unix/X{number}').exists():
            if time.monotonic() > deadline or server.poll() is not None:
                raise RunError(f'Xvfb {display} did not start')
            time.sleep(0.05)
        app = subprocess.Popen([str(prefix / 'bin/citation-manager'), '--library', str(library),
                                '--settings', str(settings)], env=env, stdin=subprocess.DEVNULL,
                               stdout=log, stderr=subprocess.STDOUT)
        deadline = time.monotonic() + timeout
        while not ready.exists():
            if app.poll() is not None:
                raise RunError(f"{scene['name']}: the app exited with {app.returncode} (see {work / 'app.log'})")
            if time.monotonic() > deadline:
                raise RunError(f"{scene['name']}: not ready after {timeout} s (see {work / 'app.log'})")
            time.sleep(0.05)
        outcome = json.loads(ready.read_text())
        if outcome.get('status') != 'ready':
            raise RunError(f"{scene['name']}: {outcome.get('error')}")
        # Two grabs that agree: the presented frame is the settled one.
        previous = grab(display, work / 'grab-0.ppm', env)
        for attempt in range(1, 20):
            time.sleep(0.15)
            current = grab(display, work / f'grab-{attempt % 2}.ppm', env)
            if current.rgb == previous.rgb:
                return current
            previous = current
        raise RunError(f"{scene['name']}: the screen kept changing after the scene was ready")
    finally:
        if app is not None and app.poll() is None:
            app.terminate()
            try:
                app.wait(10)
            except subprocess.TimeoutExpired:
                app.kill()
        log.close()
        kill_papersd(library)
        server.terminate()
        server.wait(10)
        shutil.rmtree(runtime, ignore_errors=True)


# ---------------------------------------------------------------- main

def write_manifest(entries, reason, environment):
    manifest = json.loads(MANIFEST.read_text()) if MANIFEST.exists() else {}
    baselines = manifest.get('baselines', {})
    baselines.update(entries)
    names = {s['name'] for s in load_scenes()}
    manifest = dict(schema='cm-visual-baselines/1', environment=environment, last_update_reason=reason,
                    baselines={k: baselines[k] for k in sorted(baselines) if k in names})
    MANIFEST.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + '\n')


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('--build-dir', type=Path, required=True,
                        help='cargo target profile dir with citation-manager, papersd and examples/visual_fixture')
    parser.add_argument('--pdfium', type=Path, required=True, help='the pinned libpdfium.so')
    parser.add_argument('--out', type=Path, default=ROOT / 'target/visual')
    parser.add_argument('--scene', action='append', default=[], help='scene or scene group (repeatable)')
    parser.add_argument('--repeat', type=int, default=1, help='captures per scene; all must be identical')
    parser.add_argument('--timeout', type=float, default=120)
    parser.add_argument('--update', action='store_true', help='write the captures as the new baselines')
    parser.add_argument('--reason', help='with --update: why the baselines change (kept in the manifest)')
    args = parser.parse_args(argv)
    if args.update and not (args.reason or '').strip():
        parser.error('--update needs --reason: say what changed in the UI and why')
    if sys.platform != 'linux':
        parser.error('the visual regression check runs on Linux (Xvfb) only; macOS baselines are not kept')
    for tool in ('Xvfb', 'import', 'dpkg-query'):
        if shutil.which(tool) is None:
            parser.error(f'{tool} is required (apt: xvfb imagemagick)')
    out = args.out.resolve()
    if out.exists() and any(out.iterdir()) and not (out / OUT_MARKER).exists():
        parser.error(f'{out} is not empty and is not an earlier --out of this script: choose another --out')
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    (out / OUT_MARKER).write_text('Output of scripts/visual/run.py; replaced on the next run.\n')
    try:
        scenes = select(load_scenes(), args.scene)
        environment = environment_record()
        (out / 'environment.json').write_text(json.dumps(environment, indent=2) + '\n')
        build_dir = args.build_dir.resolve()
        prefix = prepare_prefix(build_dir, args.pdfium.resolve(), out)
        env = base_env(out, fonts(out))
        fixture = build_fixture(prefix, build_dir / 'examples/visual_fixture', out, env)
    except (RunError, ValueError, subprocess.CalledProcessError) as error:
        print(f'visual: {error}', file=sys.stderr)
        return 2
    manifest = json.loads(MANIFEST.read_text()) if MANIFEST.exists() else {}
    manifest.setdefault('baselines', {})
    if not args.update and manifest.get('environment', {}).get('packages') != environment['packages']:
        print('visual: warning: this environment differs from the one the baselines were made in:\n'
              f"  baselines: {manifest.get('environment', {}).get('packages')}\n  here:      {environment['packages']}",
              file=sys.stderr)
    (out / 'actual').mkdir()
    report, failed, updated = [], False, {}
    for scene in scenes:
        started = time.monotonic()
        try:
            shots = [capture(scene, prefix, fixture, out / 'work' / scene['name'], env, args.timeout)
                     for _ in range(args.repeat)]
        except (RunError, subprocess.CalledProcessError) as error:
            print(f'visual: {error}', file=sys.stderr)
            return 2
        actual_png = out / 'actual' / f"{scene['name']}.png"
        imagediff.write_png(actual_png, shots[0])
        row = dict(scene=scene['name'], screen=scene['screen'], seconds=round(time.monotonic() - started, 1),
                   repeat_identical=all(s.rgb == shots[0].rgb for s in shots))
        if not row['repeat_identical']:
            failed = True
            for n, shot in enumerate(shots):
                imagediff.write_png(out / 'actual' / f"{scene['name']}.repeat-{n}.png", shot)
        baseline = BASELINES / f"{scene['name']}.png"
        if args.update:
            if row['repeat_identical']:
                BASELINES.mkdir(parents=True, exist_ok=True)
                imagediff.write_png(baseline, shots[0])
                updated[scene['name']] = manifest_entry(baseline)
            row['result'] = 'updated' if row['repeat_identical'] else 'not updated (captures differ)'
        elif not baseline.exists():
            failed = True
            row['result'] = 'no baseline'
        elif manifest['baselines'].get(scene['name'], {}).get('sha256') != sha256(baseline):
            # A baseline changes only through --update, which records why in the manifest.
            failed = True
            row['result'] = 'baseline not in manifest'
        else:
            expected = imagediff.read_png(baseline)
            result = imagediff.compare(expected, shots[0], scene['channel_tolerance'], scene['pixel_budget'],
                                       scene['masks'])
            row.update(result)
            row['result'] = 'match' if result['passed'] else 'DIFFERS'
            if not result['passed']:
                failed = True
                diff = out / 'diff'
                diff.mkdir(exist_ok=True)
                shutil.copyfile(baseline, diff / f"{scene['name']}.expected.png")
                shutil.copyfile(actual_png, diff / f"{scene['name']}.actual.png")
                if result['reason'] != 'size':
                    imagediff.write_png(diff / f"{scene['name']}.diff.png",
                                        imagediff.diff_image(expected, shots[0], scene['channel_tolerance'],
                                                             scene['masks']))
        report.append(row)
        print(f"{row['result']:>9}  {scene['name']}  ({row['seconds']} s"
              f"{'' if row.get('differing') is None else ', ' + str(row['differing']) + ' px over tolerance'})",
              flush=True)
    if args.update and updated:
        write_manifest(updated, args.reason.strip(), environment)
    (out / 'report.json').write_text(json.dumps(dict(environment=environment, scenes=report), indent=2,
                                                ensure_ascii=False) + '\n')
    print(f"{sum(1 for r in report if r['result'] in ('match', 'updated'))}/{len(report)} scenes "
          f"{'updated' if args.update else 'match'}; report: {out / 'report.json'}")
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
