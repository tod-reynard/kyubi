# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check the vendored copies of crates.io crates for advisories (`just deny`).

    patched-advisories.py

`cargo deny check advisories` skips a crate without a source, and a crate that
`[patch.crates-io]` takes from a directory of this repository has none in the
lockfile. So an advisory on such a crate would go unnoticed. This asks osv.dev,
which carries the RustSec database, about each of them by its name and version
and fails when it knows one that is not in IGNORE. It sends nothing else. When
osv.dev does not answer it says so and passes, so that an outage there stops no
landing: the check runs again with the next run and each day.

Standard library only; run as
`uv run --no-project python scripts/patched-advisories.py`.
"""

from __future__ import annotations

import json
import sys
import time
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFESTS = (ROOT / "Cargo.toml", ROOT / "tor" / "Cargo.toml")
OSV = "https://api.osv.dev/v1/query"
TRIES = 3

# An advisory that does not apply to a copy or is repaired in it: its ID, and
# the reason, with the date.
IGNORE: dict[str, str] = {}


def patched() -> dict[str, str]:
    """The name and version of each crate patched by a directory."""
    found: dict[str, str] = {}
    for manifest in MANIFESTS:
        patches = tomllib.loads(manifest.read_text(encoding="utf-8")).get("patch", {}).get("crates-io", {})
        for patch in patches.values():
            if "path" in patch:
                copy = tomllib.loads((manifest.parent / patch["path"] / "Cargo.toml").read_text(encoding="utf-8"))
                found[copy["package"]["name"]] = copy["package"]["version"]
    return found


def advisories(name: str, version: str) -> list[dict] | None:
    """What osv.dev knows of one version of a crate; nothing when it does not
    answer."""
    body = json.dumps({"package": {"name": name, "ecosystem": "crates.io"}, "version": version}).encode()
    request = urllib.request.Request(OSV, data=body, headers={"Content-Type": "application/json"})
    for left in reversed(range(TRIES)):
        try:
            with urllib.request.urlopen(request, timeout=20) as answer:
                return json.load(answer).get("vulns", [])
        except OSError:
            if left:
                time.sleep(5)
    return None


def main() -> int:
    copies = patched()
    if not copies:
        print("advisories: no vendored crate found; look at [patch.crates-io]", file=sys.stderr)
        return 1
    failed = False
    clean = []
    for name, version in sorted(copies.items()):
        known = advisories(name, version)
        if known is None:
            print(f"advisories: osv.dev does not answer; {name} {version} was not checked", file=sys.stderr)
            continue
        clean.append(name)
        for advisory in known:
            if advisory["id"] not in IGNORE:
                failed = True
                print(f"advisories: {name} {version}: {advisory['id']}: {advisory.get('summary', '')}", file=sys.stderr)
    if clean and not failed:
        print(f"advisories: none for the vendored {', '.join(clean)}")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
