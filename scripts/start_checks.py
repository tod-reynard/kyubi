# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Start the slow check of master that is due, if one is (D1179).

    start_checks.py [--after CHECK] [--dry-run]

No landing waits for the checks in CHECKS, and they would take the runners of
the next landing if each landing started them. So master-checks.yml runs this
after each landing, after each of them and at night, and it starts one at a
time: the one that waits longest, of those that

- did not start in the last four hours, and
- have something to check: master changed it since their last good run, or
  they last ran a week ago.

A check's last job asks for the next one, while its own run is not over yet:
--after names it. With --dry-run nothing is started.

It names the landings each would cover. What the checks then find is listed by
scripts/attention.py. Standard library, git and gh only.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from datetime import datetime, timedelta, timezone
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import attention  # noqa: E402
import origin_repo  # noqa: E402

# Everything but documentation, as master-checks.yml has it for a push.
CODE = (".", ":(exclude)docs", ":(exclude,glob)*.md", ":(exclude).agents", ":(exclude).claude")
# What decides the release feature set, as release-check.yml has it for a pull request.
RELEASE = tuple(f":(glob){path}" for path in (
    "Cargo.toml", "Cargo.lock", "crates/*/Cargo.toml", "crates/kyubi-automation/**",
    "crates/kyubi-automation-proto/**", "scripts/release-check.py", "scripts/release_build.py",
    "scripts/build_paths.py", "e2e/harness/automation-build.sh", ".github/workflows/release-check.yml"))
CHECKS = {"ci-windows.yml": CODE, "ci-e2e.yml": CODE, "codeql.yml": CODE, "release-check.yml": RELEASE}
APART = timedelta(hours=4)
# CodeQL itself learns, and a runner's image changes.
AT_LEAST = timedelta(days=7)
NEVER = datetime.min.replace(tzinfo=timezone.utc)


def git(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["git", *args], cwd=origin_repo.ROOT, capture_output=True, text=True, encoding="utf-8")


def since_good(env: dict[str, str], name: str, paths: tuple[str, ...]) -> tuple[bool, list[str]]:
    """Whether the checked-out commit differs in `paths` from the one of this
    check's last good run, and the landings since. Yes if in doubt."""
    try:
        good = attention.last_good(env, name, name)
    except attention.Unreadable as err:
        return True, [f"could not read the last good run: {err}"]
    if not good:
        return True, ["no good run is known"]
    if git("merge-base", "--is-ancestor", good, "HEAD").returncode != 0:
        return True, [f"the last good run, at {good[:9]}, is not behind this commit"]
    # Not `git diff`: this one never opens a file, so it fetches none.
    changed = git("diff-tree", "-r", "--quiet", good, "HEAD", "--", *paths).returncode != 0
    landings = git("log", "--reverse", "--format=%h %s", "--abbrev=9", f"{good}..HEAD").stdout.splitlines()
    return changed, attention.range_since(good, landings)


def choose(env: dict[str, str], now: datetime, after: str = "") -> str:
    """The check to start now, or "". Says why. `after` is ending."""
    started: dict[str, datetime] = {}
    for name in CHECKS:
        runs = attention.gh(env, "run", "list", "--workflow", name, "--branch", "master", "--limit", "20",
                            "--json", "status,conclusion,createdAt")
        if name != after and any(run["status"] != "completed" for run in runs):
            print(f"{name} is running; its last job asks for the next")
            return ""
        # A run that was cancelled checked nothing.
        started[name] = max((datetime.fromisoformat(run["createdAt"]) for run in runs
                             if run["conclusion"] != "cancelled"), default=NEVER)
    for name in sorted(CHECKS, key=lambda name: started[name]):
        ago = now - started[name]
        if ago < APART:
            print(f"{name} started {ago // timedelta(minutes=1)} minutes ago")
            continue
        changed, lines = since_good(env, name, CHECKS[name])
        if not changed and ago < AT_LEAST:
            print(f"{name} has nothing new to check")
            continue
        print("\n  ".join([f"{name} is due:", *lines]))
        return name
    return ""


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--after", choices=["", *CHECKS], default="", metavar="CHECK")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    env = origin_repo.environment()
    name = choose(env, datetime.now(timezone.utc), args.after)
    if name and not args.dry_run:
        return subprocess.run(["gh", "workflow", "run", name, "--ref", "master"], cwd=origin_repo.ROOT, env=env).returncode
    return 0


if __name__ == "__main__":
    sys.exit(main())
