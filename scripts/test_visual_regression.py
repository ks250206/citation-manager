"""#110 (M6-20) visual regression: the comparer, the scene list and the committed baselines.

The captures themselves need Xvfb and the built app (scripts/visual/run.py, its own CI step);
these tests check everything around them that runs anywhere.
"""
import json
from pathlib import Path
import struct
import tempfile
import unittest
import zlib

from visual import imagediff, run

# The screens #110 requires a baseline for (scene group -> screen).
REQUIRED = {
    'library-single': 'Library, one paper selected',
    'library-multi': 'Library, several selected',
    'search': 'Search',
    'inspector': 'Inspector',
    'import-review': 'Universal Add / Import review',
    'pdf': 'PDF',
    'split': 'Split View',
    'empty': 'empty state',
    'loading': 'loading state',
    'error': 'error state',
}


def image(width, height, colour=(255, 255, 255)):
    return imagediff.Image(width, height, bytes(colour) * (width * height))


def with_pixel(img, x, y, colour):
    data = bytearray(img.rgb)
    i = (y * img.width + x) * 3
    data[i:i + 3] = bytes(colour)
    return imagediff.Image(img.width, img.height, bytes(data))


def png_with_filter(img, kind, alpha=False):
    """A PNG whose every row uses PNG filter `kind` (to test the decoder's unfiltering)."""
    channels = 4 if alpha else 3
    rows, previous = [], bytes(img.width * channels)
    for y in range(img.height):
        row = img.row(y)
        if alpha:
            row = b''.join(row[i:i + 3] + b'\xff' for i in range(0, len(row), 3))
        out = bytearray()
        for i, value in enumerate(row):
            left = row[i - channels] if i >= channels else 0
            up = previous[i]
            upper_left = previous[i - channels] if i >= channels else 0
            predictor = [0, left, up, (left + up) >> 1, imagediff._paeth(left, up, upper_left)][kind]
            out.append((value - predictor) & 0xff)
        rows.append(bytes([kind]) + bytes(out))
        previous = row
    header = struct.pack('>IIBBBBB', img.width, img.height, 8, 6 if alpha else 2, 0, 0, 0)
    return (imagediff.PNG_SIGNATURE + imagediff._chunk(b'IHDR', header)
            + imagediff._chunk(b'IDAT', zlib.compress(b''.join(rows))) + imagediff._chunk(b'IEND', b''))


def chunk_kinds(data):
    kinds, pos = [], 8
    while pos < len(data):
        (length,) = struct.unpack('>I', data[pos:pos + 4])
        kinds.append(data[pos + 4:pos + 8])
        pos += 12 + length
    return kinds


def gradient(width, height):
    return imagediff.Image(width, height, bytes((x * 7 + y * 13 + c * 50) & 0xff
                                                for y in range(height) for x in range(width) for c in range(3)))


class CodecTest(unittest.TestCase):
    def test_png_round_trip_is_exact_and_byte_stable(self):
        img = gradient(17, 9)
        data = imagediff.encode_png(img)
        self.assertEqual(imagediff.decode_png(data), img)
        self.assertEqual(imagediff.encode_png(imagediff.decode_png(data)), data)

    def test_decoder_undoes_every_png_filter_and_drops_alpha(self):
        img = gradient(11, 6)
        for kind in range(5):
            for alpha in (False, True):
                with self.subTest(filter=kind, alpha=alpha):
                    self.assertEqual(imagediff.decode_png(png_with_filter(img, kind, alpha)), img)

    def test_decoder_rejects_what_it_cannot_read(self):
        with self.assertRaises(ValueError):
            imagediff.decode_png(b'GIF89a')
        data = bytearray(imagediff.encode_png(image(2, 2)))
        data[-20] ^= 0xff  # inside IDAT: its CRC no longer matches
        with self.assertRaises(ValueError):
            imagediff.decode_png(bytes(data))

    def test_ppm_with_a_comment(self):
        img = gradient(3, 2)
        data = b'P6\n# grabbed\n3 2\n255\n' + img.rgb
        self.assertEqual(imagediff.decode_ppm(data), img)
        with self.assertRaises(ValueError):
            imagediff.decode_ppm(b'P6\n3 2\n255\n' + img.rgb[:-1])


