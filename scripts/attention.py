# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""List what GitHub has found wrong with master that no landing waits for
(D93; `just attention`, and the end of `just land`).

- each workflow whose newest verdict on master is a failure: the nightly
  macOS, fuzz and accessibility runs, the checks that run every few hours
  (D1177), CodeQL, the app build, CI itself. A run that was cancelled, or
  whose jobs never got a runner, is no verdict. With it stand the landings
  since the workflow's last good run, one of which broke it;
- each workflow with a schedule on which GitHub starts no run (D1179);
- the open issues a workflow filed;
- the open code scanning, Dependabot and secret scanning alerts.

It reads and changes nothing. What to do with each is in
docs/testing-and-automation.md, What the runs after a landing find.
Standard library and gh only. Exit status: 0, whatever it found.

    attention.py --since-good <workflow file> -- <pathspec>...

is for that workflow's own scheduled run: has master changed these paths
since its last good run? It names the landings since, and writes run=true or
run=false to $GITHUB_OUTPUT; true also where it cannot tell.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import origin_repo  # noqa: E402

BAD = ("failure", "timed_out", "startup_failure")
# This many scheduled runs in a row without a verdict are worth a line.
SILENT_RUNS = 3
# Runs that count: whoever starts one by hand reads it, and it may be partial.
AUTOMATIC = ("schedule", "push")
# So many landings are named one by one.
NAMED = 15


class Unreadable(Exception):
    """gh could not answer; the message is its last line."""


def gh(env: dict[str, str], *args: str) -> list | dict:
    done = subprocess.run(
        ["gh", *args], cwd=origin_repo.ROOT, capture_output=True, text=True, encoding="utf-8", env=env
    )
    if done.returncode != 0:
        raise Unreadable((done.stderr.strip().splitlines() or ["no answer"])[-1])
    return json.loads(done.stdout)


def last_good(env: dict[str, str], workflow: str) -> str:
    """The commit of this workflow's newest good run on master, or ""."""
    runs = gh(env, "run", "list", "--workflow", workflow, "--branch", "master", "--status", "success",
              "--limit", "50", "--json", "event,headSha")
    return next((run["headSha"] for run in runs if run["event"] in AUTOMATIC), "")


def range_since(good: str, landings: list[str]) -> list[str]:
    """What to say of the landings after `good`, oldest first."""
    if not landings:
        return [f"the last good run was of the same commit, {good[:9]}"]
    count = f"{len(landings)} landings" if len(landings) > 1 else "1 landing"
    left = [f"... and {len(landings) - NAMED} more, up to the last:", landings[-1]] if len(landings) > NAMED else []
    return [f"{count} since the last good run, at {good[:9]}:", *landings[:NAMED], *left]


def suspects(env: dict[str, str], number: int, bad: str) -> str:
    """The landings since this workflow's last good run, up to `bad`, as the
    lines under its failure."""
    try:
        good = last_good(env, str(number))
        if not good:
            return "\n      no good run is known, so any landing before it may have broken it"
        landings: list[str] = []
        page, total = 1, 1
        while len(landings) < total:
            some = gh(env, "api", f"repos/{{owner}}/{{repo}}/compare/{good}...{bad}?per_page=100&page={page}")
            if some["status"] not in ("ahead", "identical"):
                return f"\n      the last good run, at {good[:9]}, is not behind it on master"
            total = some["total_commits"]
            if not some["commits"]:
                break
            landings += [f"{c['sha'][:9]} {c['commit']['message'].splitlines()[0]}" for c in some["commits"]]
            page += 1
    except Unreadable as err:
        return f"\n      could not read the landings since its last good run: {err}"
    return "".join(f"\n      {line}" for line in range_since(good, landings))


