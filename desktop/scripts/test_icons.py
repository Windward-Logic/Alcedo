"""The raster icon must keep the colours of the SVG it is rendered from."""

import struct
import unittest
import zlib
from pathlib import Path

ICON = Path(__file__).resolve().parents[1] / "src-tauri" / "icons" / "icon.png"
RGBA_BYTES = 4


def read_rgba_rows(path):
    """Decodes an 8-bit, non-interlaced RGBA PNG with the standard library."""
    data = path.read_bytes()
    offset, compressed = 8, b""
    while offset < len(data):
        length, kind = struct.unpack(">I4s", data[offset : offset + 8])
        body = data[offset + 8 : offset + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if (depth, colour, interlace) != (8, 6, 0):
                raise ValueError(f"{path}: expected an 8-bit non-interlaced RGBA PNG")
        elif kind == b"IDAT":
            compressed += body
        offset += length + 12
    return unfilter(zlib.decompress(compressed), width * RGBA_BYTES, height)


def unfilter(raw, stride, height):
    rows, previous = [], bytes(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind, row = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for i in range(stride):
            left = row[i - RGBA_BYTES] if i >= RGBA_BYTES else 0
            up = previous[i]
            corner = previous[i - RGBA_BYTES] if i >= RGBA_BYTES else 0
            row[i] = (row[i] + predictor(kind, left, up, corner)) & 0xFF
        rows.append(row)
        previous = row
    return rows


def predictor(kind, left, up, corner):
    if kind == 4:
        guess = left + up - corner
        return min((left, up, corner), key=lambda value: abs(guess - value))
    return (0, left, up, (left + up) // 2)[kind]


class IconColours(unittest.TestCase):
    def test_tile_keeps_its_gradient(self):
        rows = read_rgba_rows(ICON)
        size = len(rows)
        # Top left and bottom right of the tile, clear of the bird: blue fading to green.
        top_left = rows[size // 8][size // 8 * RGBA_BYTES :][:3]
        bottom_right = rows[size * 7 // 8][size * 7 // 8 * RGBA_BYTES :][:3]
        self.assertGreater(top_left[2], 150, "top left should be blue")
        self.assertGreater(bottom_right[1], 100, "bottom right should be green")


if __name__ == "__main__":
    unittest.main()
