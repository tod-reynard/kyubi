# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Make the application icon's files from the brand marks.

Two marks, by size: the small nine-tails mark
(docs/design/brand/kyubi-icon-small.png, 1024 px, rendered from
kyubi-icon-small.svg) at 48 px and below, where the detailed fox does
not read, and the detailed icon (docs/design/brand/kyubi-icon.png,
1024 px) above (D129). It writes

    crates/kyubi/resources/kyubi.ico   the sizes Windows asks an application
                                       icon for (16 to 256 px); the exe's
                                       build script embeds it as icon
                                       resource 1, which gpui loads for the
                                       window and the taskbar
    packaging/linux/icons/<size>.png   the sizes of a Linux desktop's icon
                                       theme (D800)

Run it again when a mark changes:

    uv run --no-project --with pillow python scripts/make-icons.py
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "docs" / "design" / "brand"
LARGE = BRAND / "kyubi-icon.png"
SMALL = BRAND / "kyubi-icon-small.png"
WINDOWS = ROOT / "crates" / "kyubi" / "resources" / "kyubi.ico"
WINDOWS_SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
LINUX = ROOT / "packaging" / "linux" / "icons"
LINUX_SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
SMALL_UP_TO = 48


def main() -> None:
    large = Image.open(LARGE).convert("RGBA")
    small = Image.open(SMALL).convert("RGBA")

    def sized(size: int) -> Image.Image:
        # Box filtering is area coverage, as a rasteriser draws the vector.
        mark = small if size <= SMALL_UP_TO else large
        return mark.resize((size, size), Image.Resampling.BOX)

    images = [sized(s) for s in WINDOWS_SIZES]
    WINDOWS.parent.mkdir(parents=True, exist_ok=True)
    # Pillow writes each size from the appended image of that size.
    images[-1].save(
        WINDOWS,
        format="ICO",
        sizes=[(s, s) for s in WINDOWS_SIZES],
        append_images=images[:-1],
    )
    print(f"wrote {WINDOWS.relative_to(ROOT)}: {WINDOWS.stat().st_size} bytes, sizes {WINDOWS_SIZES}")
    LINUX.mkdir(parents=True, exist_ok=True)
    for size in LINUX_SIZES:
        sized(size).save(LINUX / f"{size}.png", optimize=True)
    print(f"wrote {LINUX.relative_to(ROOT)}: sizes {LINUX_SIZES}")


if __name__ == "__main__":
    main()
