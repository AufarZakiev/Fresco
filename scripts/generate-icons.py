"""
Generate all Fresco icon files from the masters in src-tauri/icons/source/.

The app icon comes in three optical sizes of one design, because a single downscaled
image turns the thin facet lines into gray noise at 16–32 px:
  icon-s  up to 40 px: broad facets, thick network, no fine mesh
  icon-m  up to 200 px: simplified mesh
  icon-l  larger sizes: full detail
Each output size takes the master that covers it. Retina screens read the @2x entries
of the .icns, so a 16 pt slot on Retina gets the 32 px image drawn from icon-s.

The PNG masters are 1024x1024 renders of the SVGs next to them. After editing an SVG,
render it again to a 1024x1024 PNG with any SVG renderer (Inkscape, rsvg-convert, a browser).

Usage: python scripts/generate-icons.py
Output: src-tauri/icons/, public/, docs/
"""

import io
import struct
from pathlib import Path

import numpy as np
from PIL import Image

ROOT_DIR = Path(__file__).parent.parent
ICONS_DIR = ROOT_DIR / "src-tauri" / "icons"
SOURCE_DIR = ICONS_DIR / "source"
MASTER_SIZE = 1024

SMALL_MAX_PX = 40
MEDIUM_MAX_PX = 200

APP_ICON_SIZE = 512
# On Windows Tauri takes the first .ico entry as the default window icon, so 32 px goes
# first, as `tauri icon` writes it. Pillow always sorts the entries, hence the own writer.
ICO_SIZES = [32, 16, 24, 48, 64, 128, 256]
ICO_HEADER = struct.Struct("<HHH")
ICO_ENTRY = struct.Struct("<BBBBHHII")
ICO_TYPE_ICON = 1
ICO_BITS_PER_PIXEL = 32
ICO_MAX_DIMENSION = 256
BUNDLE_PNGS = {"32x32.png": 32, "64x64.png": 64, "128x128.png": 128, "128x128@2x.png": 256}
WINDOWS_SQUARE_SIZES = [30, 44, 71, 89, 107, 142, 150, 284, 310]
STORE_LOGO_SIZE = 50

TRAY_SIZE = 256
BLACK = (0, 0, 0)
WHITE = (255, 255, 255)

# macOS reads 16 and 32 px at 1x only from the legacy RGB + mask pairs, not from PNG
# entries, so those two sizes use is32/s8mk and il32/l8mk, as iconutil does.
ICNS_LEGACY_TYPES = {
    16: (b"is32", b"s8mk"),
    32: (b"il32", b"l8mk"),
}
# OSType → pixel size of a PNG entry. ic11–ic14 are the @2x images for 16, 32, 128 and 256 pt.
ICNS_PNG_TYPES = {
    b"ic11": 32,
    b"ic12": 64,
    b"ic07": 128,
    b"ic13": 256,
    b"ic08": 256,
    b"ic14": 512,
    b"ic09": 512,
    b"ic10": 1024,
}
ICNS_MAX_LITERAL_RUN = 128


def load_master(name: str) -> Image.Image:
    image = Image.open(SOURCE_DIR / name).convert("RGBA")
    if image.size != (MASTER_SIZE, MASTER_SIZE):
        raise ValueError(f"{name} must be {MASTER_SIZE}x{MASTER_SIZE}, got {image.size}")
    return image


def pick_master(masters: dict[str, Image.Image], size: int) -> Image.Image:
    if size <= SMALL_MAX_PX:
        return masters["small"]
    if size <= MEDIUM_MAX_PX:
        return masters["medium"]
    return masters["large"]


def render_icon(masters: dict[str, Image.Image], size: int) -> Image.Image:
    master = pick_master(masters, size)
    if size == master.width:
        return master.copy()
    return master.resize((size, size), Image.LANCZOS)


def ico_dimension(size: int) -> int:
    """An .ico entry stores 256 px as 0, because the field is one byte."""
    return 0 if size == ICO_MAX_DIMENSION else size


def build_ico(masters: dict[str, Image.Image]) -> bytes:
    """Build an .ico file with one PNG entry per size, in ICO_SIZES order."""
    images = [encode_png(render_icon(masters, size)) for size in ICO_SIZES]
    offset = ICO_HEADER.size + ICO_ENTRY.size * len(images)
    entries = []
    for size, image in zip(ICO_SIZES, images):
        dimension = ico_dimension(size)
        entries.append(ICO_ENTRY.pack(dimension, dimension, 0, 0, 0, ICO_BITS_PER_PIXEL, len(image), offset))
        offset += len(image)
    header = ICO_HEADER.pack(0, ICO_TYPE_ICON, len(images))
    return header + b"".join(entries) + b"".join(images)


