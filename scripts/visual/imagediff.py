"""#110 (M6-20) PNG / PPM codec and the tolerance comparison of the visual regression check.

Standard library only (zlib), so CI needs no image package. PNGs are written as 8-bit RGB with
filter 0 and zlib level 9: the same pixels always give the same bytes (no timestamps or
text chunks), and the baselines stay small for flat UI screenshots.

A pixel *differs* when any channel differs by more than the channel tolerance. A comparison
passes when no more than the pixel budget of unmasked pixels differ. Masks are rectangles
(x, y, w, h in screen pixels) excluded from the count; each needs a reason.
"""
from dataclasses import dataclass
import struct
import zlib

PNG_SIGNATURE = b'\x89PNG\r\n\x1a\n'


@dataclass
class Image:
    width: int
    height: int
    rgb: bytes  # width * height * 3, rows top to bottom

    def row(self, y):
        stride = self.width * 3
        return self.rgb[y * stride:(y + 1) * stride]


def _chunk(kind, data):
    body = kind + data
    return struct.pack('>I', len(data)) + body + struct.pack('>I', zlib.crc32(body) & 0xffffffff)


def encode_png(image):
    stride = image.width * 3
    raw = bytearray()
    for y in range(image.height):
        raw.append(0)
        raw += image.rgb[y * stride:(y + 1) * stride]
    header = struct.pack('>IIBBBBB', image.width, image.height, 8, 2, 0, 0, 0)
    return (PNG_SIGNATURE + _chunk(b'IHDR', header) + _chunk(b'IDAT', zlib.compress(bytes(raw), 9))
            + _chunk(b'IEND', b''))


def write_png(path, image):
    with open(path, 'wb') as fh:
        fh.write(encode_png(image))


def _paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def decode_png(data):
    """8-bit RGB or RGBA, non-interlaced (any filter); alpha is dropped."""
    if not data.startswith(PNG_SIGNATURE):
        raise ValueError('not a PNG file')
    pos, idat, header = 8, bytearray(), None
    while pos < len(data):
        (length,) = struct.unpack('>I', data[pos:pos + 4])
        kind = data[pos + 4:pos + 8]
        body = data[pos + 8:pos + 8 + length]
        if zlib.crc32(kind + body) & 0xffffffff != struct.unpack('>I', data[pos + 8 + length:pos + 12 + length])[0]:
            raise ValueError(f'bad CRC in {kind!r} chunk')
        pos += 12 + length
        if kind == b'IHDR':
            header = struct.unpack('>IIBBBBB', body)
        elif kind == b'IDAT':
            idat += body
        elif kind == b'IEND':
            break
    if header is None:
        raise ValueError('PNG without IHDR')
    width, height, depth, colour, _, _, interlace = header
    if depth != 8 or colour not in (2, 6) or interlace:
        raise ValueError('only 8-bit non-interlaced RGB/RGBA PNGs are supported')
    channels = 3 if colour == 2 else 4
    stride = width * channels
    raw = zlib.decompress(bytes(idat))
    if len(raw) != height * (stride + 1):
        raise ValueError('PNG data has the wrong size')
    out = bytearray()
    previous = bytearray(stride)
    for y in range(height):
        kind = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        if kind == 1:
            for i in range(channels, stride):
                line[i] = (line[i] + line[i - channels]) & 0xff
        elif kind == 2:
            for i in range(stride):
                line[i] = (line[i] + previous[i]) & 0xff
        elif kind == 3:
            for i in range(stride):
                left = line[i - channels] if i >= channels else 0
                line[i] = (line[i] + ((left + previous[i]) >> 1)) & 0xff
        elif kind == 4:
            for i in range(stride):
                left = line[i - channels] if i >= channels else 0
                upper_left = previous[i - channels] if i >= channels else 0
                line[i] = (line[i] + _paeth(left, previous[i], upper_left)) & 0xff
        elif kind != 0:
            raise ValueError(f'unknown PNG filter {kind}')
        previous = line
        if channels == 4:
            line = line.copy()  # `previous` keeps the alpha bytes the next row's filter uses
            del line[3::4]
        out += line
    return Image(width, height, bytes(out))


def read_png(path):
    with open(path, 'rb') as fh:
        return decode_png(fh.read())


