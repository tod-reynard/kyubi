# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Make the Windows icon that is embedded in kyubi.exe from the brand marks.

Writes crates/kyubi/resources/kyubi.ico with the sizes Windows asks an
application icon for (16 to 256 px): the small nine-tails mark
(docs/design/brand/kyubi-icon-small.png, 1024 px, rendered from
kyubi-icon-small.svg) at 48 px and below, where the detailed fox does
not read, and the detailed icon (docs/design/brand/kyubi-icon.png,
1024 px) above (D129). The exe's build script embeds it as icon
resource 1, which gpui loads for the window and the taskbar.

Run it again when the mark changes:

    uv run --no-project --with pillow python scripts/make-windows-icon.py
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "docs" / "design" / "brand"
LARGE = BRAND / "kyubi-icon.png"
SMALL = BRAND / "kyubi-icon-small.png"
TARGET = ROOT / "crates" / "kyubi" / "resources" / "kyubi.ico"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
SMALL_UP_TO = 48


def main() -> None:
    large = Image.open(LARGE).convert("RGBA")
    small = Image.open(SMALL).convert("RGBA")
    # Box filtering is area coverage, as a rasteriser draws the vector.
    images = [
        (small if s <= SMALL_UP_TO else large).resize((s, s), Image.Resampling.BOX)
        for s in SIZES
    ]
    TARGET.parent.mkdir(parents=True, exist_ok=True)
    # Pillow writes each size from the appended image of that size.
    images[-1].save(
        TARGET,
        format="ICO",
        sizes=[(s, s) for s in SIZES],
        append_images=images[:-1],
    )
    print(f"wrote {TARGET.relative_to(ROOT)}: {TARGET.stat().st_size} bytes, sizes {SIZES}")


if __name__ == "__main__":
    main()