def encode_png(image: Image.Image) -> bytes:
    buf = io.BytesIO()
    image.save(buf, format="PNG")
    return buf.getvalue()


def encode_icns_channel(channel: bytes) -> bytes:
    """ICNS run-length format written as literal runs only: a byte n-1, then n raw bytes."""
    encoded = bytearray()
    for start in range(0, len(channel), ICNS_MAX_LITERAL_RUN):
        run = channel[start : start + ICNS_MAX_LITERAL_RUN]
        encoded.append(len(run) - 1)
        encoded.extend(run)
    return bytes(encoded)


def icns_entry(ostype: bytes, data: bytes) -> bytes:
    return struct.pack(">4sI", ostype, 8 + len(data)) + data


def legacy_icns_entries(image: Image.Image, color_type: bytes, mask_type: bytes) -> list[bytes]:
    pixels = np.array(image)
    color = b"".join(encode_icns_channel(pixels[:, :, channel].tobytes()) for channel in range(3))
    mask = pixels[:, :, 3].tobytes()
    return [icns_entry(color_type, color), icns_entry(mask_type, mask)]


def build_icns(masters: dict[str, Image.Image]) -> bytes:
    entries = []
    for px_size, (color_type, mask_type) in ICNS_LEGACY_TYPES.items():
        entries.extend(legacy_icns_entries(render_icon(masters, px_size), color_type, mask_type))
    for ostype, px_size in ICNS_PNG_TYPES.items():
        entries.append(icns_entry(ostype, encode_png(render_icon(masters, px_size))))

    body = b"".join(entries)
    header = struct.pack(">4sI", b"icns", 8 + len(body))
    return header + body


def make_tray_icon(glyph: Image.Image, color: tuple[int, int, int]) -> Image.Image:
    """Paint the glyph one solid color, keeping its antialiased edges."""
    pixels = np.array(glyph.resize((TRAY_SIZE, TRAY_SIZE), Image.LANCZOS))
    pixels[:, :, :3] = color
    return Image.fromarray(pixels)


def save(image: Image.Image, path: Path) -> None:
    image.save(path)
    print(f"  {path.relative_to(ROOT_DIR)}")


def main():
    masters = {
        "small": load_master("icon-s.png"),
        "medium": load_master("icon-m.png"),
        "large": load_master("icon-l.png"),
    }
    tray_glyph = load_master("tray.png")
    print(f"Masters: {SOURCE_DIR.relative_to(ROOT_DIR)}")

    # The tile icon reads on light and dark backgrounds alike, so the dark-theme files
    # get the same image.
    app_icon = render_icon(masters, APP_ICON_SIZE)
    for path in (
        ICONS_DIR / "icon.png",
        ICONS_DIR / "icon-dark.png",
        ROOT_DIR / "public" / "icon.png",
        ROOT_DIR / "public" / "icon-dark.png",
        ROOT_DIR / "docs" / "icon.png",
    ):
        save(app_icon, path)

    (ICONS_DIR / "icon.ico").write_bytes(build_ico(masters))
    print("  src-tauri/icons/icon.ico")

    (ICONS_DIR / "icon.icns").write_bytes(build_icns(masters))
    print("  src-tauri/icons/icon.icns")

    for name, px in BUNDLE_PNGS.items():
        save(render_icon(masters, px), ICONS_DIR / name)

    for size in WINDOWS_SQUARE_SIZES:
        save(render_icon(masters, size), ICONS_DIR / f"Square{size}x{size}Logo.png")

    save(render_icon(masters, STORE_LOGO_SIZE), ICONS_DIR / "StoreLogo.png")

    # macOS uses tray-icon.png as a template image and tints it itself.
    save(make_tray_icon(tray_glyph, BLACK), ICONS_DIR / "tray-icon.png")
    save(make_tray_icon(tray_glyph, BLACK), ICONS_DIR / "tray-icon-light.png")
    save(make_tray_icon(tray_glyph, WHITE), ICONS_DIR / "tray-icon-dark.png")

    print("Done!")


if __name__ == "__main__":
    main()