def workflow(env: dict[str, str], number: int, name: str) -> list[str]:
    """An entry if the newest verdict of this workflow on master is a failure,
    or if its schedule has stopped giving one."""
    runs = gh(env, "run", "list", "--workflow", str(number), "--branch", "master", "--limit", "20",
              "--json", "databaseId,event,status,conclusion,createdAt,headSha")
    silent = 0
    for run in runs:
        if run["event"] not in AUTOMATIC or run["status"] != "completed":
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
                        f" just gh run view {run['databaseId']} --log-failed"
                        + suspects(env, number, run["headSha"])]
        silent += run["event"] == "schedule"
    if silent >= SILENT_RUNS:
        return [f"{name} has given no verdict in its last {silent} scheduled runs (cancelled, or no runner)"]
    return []


def interval(text: str) -> timedelta | None:
    """How often the schedule of a workflow's file starts it, or None."""
    hours = [168 if day != "*" else int(hour.partition("/")[2] or 24)
             for hour, day in re.findall(r'^ +- cron: "\S+ (\S+) \S+ \S+ (\S+)"', text, re.M)]
    return timedelta(hours=min(hours)) if hours else None


def overdue(every: timedelta, last: datetime, now: datetime) -> bool:
    """Whether two runs in a row and some hours have gone by since `last`.
    GitHub starts a run up to about an hour late, and may leave one out."""
    return now - last > 2 * every + timedelta(hours=4)


def unstarted(env: dict[str, str], number: int, name: str) -> list[str]:
    """A line if GitHub starts no run on this workflow's schedule (D1179)."""
    file = origin_repo.ROOT / ".github" / "workflows" / name
    every = interval(file.read_text(encoding="utf-8")) if file.is_file() else None
    if every is None:
        return []
    runs = gh(env, "run", "list", "--workflow", str(number), "--event", "schedule", "--limit", "1", "--json", "createdAt")
    # A schedule that was changed since counts from then.
    changed = subprocess.run(
        ["git", "log", "-1", "--format=%cI", "-G", "^ +- cron:", "origin/master", "--", str(file)],
        cwd=origin_repo.ROOT, capture_output=True, text=True, encoding="utf-8").stdout.strip()
    times = [datetime.fromisoformat(time) for time in (*(run["createdAt"] for run in runs), changed) if time]
    if not times or not overdue(every, max(times), datetime.now(timezone.utc)):
        return []
    return [f"{name} should start every {every // timedelta(hours=1)} hours, and GitHub has started none since"
            f" {max(times):%Y-%m-%d %H:%M} UTC (docs/testing-and-automation.md, What the runs after a landing find)"]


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
    sources = [(name, lambda number=number, name=name: workflow(env, number, name) + unstarted(env, number, name))
               for number, name in known] + sources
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


def since_good(env: dict[str, str], name: str, paths: list[str]) -> tuple[bool, list[str]]:
    """Whether the checked-out commit differs in `paths` from the one of this
    workflow's last good run, and what to say about it. Yes if in doubt."""
    def git(*args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(["git", *args], cwd=origin_repo.ROOT, capture_output=True, text=True, encoding="utf-8")

    try:
        good = last_good(env, name)
    except Unreadable as err:
        return True, [f"could not read the last good run: {err}"]
    if not good:
        return True, ["no good run is known"]
    if git("merge-base", "--is-ancestor", good, "HEAD").returncode != 0:
        return True, [f"the last good run, at {good[:9]}, is not behind this commit"]
    # Not `git diff`: this one never opens a file, so it fetches none.
    changed = git("diff-tree", "-r", "--quiet", good, "HEAD", "--", *paths).returncode != 0
    landings = git("log", "--reverse", "--format=%h %s", "--abbrev=9", f"{good}..HEAD").stdout.splitlines()
    return changed, [*range_since(good, landings),
                     "so the checks run" if changed else "none changed what this workflow checks, so it ends here"]


def main(args: list[str]) -> int:
    if not args:
        show(origin_repo.environment())
        return 0
    if len(args) < 4 or args[0] != "--since-good" or args[2] != "--":
        print(__doc__)
        return 2
    run, lines = since_good(origin_repo.environment(), args[1], args[3:])
    print("\n".join(lines))
    if out := os.environ.get("GITHUB_OUTPUT"):
        with open(out, "a", encoding="utf-8") as file:
            file.write(f"run={'true' if run else 'false'}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
