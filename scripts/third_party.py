# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Write the licences of everything a package of kyubi holds (D800).

    uv run --no-project python scripts/third_party.py linux|windows OUT

The licences ask that their text and copyright lines travel with a copy of
the program. OUT gets, for the programs in PROGRAMS on that system:
each crate linked in with its licence expression, the licence and notice
files the crate ships, each text once, and the fonts and icons that
REUSE.toml says are not kyubi's own, with their licences from LICENSES/.
A crate that ships no licence file is listed with its expression, whose
texts stand at the end.

Needs cargo with both workspaces' crates fetched. Standard library only.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGETS = {"linux": "x86_64-unknown-linux-gnu", "windows": "x86_64-pc-windows-msvc"}
PROGRAMS = (("kyubi", ROOT), ("kyubi-decoder", ROOT), ("kyubi-tor", ROOT / "tor"))
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicen[cs]e|patents)", re.I)
RULE = "=" * 72

RUNTIME = """\
The AppImage runtime (https://github.com/AppImage/type2-runtime), MIT,
copyright (c) 2004-23 probonopd. It is linked with musl libc (MIT),
libfuse 3.15.0 (LGPL-2.1, below), squashfuse 0.5.2 (BSD-2-Clause),
libzstd (BSD-3-Clause), zlib (zlib) and mimalloc (MIT). Its sources, the
change it makes to libfuse, and the script that fetches the sources of the
libraries and links them are at that address, under the tag 20251108.
"""
# Debian and Ubuntu, where the AppImage is made, ship the text here.
LGPL = Path("/usr/share/common-licenses/LGPL-2.1")
NSIS = """\
The installer and the uninstaller hold the NSIS runtime
(https://nsis.sourceforge.io), copyright (C) 1999-2026 its contributors,
under the zlib/libpng licence; its LZMA module is under the Common Public
License version 1.0 with a special exception for installers.
"""


def cargo(where: Path, *args: str) -> str:
    done = subprocess.run(
        ["cargo", *args], cwd=where, capture_output=True, text=True, encoding="utf-8", check=False
    )
    if done.returncode != 0:
        sys.exit(f"third_party: cargo {args[0]} failed:\n{done.stderr}")
    return done.stdout


def linked(system: str) -> list[dict[str, str]]:
    """The crates linked into any program, kyubi's own left out."""
    found: dict[tuple[str, str], dict[str, str]] = {}
    for program, where in PROGRAMS:
        meta = json.loads(
            cargo(where, "metadata", "--locked", "--format-version", "1",
                  "--filter-platform", TARGETS[system])
        )
        members = set(meta["workspace_members"])
        known = {(p["name"], p["version"]): p for p in meta["packages"]}
        tree = cargo(where, "tree", "--locked", "-p", program, "-e", "normal", "--prefix", "none",
                     "--target", TARGETS[system], "--format", "{p}")
        for line in tree.splitlines():
            name, _, rest = line.partition(" v")
            key = (name, rest.split(" ", 1)[0])
            package = known.get(key)
            if package is None:
                sys.exit(f"third_party: cargo tree names {line!r}, which cargo metadata lacks")
            own = package["id"] in members and package["license"] == "GPL-3.0-or-later"
            if not own:
                found[key] = package
    return [found[key] for key in sorted(found)]


def texts_of(package: dict[str, str]) -> list[str]:
    where = Path(package["manifest_path"]).parent
    files = [p for p in sorted(where.iterdir()) if LICENCE_FILE.match(p.name)]
    texts = []
    for path in files:
        inside = sorted(path.iterdir()) if path.is_dir() else [path]
        texts += [p.read_text(encoding="utf-8", errors="replace").strip() for p in inside if p.is_file()]
    return [t for t in texts if t]


def bundled() -> list[tuple[str, str, str]]:
    """The files in the program that REUSE.toml says others wrote: their
    path, copyright and licence."""
    reuse = tomllib.loads((ROOT / "REUSE.toml").read_text(encoding="utf-8"))
    out = []
    for entry in reuse["annotations"]:
        paths = entry["path"] if isinstance(entry["path"], list) else [entry["path"]]
        if not any(p.startswith("crates/kyubi-ui/assets/") for p in paths):
            continue
        owner = entry["SPDX-FileCopyrightText"]
        licence = entry["SPDX-License-Identifier"]
        out.append((
            paths[0] + (f" and {len(paths) - 1} more" if len(paths) > 1 else ""),
            "; ".join(owner) if isinstance(owner, list) else owner,
            " AND ".join(licence) if isinstance(licence, list) else licence,
        ))
    return out


def write(system: str, out: Path) -> None:
    crates = linked(system)
    if len(crates) < 100:
        sys.exit(f"third_party: only {len(crates)} crates found, which cannot be all")
    lines = [
        "Kyubi is free software under the GNU General Public License, version 3",
        "or later (LICENSE.txt). It holds the work of others, listed here with",
        "their licences.",
        "",
        RULE,
        "Fonts and icons",
        RULE,
        "",
    ]
    for path, owner, licence in bundled():
        lines += [f"{path}", f"    {owner}", f"    {licence}", ""]
    lines += [RULE, "How this package is made", RULE, "", NSIS if system == "windows" else RUNTIME]
    lines += [RULE, f"The {len(crates)} Rust crates", RULE, ""]
    texts: dict[str, list[str]] = {}
    for package in crates:
        name = f"{package['name']} {package['version']}"
        own = texts_of(package)
        note = "" if own else " (ships no licence file)"
        lines.append(f"{name}: {package['license'] or 'see its licence file'}{note}")
        for text in own:
            texts.setdefault(text, []).append(name)
    if system == "linux":
        texts.setdefault(LGPL.read_text(encoding="utf-8").strip(), []).append("libfuse, in the AppImage runtime")
    lines += ["", "The Rust standard library: MIT OR Apache-2.0, The Rust Project Contributors", ""]
    for text, names in texts.items():
        lines += [RULE, "Of " + ", ".join(names), RULE, "", text, ""]
    for path in sorted((ROOT / "LICENSES").glob("*.txt")):
        if path.stem == "GPL-3.0-or-later":
            continue
        lines += [RULE, f"The text of {path.stem}", RULE, "", path.read_text(encoding="utf-8").strip(), ""]
    out.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    print(f"third_party: {len(crates)} crates, {len(texts)} texts, {out.stat().st_size} bytes")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in TARGETS:
        sys.exit("third_party: usage: third_party.py linux|windows OUT")
    write(sys.argv[1], Path(sys.argv[2]))
