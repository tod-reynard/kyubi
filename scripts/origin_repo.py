# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""The GitHub repository of this clone's `origin`, as `owner/name` (D93).

In a fork's clone `gh` may take the repository the fork came from as its
default, so it would read and start the runs of someone else's repository.
Every script, and `just gh`, names origin's instead, through GH_REPO.

    uv run --no-project python scripts/origin_repo.py            print it
    uv run --no-project python scripts/origin_repo.py gh <args>  run gh on it

What gh would publish, such as the command that becomes a run's title, goes
through scripts/privacy_guard.py first (D1402).
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# https://github.com/owner/name(.git), git@github.com:owner/name.git and
# ssh://git@github.com/owner/name.git, on github.com or another host.
URL = re.compile(r"^(?:[a-z+]+://)?(?:[^@/]+@)?(?P<host>[^/:]+)(?::\d+)?[/:](?P<repo>[^/]+/[^/]+?)(?:\.git)?/?$")


def parse(url: str) -> str:
    """`owner/name`, or `host/owner/name` off github.com, as GH_REPO takes it."""
    m = URL.match(url.strip())
    if m is None:
        raise ValueError("origin's URL names no GitHub repository")
    host = m["host"].lower()
    return m["repo"] if host in ("github.com", "ssh.github.com") else f"{host}/{m['repo']}"


def environment() -> dict[str, str]:
    """This process's environment with GH_REPO set to origin's repository."""
    url = subprocess.run(
        ["git", "remote", "get-url", "origin"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout
    return {**os.environ, "GH_REPO": parse(url)}


def main() -> int:
    try:
        env = environment()
    except (ValueError, subprocess.CalledProcessError) as err:
        print(f"origin_repo: {err}", file=sys.stderr)
        return 2
    if len(sys.argv) > 1:
        if sys.argv[1] == "gh":
            guard = [sys.executable, "-B", str(ROOT / "scripts" / "privacy_guard.py"), *sys.argv[1:]]
            if subprocess.run(guard).returncode != 0:
                return 2
        return subprocess.run(sys.argv[1:], env=env).returncode
    print(env["GH_REPO"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
