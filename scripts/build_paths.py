# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Find the paths of the building machine in a built program (D801).

    uv run --no-project python scripts/build_paths.py FILE...
    uv run --no-project python scripts/build_paths.py --self-test

Such a path can name a person: /home/<name>, C:\\Users\\<name>. This looks
for the places people and CI build in, on any system, and for this
machine's own home, cargo home and checkout, as UTF-8 and as UTF-16. It
prints what it finds and exits 1. Standard library only.
"""

from __future__ import annotations

import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# A home on Linux, macOS and Windows; the checkout and the home of a GitHub
# runner, in a container (/__w, /github) and outside one (D:\a\<repository>).
# Microsoft builds the C runtime in D:\a\_work, which names nobody.
PLACES = re.compile(
    rb"/home/[\w.-]+/[\w.-]+"
    rb"|/Users/[\w.-]+/[\w.-]+"
    rb"|/root/\.[\w-]+/[\w.-]+"
    rb"|/__w/[\w.-]+"
    rb"|/github/(?:home|workspace)"
    rb"|[A-Za-z]:[\\/]+[Uu]sers[\\/]+[\w. -]+[\\/]+[\w.-]+"
    rb"|[A-Za-z]:[\\/]+a[\\/]+(?!_work)[\w.-]+[\\/]+[\w.-]+",
)
SHOWN = 12


def of_this_machine() -> list[bytes]:
    """This machine's own places, where they are not covered above."""
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    places = []
    for path in (Path.home(), cargo, ROOT):
        text = str(path)
        # `/` or `C:\` would be found everywhere.
        if len(path.parts) > 2:
            places += [text.encode(), text.replace("\\", "/").encode()]
    return places


def narrow(data: bytes) -> bytes:
    """The UTF-16 text in `data` as bytes, for text at even and at odd
    offsets; everything else becomes a zero."""
    out = bytearray()
    for start in (0, 1):
        low, high = data[start::2], data[start + 1 :: 2]
        length = min(len(low), len(high))
        as_ints = int.from_bytes(low[:length], "little")
        # 0xff where the high byte is zero.
        mask = int.from_bytes(high[:length].translate(ZERO_TO_FF), "little")
        out += (as_ints & mask).to_bytes(length, "little") + b"\0"
    return bytes(out)


ZERO_TO_FF = bytes([0xFF]) + bytes(255)


def in_bytes(data: bytes, own: list[bytes]) -> dict[str, tuple[int, str]]:
    """Each path found, with how often and the text around the first."""
    found: dict[str, tuple[int, str]] = {}
    for text in (data, narrow(data)):
        for hit in PLACES.finditer(text):
            shown = hit.group().decode("utf-8", errors="replace")
            count, around = found.get(shown, (0, ""))
            found[shown] = (count + 1, around or rest_of(text, hit.start()))
        for place in own:
            if count := text.count(place):
                shown = place.decode("utf-8", errors="replace")
                before, around = found.get(shown, (0, ""))
                found[shown] = (max(before, count), around or rest_of(text, text.index(place)))
    return found


def rest_of(text: bytes, start: int) -> str:
    """The printable text from `start` on, to say which source it names."""
    whole = re.match(rb"[\x20-\x7e]{1,160}", text[start : start + 160])
    return whole.group().decode() if whole else ""


def of_files(paths: list[Path]) -> list[str]:
    """One line for each path found in each file."""
    own = of_this_machine()
    lines = []
    for path in paths:
        found = in_bytes(path.read_bytes(), own)
        ranked = sorted(found.items(), key=lambda item: -item[1][0])
        lines += [f"{path.name}: {place} ({count} times), as in {around}" for place, (count, around) in ranked[:SHOWN]]
        if len(ranked) > SHOWN:
            lines.append(f"{path.name}: and {len(ranked) - SHOWN} more")
    return lines


def self_test() -> int:
    named = [
        "/home/someone/.cargo/registry/src/x.rs",
        "/Users/someone/code/x.rs",
        "C:\\Users\\Some One\\.cargo\\x.rs",
        "c:/users/someone/code/x.rs",
        "D:\\a\\repo\\repo\\x.rs",
        "/__w/repo/repo/x.rs",
        "/root/.cargo/x.rs",
        "/github/home/.cargo/x.rs",
    ]
    fine = [
        "/cargo/registry/src/x.rs",
        "/rustc/0123abc/library/core/src/x.rs",
        "/kyubi/crates/kyubi/src/main.rs",
        "D:\\a\\_work\\1\\s\\src\\vctools\\crt\\x.cpp",
        "/usr/share/fonts",
    ]
    failed = []
    for text in named:
        for data in (text.encode(), b"\1" + text.encode("utf-16-le"), text.encode("utf-16-le")):
            if not in_bytes(b"\0\2" + data + b"\0\0", []):
                failed.append(f"not found: {text}")
    for text in fine:
        for data in (text.encode(), text.encode("utf-16-le")):
            if in_bytes(b"\0\2" + data + b"\0\0", []):
                failed.append(f"found: {text}")
    if not in_bytes(b"\0/srv/me/x\0", [b"/srv/me"]):
        failed.append("not found: this machine's own place")
    for line in failed:
        print(f"build_paths: FAILED {line}")
    print("build_paths: self-test " + ("failed" if failed else "passed"))
    return 1 if failed else 0


def main() -> int:
    if sys.argv[1:] == ["--self-test"]:
        return self_test()
    if len(sys.argv) < 2:
        sys.exit("build_paths: name the files to look in")
    lines = of_files([Path(a) for a in sys.argv[1:]])
    for line in lines:
        print(line)
    if not lines:
        print("build_paths: no path of a building machine")
    return 1 if lines else 0


if __name__ == "__main__":
    sys.exit(main())