def decode_ppm(data):
    """Binary PPM (P6, maxval 255), as ImageMagick `import` writes it."""
    fields, pos = [], 0
    while len(fields) < 4:
        while data[pos:pos + 1].isspace():
            pos += 1
        if data[pos:pos + 1] == b'#':
            pos = data.index(b'\n', pos) + 1
            continue
        start = pos
        while not data[pos:pos + 1].isspace():
            pos += 1
        fields.append(data[start:pos])
    if fields[0] != b'P6' or int(fields[3]) != 255:
        raise ValueError('only binary 8-bit PPM (P6) is supported')
    width, height = int(fields[1]), int(fields[2])
    pixels = data[pos + 1:pos + 1 + width * height * 3]
    if len(pixels) != width * height * 3:
        raise ValueError('PPM data is truncated')
    return Image(width, height, bytes(pixels))


def masked_rows(masks, width, height):
    """For each row, the (start, end) column spans the masks exclude."""
    rows = [[] for _ in range(height)]
    for m in masks:
        x0, y0 = max(0, m['x']), max(0, m['y'])
        x1, y1 = min(width, m['x'] + m['w']), min(height, m['y'] + m['h'])
        for y in range(y0, y1):
            rows[y].append((x0, x1))
    return rows


def validate_masks(masks, width, height, max_share):
    """Masks must have a reason, lie inside the screen and together cover at most `max_share`
    of it (a mask is for a truly dynamic region, never for hiding a screen)."""
    area = 0
    for m in masks:
        if not str(m.get('reason', '')).strip():
            raise ValueError(f'mask without a reason: {m}')
        if m['w'] <= 0 or m['h'] <= 0 or m['x'] < 0 or m['y'] < 0 or m['x'] + m['w'] > width or m['y'] + m['h'] > height:
            raise ValueError(f'mask outside the {width}x{height} screen: {m}')
        area += m['w'] * m['h']
    if area > max_share * width * height:
        raise ValueError(f'masks cover {area} px, more than {max_share:.1%} of the screen')


def compare(expected, actual, channel_tolerance, pixel_budget, masks=()):
    """Result dict: `passed`, `differing` (unmasked pixels over the tolerance), `max_delta`
    (largest channel difference anywhere unmasked) and `bbox` of the differing pixels."""
    if (expected.width, expected.height) != (actual.width, actual.height):
        return dict(passed=False, reason='size', differing=None, max_delta=None, bbox=None,
                    expected_size=[expected.width, expected.height], actual_size=[actual.width, actual.height])
    width, height = expected.width, expected.height
    spans = masked_rows(masks, width, height)
    differing, max_delta, bbox = 0, 0, None
    for y in range(height):
        a, b = expected.row(y), actual.row(y)
        if a == b:
            continue
        for x in range(width):
            i = 3 * x
            if a[i:i + 3] == b[i:i + 3] or any(x0 <= x < x1 for x0, x1 in spans[y]):
                continue
            delta = max(abs(a[i] - b[i]), abs(a[i + 1] - b[i + 1]), abs(a[i + 2] - b[i + 2]))
            max_delta = max(max_delta, delta)
            if delta > channel_tolerance:
                differing += 1
                if bbox is None:
                    bbox = [x, y, x, y]
                else:
                    bbox = [min(bbox[0], x), min(bbox[1], y), max(bbox[2], x), max(bbox[3], y)]
    return dict(passed=differing <= pixel_budget, reason=None if differing <= pixel_budget else 'pixels',
                differing=differing, max_delta=max_delta, bbox=bbox)


def diff_image(expected, actual, channel_tolerance, masks=()):
    """The expected screen faded to light grey, differing pixels in red, masks in blue."""
    width, height = expected.width, expected.height
    spans = masked_rows(masks, width, height)
    out = bytearray(width * height * 3)
    for y in range(height):
        a, b = expected.row(y), actual.row(y)
        for x in range(width):
            i = 3 * x
            o = (y * width + x) * 3
            if any(x0 <= x < x1 for x0, x1 in spans[y]):
                out[o:o + 3] = b'\x60\x90\xff'
                continue
            delta = max(abs(a[i] - b[i]), abs(a[i + 1] - b[i + 1]), abs(a[i + 2] - b[i + 2]))
            if delta > channel_tolerance:
                out[o:o + 3] = b'\xff\x00\x00'
            else:
                grey = 200 + ((a[i] * 3 + a[i + 1] * 6 + a[i + 2]) // 10) * 55 // 255
                out[o:o + 3] = bytes((grey, grey, grey))
    return Image(width, height, bytes(out))
