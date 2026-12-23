# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Run try.sh in a new container of each distribution (D800).

    python3 packaging/linux/try.py OLD.AppImage NEW.AppImage IMAGE...

Needs docker. Standard library only.
"""

from __future__ import annotations

import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
AT_ONCE = 4
LIMIT = 900


def attempt(image: str, old: Path, new: Path) -> tuple[bool, str]:
    command = [
        "docker", "run", "--rm", "--init",
        "-v", f"{HERE / 'try.sh'}:/try/try.sh:ro",
        "-v", f"{old}:/try/old.AppImage:ro",
        "-v", f"{new}:/try/new.AppImage:ro",
        image, "sh", "/try/try.sh", "/try/old.AppImage", "/try/new.AppImage",
    ]
    try:
        done = subprocess.run(
            command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=LIMIT, check=False
        )
    except subprocess.TimeoutExpired as e:
        said = e.stdout.decode(errors="replace") if isinstance(e.stdout, bytes) else (e.stdout or "")
        return False, f"{said}\nno end after {LIMIT} seconds"
    return done.returncode == 0 and "try: passed" in done.stdout, done.stdout


def main() -> int:
    if len(sys.argv) < 4:
        sys.exit("try: usage: try.py OLD.AppImage NEW.AppImage IMAGE...")
    old, new = (Path(a).resolve() for a in sys.argv[1:3])
    images = sys.argv[3:]
    failed = []
    with ThreadPoolExecutor(AT_ONCE) as pool:
        for image, (passed, said) in zip(images, pool.map(lambda i: attempt(i, old, new), images), strict=True):
            print(f"== {image}: {'passed' if passed else 'FAILED'}\n{said}", flush=True)
            if not passed:
                failed.append(image)
    if failed:
        print(f"try: failed on {', '.join(failed)}")
        return 1
    print(f"try: passed on all {len(images)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
