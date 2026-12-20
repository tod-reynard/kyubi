# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Make the Windows icon that is embedded in kyubi.exe from the brand mark.

Reads docs/design/brand/kyubi-icon.png (1024 px) and writes
crates/kyubi/resources/kyubi.ico with the sizes Windows asks an
application icon for (16 to 256 px). The exe's build script embeds it as
icon resource 1, which gpui loads for the window and the taskbar.

Run it again when the mark changes:

    uv run --no-project --with pillow python scripts/make-windows-icon.py
"""

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "docs" / "design" / "brand" / "kyubi-icon.png"
TARGET = ROOT / "crates" / "kyubi" / "resources" / "kyubi.ico"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def main() -> None:
    mark = Image.open(SOURCE).convert("RGBA")
    TARGET.parent.mkdir(parents=True, exist_ok=True)
    mark.save(TARGET, format="ICO", sizes=[(s, s) for s in SIZES])
    print(f"wrote {TARGET.relative_to(ROOT)}: {TARGET.stat().st_size} bytes, sizes {SIZES}")


if __name__ == "__main__":
    main()
