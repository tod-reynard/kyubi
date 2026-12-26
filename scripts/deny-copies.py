# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Ask for the advisories of the crates kyubi keeps copies of (D1095).

    uv run --no-project python scripts/deny-copies.py   (part of `just deny`)
    ... scripts/deny-copies.py matrix-sdk-base@0.14.0   (another version)

cargo-deny looks up a crate from crates.io only, so one that
`[patch.crates-io]` takes from a folder of ours has no advisories for it.
For each such crate this writes a throwaway package that needs the published
version of the copy, runs cargo-deny on that with our deny.toml, and fails
when an advisory names the crate. What it says of the crate's own dependencies
is left out: those are in our lockfile, where `cargo deny check` sees them.

Needs cargo, cargo-deny and the network. Standard library only.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def copies() -> list[tuple[str, str]]:
    """The crates both workspaces take from a folder, with the versions."""
    found = set()
    for top in (ROOT, ROOT / "tor"):
        manifest = tomllib.loads((top / "Cargo.toml").read_text(encoding="utf-8"))
        for name, patch in manifest.get("patch", {}).get("crates-io", {}).items():
            if "path" in patch:
                copy = tomllib.loads((top / patch["path"] / "Cargo.toml").read_text(encoding="utf-8"))
                found.add((name, copy["package"]["version"]))
    return sorted(found)


def advisories(name: str, version: str) -> list[str]:
    """What cargo-deny says of the published crate itself."""
    with tempfile.TemporaryDirectory() as held:
        probe = Path(held)
        (probe / "src").mkdir()
        (probe / "src" / "lib.rs").write_text("", encoding="utf-8")
        (probe / "Cargo.toml").write_text(
            '[package]\nname = "probe"\nversion = "0.0.0"\nedition = "2024"\n'
            f'publish = false\n[dependencies]\n{name} = "={version}"\n',
            encoding="utf-8",
        )
        shutil.copy(ROOT / "deny.toml", probe)
        subprocess.run(["cargo", "generate-lockfile", "--quiet"], cwd=probe, check=True)
        run = subprocess.run(
            ["cargo", "deny", "--format", "json", "--log-level", "error", "check", "advisories"],
            cwd=probe,
            capture_output=True,
            text=True,
            encoding="utf-8",
        )
    said = [json.loads(line) for line in run.stderr.splitlines() if line.startswith("{")]
    diagnostics = [line["fields"] for line in said if line.get("type") == "diagnostic"]
    if not any(line.get("type") == "summary" for line in said):
        sys.exit(f"deny-copies: cargo-deny gave no result for {name}:\n{run.stderr}")
    return [
        f"{(line.get('advisory') or {}).get('id', line.get('code'))}: {line['message']}"
        for line in diagnostics
        if any(graph["Krate"]["name"] == name for graph in line.get("graphs", []))
    ]


def main() -> None:
    asked = [tuple(arg.split("@", 1)) for arg in sys.argv[1:]] or copies()
    found = False
    for name, version in asked:
        for line in advisories(name, version):
            found = True
            print(f"deny-copies: {name} {version}: {line}", file=sys.stderr)
    if found:
        sys.exit("deny-copies: take a fixed version into the copy (its KYUBI.md or README says how)")
    print("deny-copies: no advisory names " + ", ".join(f"{n} {v}" for n, v in asked))


if __name__ == "__main__":
    main()
