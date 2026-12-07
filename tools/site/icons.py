#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""The icons browsers, phones and search results show for this site.

    python tools/site/icons.py           # write them into website/
    python tools/site/icons.py --check   # fail if any is out of date

Both come from the artwork VeilVoice's own assets/generate.py draws, so the
site never carries a second drawing of the mark that could drift from it:

- `favicon.ico` at the root of the site is a byte for byte copy of
  assets/icon.ico, which holds the mark at 16, 32, 48, 64, 128 and 256 pixels.
  Browsers ask for /favicon.ico even on pages that name no icon, and Google
  asks for an icon whose side is a multiple of 48 pixels.
- `assets/icon-192.png` is the 32 pixel mark scaled six times, each pixel
  becoming a six by six square, so the pixel art stays sharp. It is the large
  icon for search results, Android and the iPhone home screen.

tools/site/seo.py puts the links to both into every page. Standard library
only.
"""

import os
import struct
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))

MARK = os.path.join(ROOT, "assets", "icon-32.rgba")
MARK_SIDE = 32
ICO = os.path.join(ROOT, "assets", "icon.ico")

FAVICON = os.path.join(ROOT, "website", "favicon.ico")
LARGE = os.path.join(ROOT, "website", "assets", "icon-192.png")
SCALE = 6


def mark():
    """The 32 pixel mark as rows of RGBA bytes."""
    with open(MARK, "rb") as handle:
        raw = handle.read()
    stride = MARK_SIDE * 4
    if len(raw) != stride * MARK_SIDE:
        sys.exit("error: %s is not a %d pixel square of RGBA" % (MARK, MARK_SIDE))
    return [raw[y * stride:(y + 1) * stride] for y in range(MARK_SIDE)]


def scaled(rows, factor):
    """Each pixel becomes a factor by factor square: nearest neighbour, so the
    edges of the pixel art stay hard."""
    out = []
    for row in rows:
        wide = b"".join(row[x:x + 4] * factor for x in range(0, len(row), 4))
        out.extend([wide] * factor)
    return out


def pixels(rows):
    """The PNG scanlines, every row with filter type 0."""
    return b"".join(b"\0" + row for row in rows)


def png(rows):
    side = len(rows)

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(pixels(rows), 9)) + chunk(b"IEND", b""))


def scanlines(blob):
    """The decoded scanlines of a PNG this script wrote, for --check.

    Compared decoded rather than byte for byte because zlib's output may
    differ between Python builds while the picture is the same."""
    at, data = 8, b""
    while at < len(blob):
        length, = struct.unpack(">I", blob[at:at + 4])
        if blob[at + 4:at + 8] == b"IDAT":
            data += blob[at + 8:at + 8 + length]
        at += 12 + length
    return zlib.decompress(data)


def main():
    check = "--check" in sys.argv
    with open(ICO, "rb") as handle:
        ico = handle.read()
    large = scaled(mark(), SCALE)

    if check:
        problems = []
        try:
            with open(FAVICON, "rb") as handle:
                if handle.read() != ico:
                    problems.append("website/favicon.ico differs from assets/icon.ico")
        except OSError:
            problems.append("website/favicon.ico is missing")
        try:
            with open(LARGE, "rb") as handle:
                if scanlines(handle.read()) != pixels(large):
                    problems.append("website/assets/icon-192.png differs from the mark")
        except (OSError, zlib.error, struct.error):
            problems.append("website/assets/icon-192.png is missing or unreadable")
        if problems:
            print("\n".join("  " + line for line in problems))
            print("run tools/site/icons.py")
            return 1
        print("  favicon.ico and icon-192.png match the mark")
        return 0

    with open(FAVICON, "wb") as handle:
        handle.write(ico)
    os.makedirs(os.path.dirname(LARGE), exist_ok=True)
    with open(LARGE, "wb") as handle:
        handle.write(png(large))
    print("  wrote favicon.ico and assets/icon-192.png")
    return 0


if __name__ == "__main__":
    sys.exit(main())
