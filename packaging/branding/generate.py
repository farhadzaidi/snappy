#!/usr/bin/env python3
"""Draws the installers' artwork in the download page's style: its dark or light background,
a faint zone grid, the mint accent, and Snappy's icon from assets/icon/snappy.svg.

    python3 packaging/branding/generate.py

Run it after changing this file or the icon, and commit what it writes, so builds need none
of its tools. Needs Python 3 and rsvg-convert (librsvg).

The Windows bitmaps are written anywhere. The macOS images need a Mac: macOS's tiffutil joins
the 1x and 2x pictures into one TIFF, marked sRGB, the way Finder and Installer pick between
them by screen, and nothing that ships with Linux writes that file the same way. Elsewhere this
writes the Windows bitmaps and stops, saying so.

    packaging/macos/dmg/background.tiff             the disk image's window, 640 x 360 points
    packaging/macos/installer/resources/background.tiff, background-dark.tiff
                                                    the installer package's sidebar
    packaging/windows/msi-banner.bmp                WiX's top banner, 493 x 58
    packaging/windows/msi-dialog.bmp                WiX's welcome and finish pages, 493 x 312
    packaging/windows/setup-welcome.bmp             NSIS's welcome and finish pages, 164 x 314
    packaging/windows/setup-header.bmp              NSIS's page header, 150 x 57

The macOS images hold a 1x and a 2x picture each; the Windows ones are 24-bit bitmaps.
"""

import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ICON = ROOT / "assets" / "icon" / "snappy.svg"

# The download page's colors (site/index.html), dark and light.
BACKGROUND = "#0e1115"
LIGHT_BACKGROUND = "#f3f5f6"
MINT = "#7ae8c2"
# The mint the light page writes text in.
DEEP_MINT = "#0b7656"
INK = "#0e1115"
WHITE = "#ffffff"

# The disk image's window in points, and the centres of the app and the Applications link in
# it, which the release workflow's dmg field repeats.
DMG_WINDOW = (640, 360)
DMG_APP = (170, 165)
DMG_APPLICATIONS = (470, 165)


def grid(width, height, spacing, color, opacity, fade):
    """A zone grid over the whole picture, fading out from `fade`: (cx, cy, r) in fractions."""
    cx, cy, r = fade
    return f"""
  <defs>
    <pattern id="grid" width="{spacing}" height="{spacing}" patternUnits="userSpaceOnUse">
      <path d="M {spacing} 0.5 H 0.5 V {spacing}" fill="none" stroke="{color}"
            stroke-opacity="{opacity}" stroke-width="1"/>
    </pattern>
    <radialGradient id="fade" cx="{cx}" cy="{cy}" r="{r}">
      <stop offset="0.25" stop-color="#ffffff"/>
      <stop offset="1" stop-color="#ffffff" stop-opacity="0"/>
    </radialGradient>
    <mask id="fade-mask"><rect width="{width}" height="{height}" fill="url(#fade)"/></mask>
  </defs>
  <rect width="{width}" height="{height}" fill="url(#grid)" mask="url(#fade-mask)"/>"""


def glow(width, height, cx, cy, r, opacity):
    """A soft mint light, as behind the page's hero."""
    return f"""
  <defs>
    <radialGradient id="glow" cx="{cx}" cy="{cy}" r="{r}">
      <stop offset="0" stop-color="{MINT}" stop-opacity="{opacity}"/>
      <stop offset="1" stop-color="{MINT}" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect width="{width}" height="{height}" fill="url(#glow)"/>"""


def icon(cx, cy, size):
    # The icon's artwork fills 824 of its 1024 units, so it's drawn larger to look `size` wide.
    full = size * 1024 / 824
    x, y = cx - full / 2, cy - full / 2
    return f'\n  <image href="snappy.svg" x="{x}" y="{y}" width="{full}" height="{full}"/>'


def svg(width, height, body):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}">{body}\n</svg>\n'
    )


def dmg_background():
    """An arrow from the app to the Applications link. It's the light page's look: Finder
    writes the names under the icons in black on a picture, in dark mode too."""
    w, h = DMG_WINDOW
    # From past the app's 128-point icon to short of the link's.
    start, end, y = DMG_APP[0] + 100, DMG_APPLICATIONS[0] - 100, DMG_APP[1]
    arrow = f"M {start} {y} H {end - 2} M {end - 14} {y - 13} L {end} {y} L {end - 14} {y + 13}"
    return svg(
        w,
        h,
        f'\n  <rect width="{w}" height="{h}" fill="{LIGHT_BACKGROUND}"/>'
        + glow(w, h, 0.5, y / h, 0.42, 0.22)
        + grid(w, h, 40, INK, 0.06, (0.5, y / h, 0.65))
        + f"""
  <defs>
    <linearGradient id="arrow" gradientUnits="userSpaceOnUse" x1="{start}" y1="0" x2="{end}" y2="0">
      <stop offset="0" stop-color="{MINT}"/>
      <stop offset="1" stop-color="{DEEP_MINT}"/>
    </linearGradient>
  </defs>
  <path d="{arrow}" fill="none" stroke="url(#arrow)" stroke-width="4" stroke-linecap="round"
        stroke-linejoin="round"/>""",
    )


def pkg_background(dark):
    """Drawn into the lower left of Installer's window, under its list of steps, and
    otherwise clear so the window's own color shows."""
    w, h = 180, 220
    line = WHITE if dark else INK
    return svg(
        w,
        h,
        grid(w, h, 20, line, 0.09 if dark else 0.07, (0.5, 0.52, 0.42))
        + glow(w, h, 0.5, 0.52, 0.32, 0.22 if dark else 0.30)
        + icon(90, 114, 72),
    )


