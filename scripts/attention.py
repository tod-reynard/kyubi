# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""List what GitHub has found wrong with master that no landing waits for
(D93; `just attention`, and the end of `just land`).

- each workflow whose newest verdict on master is a failure: the nightly
  macOS, fuzz and accessibility runs, CodeQL, the app build, CI itself. A run
  that was cancelled, or whose jobs never got a runner, is no verdict;
- the open issues a workflow filed;
- the open code scanning, Dependabot and secret scanning alerts.

It reads and changes nothing. What to do with each is in
docs/testing-and-automation.md, What the runs after a landing find.
Standard library and gh only. Exit status: 0, whatever it found.
"""

from __future__ import annotations

import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import origin_repo  # noqa: E402

BAD = ("failure", "timed_out", "startup_failure")
# This many scheduled runs in a row without a verdict are worth a line.
SILENT_RUNS = 3


class Unreadable(Exception):
    """gh could not answer; the message is its last line."""


def gh(env: dict[str, str], *args: str) -> list | dict:
    done = subprocess.run(
        ["gh", *args], cwd=origin_repo.ROOT, capture_output=True, text=True, encoding="utf-8", env=env
    )
    if done.returncode != 0:
        raise Unreadable((done.stderr.strip().splitlines() or ["no answer"])[-1])
    return json.loads(done.stdout)


def workflow(env: dict[str, str], number: int, name: str) -> list[str]:
    """A line if the newest verdict of this workflow on master is a failure,
    or if its schedule has stopped giving one."""
    runs = gh(env, "run", "list", "--workflow", str(number), "--branch", "master", "--limit", "20",
              "--json", "databaseId,event,status,conclusion,createdAt,headSha")
    silent = 0
    for run in runs:
        # Whoever starts a run by hand reads it.
        if run["event"] not in ("schedule", "push") or run["status"] != "completed":
            continue
        if run["conclusion"] == "success":
            break
        if run["conclusion"] in BAD:
            jobs = gh(env, "run", "view", str(run["databaseId"]), "--json", "jobs")["jobs"]
            failed = [job["name"] for job in jobs if job["conclusion"] in BAD]
            # A run without jobs is a workflow file GitHub refused.
            if failed or not jobs:
                since = f"; {silent} runs since gave no verdict" if silent else ""
                return [f"{name} failed on {run['createdAt'][:10]} at {run['headSha'][:9]}"
                        f" ({', '.join(failed) or 'no job started'}){since}:"
                        f" just gh run view {run['databaseId']} --log-failed"]
        silent += run["event"] == "schedule"
    if silent >= SILENT_RUNS:
        return [f"{name} has given no verdict in its last {silent} scheduled runs (cancelled, or no runner)"]
    return []


def issues(env: dict[str, str]) -> list[str]:
    found = gh(env, "issue", "list", "--state", "open", "--limit", "100", "--json", "number,title,author")
    return [f"issue {i['number']}, filed by a workflow: {i['title']} (just gh issue view {i['number']} --comments)"
            for i in found if i["author"]["login"] in ("app/github-actions", "github-actions[bot]")]


def code_scanning(env: dict[str, str]) -> list[str]:
    found = gh(env, "api", "repos/{owner}/{repo}/code-scanning/alerts?state=open&per_page=100")
    return [f"code scanning alert {a['number']}: {a['rule']['id']}"
            f" ({a['rule'].get('security_severity_level') or a['rule'].get('severity')})"
            f" in {a['most_recent_instance']['location']['path']}" for a in found]


def dependabot(env: dict[str, str]) -> list[str]:
    found = gh(env, "api", "repos/{owner}/{repo}/dependabot/alerts?state=open&per_page=100")
    return [f"Dependabot alert {a['number']}: {a['dependency']['package']['name']}"
            f" ({a['security_advisory']['severity']})" for a in found]


def secrets(env: dict[str, str]) -> list[str]:
    found = gh(env, "api", "repos/{owner}/{repo}/secret-scanning/alerts?state=open&per_page=100")
    return [f"secret scanning alert {a['number']}: {a['secret_type']}" for a in found]


def report(env: dict[str, str]) -> tuple[list[str], list[str]]:
    """What needs attention, and what could not be read."""
    sources = [("issues", lambda: issues(env)), ("code scanning alerts", lambda: code_scanning(env)),
               ("Dependabot alerts", lambda: dependabot(env)), ("secret scanning alerts", lambda: secrets(env))]
    found: list[str] = []
    unread: list[str] = []
    try:
        known = [(w["id"], w["path"].rpartition("/")[2]) for w in gh(env, "workflow", "list", "--json", "id,path")]
    except Unreadable as err:
        known = []
        unread.append(f"workflows: {err}")
    sources = [(name, lambda number=number, name=name: workflow(env, number, name)) for number, name in known] + sources
    with ThreadPoolExecutor(8) as pool:
        for name, answer in [(name, pool.submit(read)) for name, read in sources]:
            try:
                found += answer.result()
            except Unreadable as err:
                unread.append(f"{name}: {err}")
    return found, unread


def show(env: dict[str, str]) -> None:
    found, unread = report(env)
    if found:
        print("attention: master has these open, whoever caused them:")
        for line in found:
            print(f"  - {line}")
    else:
        print("attention: nothing is open on master")
    for line in unread:
        print(f"attention: could not read {line}")
    sys.stdout.flush()


if __name__ == "__main__":
    show(origin_repo.environment())
