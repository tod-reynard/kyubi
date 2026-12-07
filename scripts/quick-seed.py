# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Seed a new worktree's `target/quick` from the main checkout's (`just quick`).

    quick-seed.py <destination> <source>

Each git worktree builds into its own `target/quick` (scripts/quick-target.sh),
so a new worktree's first `just quick` would build every dependency again. When
the destination does not exist yet, this copies the source's units of the
registry crates into it, keeping their files' times, so cargo finds those
dependencies fresh and only kyubi's own crates are built.

It copies no unit of a workspace member, the crates of this worktree (both
workspaces, from `cargo metadata --no-deps`). One target directory does not
tell two worktrees' copies of a member apart, and a copied member unit newer
than this worktree's sources would be taken as fresh: its diagnostics and its
code would be the other worktree's (scripts/quick-target-test.sh shows both,
and that a seeded directory reports this worktree's own warning).

Only `<profile>/build/` is copied, without cargo's lock files, while it holds
cargo's locks on the source's profiles (as scripts/sweep.py takes them). If a
build holds one, or the source is missing or is the destination, nothing is
seeded and `just quick` builds from nothing. The copy goes to a sibling
directory first and is renamed into place, so an interrupted seed leaves no
half-filled destination. Standard library only; run as
`uv run --no-project python scripts/quick-seed.py`.
"""

from __future__ import annotations

import contextlib
import json
import shutil
import subprocess
import sys
import time
from pathlib import Path

# No __pycache__ beside the scripts in the worktree (REUSE would flag it).
sys.dont_write_bytecode = True

from sweep import LOCK_NAMES, human, profile_locks  # noqa: E402


def members() -> list[str]:
    """The package names of both workspaces' members, read in this worktree."""
    names: list[str] = []
    for manifest in (Path("Cargo.toml"), Path("tor") / "Cargo.toml"):
        if not manifest.is_file():
            continue
        out = subprocess.run(
            [
                "cargo",
                "metadata",
                "--no-deps",
                "--format-version",
                "1",
                "--manifest-path",
                str(manifest),
            ],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        for package in json.loads(out)["packages"]:
            names.append(package["name"])
    return names


def main() -> int:
    destination, source = Path(sys.argv[1]), Path(sys.argv[2])
    if destination.exists():
        return 0
    if not source.is_dir() or source.resolve() == destination.resolve():
        print(f"quick: no seed at {source}; building from nothing")
        return 0
    names = members()
    # A unit directory is named by the package, or by the crate (with `_`).
    skip = set(names) | {name.replace("-", "_") for name in names}
    if not names:
        print("quick: no workspace members found; not seeding")
        return 0
    started = time.monotonic()
    staging = destination.with_name(destination.name + ".seeding")
    shutil.rmtree(staging, ignore_errors=True)
    profiles = sorted(p for p in source.iterdir() if (p / "build").is_dir())
    copied = 0
    with contextlib.ExitStack() as stack:
        for profile in profiles:
            if not stack.enter_context(profile_locks(profile)):
                print(f"quick: a build holds {profile}'s lock; building from nothing")
                return 0
        for profile in profiles:
            for unit in sorted((profile / "build").iterdir()):
                if unit.name in skip or not unit.is_dir():
                    continue
                shutil.copytree(
                    unit,
                    staging / profile.name / "build" / unit.name,
                    copy_function=shutil.copy2,
                    ignore=shutil.ignore_patterns(*LOCK_NAMES),
                )
    for path in staging.rglob("*"):
        if path.is_file():
            copied += path.stat().st_size
    staging.mkdir(parents=True, exist_ok=True)
    staging.rename(destination)
    seconds = time.monotonic() - started
    print(
        f"quick: seeded {destination} from {source}: {human(copied)} in"
        f" {seconds:.0f} s, without the units of {len(names)} workspace"
        " members"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