def side_panel(w, h, cx, cy, size):
    """The dark panel, with the icon, that Windows installers show beside their first and
    last pages."""
    return (
        f'\n  <rect width="{w}" height="{h}" fill="{BACKGROUND}"/>'
        + glow(w, h, cx / w, cy / h, 0.55, 0.16)
        + grid(w, h, 20, WHITE, 0.06, (cx / w, cy / h, 0.75))
        + icon(cx, cy, size)
    )


def msi_dialog():
    # WiX stretches it over the page above the buttons; its text starts 180 pixels in.
    w, h = 493, 312
    return svg(w, h, f'\n  <rect width="{w}" height="{h}" fill="{WHITE}"/>' + side_panel(164, h, 82, 132, 84))


def setup_welcome():
    return svg(164, 314, side_panel(164, 314, 82, 134, 84))


def header(w, h, size):
    """White, as the header text is black, with the icon at the right end."""
    cx = w - 8 - size / 2
    return svg(
        w,
        h,
        f'\n  <rect width="{w}" height="{h}" fill="{WHITE}"/>'
        + grid(w, h, 12, INK, 0.07, (cx / w, 0.5, 0.4))
        + icon(cx, h / 2, size),
    )


def render(svg_text, width, height, out, work):
    source = work / "image.svg"
    source.write_text(svg_text)
    subprocess.run(
        ["rsvg-convert", "--width", str(width), "--height", str(height), "--output", str(out), str(source)],
        check=True,
    )


def retina_tiff(svg_text, width, height, out, work):
    """A TIFF holding the picture at 1x and 2x, which macOS picks between by the screen."""
    one, two = work / "1x.png", work / "2x.png"
    render(svg_text, width, height, one, work)
    render(svg_text, width * 2, height * 2, two, work)
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["tiffutil", "-cathidpicheck", str(one), str(two), "-out", str(out)], check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def read_png(path):
    """The width, height, and rows of RGB(A) pixels of an 8-bit, non-interlaced PNG."""
    data = path.read_bytes()
    pos, idat = 8, b""
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        chunk = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
        elif kind == b"IDAT":
            idat += chunk
        pos += 12 + length
    if depth != 8 or color not in (2, 6) or interlace:
        sys.exit(f"{path}: expected an 8-bit RGB or RGBA PNG")
    channels = 3 if color == 2 else 4
    stride = width * channels
    raw = zlib.decompress(idat)
    rows, previous = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind, row = raw[start], bytearray(raw[start + 1:start + 1 + stride])
        for i in range(stride):
            left = row[i - channels] if i >= channels else 0
            up = previous[i]
            corner = previous[i - channels] if i >= channels else 0
            if kind == 1:
                row[i] = (row[i] + left) & 0xFF
            elif kind == 2:
                row[i] = (row[i] + up) & 0xFF
            elif kind == 3:
                row[i] = (row[i] + (left + up) // 2) & 0xFF
            elif kind == 4:
                p = left + up - corner
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - corner)
                row[i] = (row[i] + (left if pa <= pb and pa <= pc else up if pb <= pc else corner)) & 0xFF
        rows.append(row)
        previous = row
    return width, height, channels, rows


def bitmap(svg_text, width, height, out, work):
    """A 24-bit, bottom-up BMP, the kind every Windows installer reads."""
    png = work / "image.png"
    render(svg_text, width, height, png, work)
    w, h, channels, rows = read_png(png)
    padding = b"\0" * ((4 - w * 3 % 4) % 4)
    pixels = bytearray()
    for row in reversed(rows):
        for x in range(w):
            r, g, b = row[x * channels:x * channels + 3]
            pixels += bytes((b, g, r))
        pixels += padding
    header = struct.pack("<2sIHHI", b"BM", 54 + len(pixels), 0, 0, 54)
    info = struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(pixels), 2835, 2835, 0, 0)
    out.write_bytes(header + info + pixels)


def main():
    if not shutil.which("rsvg-convert"):
        sys.exit("generate.py needs rsvg-convert, from librsvg: brew install librsvg on a Mac, "
                 "or librsvg's tools from the package manager on Linux.")
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        # librsvg only loads images from beside the SVG.
        shutil.copy(ICON, work / "snappy.svg")
        macos, windows = ROOT / "packaging" / "macos", ROOT / "packaging" / "windows"
        bitmap(header(493, 58, 34), 493, 58, windows / "msi-banner.bmp", work)
        bitmap(msi_dialog(), 493, 312, windows / "msi-dialog.bmp", work)
        bitmap(setup_welcome(), 164, 314, windows / "setup-welcome.bmp", work)
        bitmap(header(150, 57, 36), 150, 57, windows / "setup-header.bmp", work)
        if not shutil.which("tiffutil"):
            sys.exit("Wrote the Windows artwork under packaging/windows. The macOS images need "
                     "macOS's tiffutil, so run this on a Mac to write them.")
        retina_tiff(dmg_background(), *DMG_WINDOW, macos / "dmg" / "background.tiff", work)
        resources = macos / "installer" / "resources"
        retina_tiff(pkg_background(dark=False), 180, 220, resources / "background.tiff", work)
        retina_tiff(pkg_background(dark=True), 180, 220, resources / "background-dark.tiff", work)
    print("Wrote the installers' artwork under packaging/macos and packaging/windows")


if __name__ == "__main__":
    main()