class CompareTest(unittest.TestCase):
    def test_identical_and_within_tolerance_pass(self):
        a = image(20, 10)
        self.assertEqual(imagediff.compare(a, a, 4, 0)['differing'], 0)
        b = with_pixel(a, 3, 3, (251, 255, 255))
        result = imagediff.compare(a, b, 4, 0)
        self.assertTrue(result['passed'])
        self.assertEqual((result['differing'], result['max_delta']), (0, 4))

    def test_pixels_over_the_tolerance_count_against_the_budget(self):
        a = image(20, 10)
        b = with_pixel(with_pixel(a, 1, 2, (250, 255, 255)), 7, 8, (0, 0, 0))
        result = imagediff.compare(a, b, 4, 1)
        self.assertFalse(result['passed'])
        self.assertEqual((result['differing'], result['max_delta'], result['bbox']), (2, 255, [1, 2, 7, 8]))
        self.assertTrue(imagediff.compare(a, b, 4, 2)['passed'])

    def test_a_size_change_never_passes(self):
        result = imagediff.compare(image(20, 10), image(21, 10), 255, 10 ** 6)
        self.assertEqual((result['passed'], result['reason']), (False, 'size'))

    def test_masks_exclude_only_their_rectangle(self):
        a = image(20, 10)
        b = with_pixel(with_pixel(a, 5, 5, (0, 0, 0)), 9, 5, (0, 0, 0))
        mask = [dict(x=4, y=4, w=3, h=3, reason='clock')]
        result = imagediff.compare(a, b, 4, 0, mask)
        self.assertEqual(result['differing'], 1)
        self.assertEqual(result['bbox'], [9, 5, 9, 5])

    def test_diff_image_marks_differences_red_and_masks_blue(self):
        a = image(6, 4)
        b = with_pixel(a, 1, 1, (0, 0, 0))
        diff = imagediff.diff_image(a, b, 4, [dict(x=4, y=0, w=2, h=1, reason='x')])
        self.assertEqual(diff.rgb[(1 * 6 + 1) * 3:(1 * 6 + 1) * 3 + 3], b'\xff\x00\x00')
        self.assertEqual(diff.rgb[4 * 3:4 * 3 + 3], b'\x60\x90\xff')
        self.assertEqual(diff.rgb[0:3], bytes((255, 255, 255)))

    def test_masks_need_a_reason_must_fit_and_stay_small(self):
        ok = dict(x=0, y=0, w=10, h=10, reason='a clock')
        imagediff.validate_masks([ok], 100, 100, 0.02)
        for bad in (dict(ok, reason=' '), dict(ok, x=95), dict(ok, w=0), dict(ok, w=30)):
            with self.subTest(mask=bad), self.assertRaises(ValueError):
                imagediff.validate_masks([bad], 100, 100, 0.02)
        with self.assertRaises(ValueError):  # together over 2 %
            imagediff.validate_masks([ok, dict(ok, y=10, h=11)], 100, 100, 0.02)


class ScenesTest(unittest.TestCase):
    def setUp(self):
        self.spec = json.loads(run.SCENES.read_text(encoding='utf-8'))
        self.scenes = run.load_scenes()

    def test_tolerance_is_strict(self):
        tolerance = self.spec['tolerance']
        self.assertLessEqual(tolerance['channel'], 8)
        self.assertLessEqual(tolerance['pixels'], 50)
        self.assertLessEqual(tolerance['max_mask_share'], 0.02)

    def test_every_required_screen_has_light_dark_and_both_densities(self):
        groups = {}
        for scene in self.scenes:
            groups.setdefault(scene['base'], []).append(scene)
        for base, what in REQUIRED.items():
            with self.subTest(screen=what):
                self.assertIn(base, groups)
                self.assertEqual({s['theme'] for s in groups[base]}, {'Light', 'Dark'})
        self.assertEqual({s['density'] for s in self.scenes}, {'Comfortable', 'Compact'})
        for base in ('library-single', 'library-multi'):
            self.assertEqual({s['density'] for s in groups[base]}, {'Comfortable', 'Compact'})

    def test_standard_and_narrow_widths(self):
        standard, _ = self.spec['standard_window']
        widths = {s['width'] for s in self.scenes}
        self.assertIn(standard, widths)
        # The ADR's breakpoints: the Inspector becomes a drawer below 1020 px, the navigation a
        # rail below 700 px. Both narrow layouts are captured.
        self.assertTrue(any(700 <= w < 1020 for w in widths))
        self.assertTrue(any(w < 700 for w in widths))
        for base in ('library-single', 'search', 'pdf'):
            self.assertTrue(any(s['width'] < 1020 for s in self.scenes if s['base'] == base), base)

    def test_names_are_unique_and_encode_the_variant(self):
        names = [s['name'] for s in self.scenes]
        self.assertEqual(len(names), len(set(names)))
        for scene in self.scenes:
            self.assertTrue(scene['name'].startswith(f"{scene['base']}-{scene['theme'].lower()}-"
                                                     f"{scene['density'].lower()}"))
            self.assertRegex(scene['name'], r'^[a-z0-9-]+$')

    def test_settings_and_scene_file_follow_the_variant(self):
        scene = next(s for s in self.scenes if s['theme'] == 'Dark' and s['density'] == 'Compact')
        settings = run.settings_for(scene)
        self.assertEqual((settings['theme'], settings['density']), ('Dark', 'Compact'))
        template = json.loads(run.SETTINGS.read_text(encoding='utf-8'))
        self.assertEqual({k for k in settings if settings[k] != template[k]} - {'theme', 'density'}, set())
        file = run.scene_file(scene, Path('/x/ready.json'))
        self.assertEqual(file['schema'], 'cm-visual-scene/1')
        self.assertEqual(file['window'], dict(width=scene['width'], height=scene['height']))
        self.assertEqual(file['steps'], scene['steps'])

    def test_select_by_scene_or_group(self):
        one = run.select(self.scenes, ['search-light-comfortable'])
        self.assertEqual([s['name'] for s in one], ['search-light-comfortable'])
        group = run.select(self.scenes, ['search'])
        self.assertGreater(len(group), 1)
        with self.assertRaises(ValueError):
            run.select(self.scenes, ['nope'])

    def test_load_rejects_unknown_variants_and_duplicates(self):
        for change in (lambda s: s['scenes'][0]['variants'].append(['sepia', 'compact', 1320]),
                       lambda s: s['scenes'][0]['variants'].append(list(s['scenes'][0]['variants'][0]))):
            spec = json.loads(json.dumps(self.spec))
            change(spec)
            with tempfile.TemporaryDirectory() as tmp, self.subTest():
                path = Path(tmp) / 'scenes.json'
                path.write_text(json.dumps(spec))
                with self.assertRaises(ValueError):
                    run.load_scenes(path)

    def test_pinned_fonts_are_hashed(self):
        environment = json.loads(run.ENVIRONMENT.read_text(encoding='utf-8'))
        self.assertTrue(environment['fonts'])
        for font in environment['fonts']:
            self.assertRegex(font['sha256'], r'^[0-9a-f]{64}$')
            self.assertTrue(font['path'].startswith('/usr/share/fonts/'))
            self.assertIn(font['package'], environment['packages'])


class BaselinesTest(unittest.TestCase):
    """The committed baselines are exactly the scenes, each recorded in the manifest."""

    def setUp(self):
        self.manifest = json.loads(run.MANIFEST.read_text(encoding='utf-8'))
        self.scenes = {s['name']: s for s in run.load_scenes()}

    def test_manifest_records_why_and_where(self):
        self.assertEqual(self.manifest['schema'], 'cm-visual-baselines/1')
        self.assertTrue(self.manifest['last_update_reason'].strip())
        self.assertTrue(self.manifest['environment']['packages'])

    def test_every_scene_has_its_baseline_and_nothing_else_is_kept(self):
        pngs = {p.stem for p in run.BASELINES.glob('*.png')}
        self.assertEqual(pngs, set(self.scenes))
        self.assertEqual(set(self.manifest['baselines']), set(self.scenes))
        others = {p.name for p in run.BASELINES.iterdir()} - {f'{n}.png' for n in pngs} - {'manifest.json'}
        self.assertEqual(others, set(), 'only Linux (Xvfb, lavapipe) baselines live here')

    def test_baselines_match_the_manifest_and_their_window(self):
        for name, scene in self.scenes.items():
            with self.subTest(scene=name):
                path = run.BASELINES / f'{name}.png'
                entry = self.manifest['baselines'][name]
                self.assertEqual(run.sha256(path), entry['sha256'], 'update baselines only with --update')
                data = path.read_bytes()
                width, height = struct.unpack('>II', data[16:24])
                self.assertEqual((width, height), (scene['width'], scene['height']))
                self.assertEqual((entry['width'], entry['height']), (width, height))
                # Written by imagediff: no ancillary chunks (no timestamps or text).
                self.assertEqual(chunk_kinds(data), [b'IHDR', b'IDAT', b'IEND'])


if __name__ == '__main__':
    unittest.main()
