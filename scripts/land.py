# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check a finished feature on CI, update local master, then push it (D93, D103, D142, D220; `just land`).

    just land -F <message file>
    just land --first <rev> <message file> -F <message file>
    just land --withdraw
    python3 scripts/land.py --free    (landing-lock.yml, on GitHub)

HEAD's commits become one commit on the latest origin/master, merged with
whatever landed since the branch began. That commit is pushed to the branch
`ci/landing`, CI checks it, and once it passes local `master` is updated to
that commit first and then pushed to `origin/master`, so what master is moved
to passed as it is and local `master` never trails `origin/master`.
When landing from another branch, local `master` must be an ancestor of
`origin/master` and its checked-out worktree (if any) must have no
uncommitted changes to tracked files; otherwise the landing stops without
pushing. The landing worktree and its branch stay as they are unless HEAD
itself is `master`.

Until TOGETHER_UNTIL the features that wait share one CI run, which
scripts/land_together.py describes (D220), and `--withdraw` takes one back.
From then on, one thread lands at a time. `ci/landing` is the lock: it is created only
where it does not exist, which the server decides, and deleted at the end,
whatever the end is. Another thread waits for it here, then starts from the
new origin/master. A machine that may push but not delete branches, as a
cloud session's git proxy has it, leaves the lock to
.github/workflows/landing-lock.yml, which runs `--free` on GitHub: that
deletes the lock once its commit is on master or its CI has failed (D142). A
lock still there is taken over, by moving it rather than deleting it: at once
if its commit is on master or CI failed on it, and if its holder died before
that, once its CI run has been over for STALE_MINUTES. A landing whose script
was cut off goes on from the CI run it has when it is started again, if neither
the branch, the message nor master changed.

What both sides only added is merged here
(scripts/merge_records.py, D221, D223). Any other conflict stops the landing.

`--first <rev> <file>` lands the tree of <rev>, an ancestor of HEAD, as a
commit of its own before the rest: a Verus feature's frozen spec, then its
proof (D71). CI checks the last.

After a landing it lists what GitHub has found on master that no landing waits
for (scripts/attention.py). That changes nothing about the landing.

Exit status: 0 landed; 1 CI failed, with the jobs named; 2 nothing was
started (a conflict, a dirty worktree, no right to push).

Run it in the background: a run takes about as long as CI's slowest job.
Standard library, git and gh only.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import attention  # noqa: E402
import merge_records  # noqa: E402
import origin_repo  # noqa: E402

ROOT = origin_repo.ROOT
GUARD = Path(__file__).resolve().parent / "privacy_guard.py"
LOCK = "refs/heads/ci/landing"
MASTER = "refs/remotes/origin/master"
# Claude Code tells its cloud and Remote Control sessions to end a commit
# message with a link to themselves.
SESSION = re.compile(r"^Claude-Session:|claude\.ai/code/", re.MULTILINE | re.IGNORECASE)
# Until then, features that wait share a CI run (D220, scripts/land_together.py).
# The owner allowed that for these days alone (D229); afterwards every commit
# that a landing makes has a run of its own again, a frozen spec's aside (D71).
TOGETHER_UNTIL = dt.datetime(2027, 1, 4, tzinfo=dt.timezone.utc)
POLL_SECONDS = 20
# How often a thread that waits asks how the landing before it does. GitHub
# answers an account 5000 calls an hour, whatever the number of threads.
JUDGE_SECONDS = 60
STALE_MINUTES = 30
# How long GitHub may take to list the run of a push.
RUN_APPEARS_MINUTES = 10
# How long a landing goes on while GitHub answers nothing. The 5000 calls are
# there again within the hour.
UNANSWERED_MINUTES = 75
# Jobs of ci.yml that `gate` does not need: a failure there is reported and
# blocks nothing (docs/testing-and-automation.md, CI matrix).
TRIAL_JOBS = ("gui-windows", "leak-os-windows", "leak-os-linux")


class Stop(Exception):
    """Ends the landing with an exit status and a reason."""

    def __init__(self, status: int, reason: str) -> None:
        super().__init__(reason)
        self.status = status


class Conflict(Stop):
    """A branch that does not merge, and the files."""

    def __init__(self, files: str) -> None:
        super().__init__(2, "the branch conflicts with origin/master; merge origin/master into it, resolve and "
                            f"commit, then land again:\n  {files}")
        self.files = files


def say(text: str) -> None:
    print(f"land: {text}", flush=True)


def git(*args: str, check: bool = True, **kw: object) -> subprocess.CompletedProcess[str]:
    done = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", **kw)  # type: ignore[call-overload]
    if check and done.returncode != 0:
        raise Stop(2, f"git {args[0]} failed: {done.stderr.strip()}")
    return done


def out(*args: str) -> str:
    return git(*args).stdout.strip()


def online(*args: str) -> str:
    """The output of a git command that reads origin, tried again while the
    network fails: a landing waits for long, and one lost connection must not
    end it."""
    for pause in (5, 15, 45, 90, None):
        done = git(*args, check=False)
        if done.returncode == 0:
            return done.stdout.strip()
        if pause is None:
            break
        say(f"git {args[0]} failed, trying again: {done.stderr.strip().splitlines()[-1:]}")
        time.sleep(pause)
    raise Stop(2, f"git {args[0]} failed: {done.stderr.strip()}")


def gh_json(env: dict[str, str], *args: str) -> object:
    """gh's JSON output; None when the call failed, which a poll retries."""
    done = subprocess.run(["gh", *args], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", env=env)
    if done.returncode != 0:
        say(f"gh {args[0]} {args[1]} failed: {done.stderr.strip().splitlines()[-1:]}")
        return None
    return json.loads(done.stdout)


def blob(oid: str) -> bytes:
    return subprocess.run(["git", "cat-file", "blob", oid], cwd=ROOT, capture_output=True, check=True).stdout


def merged_tree(base: str, rev: str) -> str:
    """The tree of `rev` merged into `base`, without touching the worktree,
    with what both only added merged (D221, D223)."""
    done = git("merge-tree", "--write-tree", "-z", "--no-messages", base, rev, check=False)
    if done.returncode not in (0, 1):
        raise Stop(2, f"git merge-tree failed: {done.stderr.strip()}")
    tree, *entries = done.stdout.split("\0")
    versions: dict[str, dict[str, tuple[str, str]]] = {}
    for entry in filter(None, entries):
        info, path = entry.split("\t", 1)
        mode, oid, stage = info.split()
        versions.setdefault(path, {})[stage] = (mode, oid)
    settled: dict[str, bytes] = {}
    left = []
    for path, stages in versions.items():
        try:
            if len(stages) != 3:
                raise merge_records.Unsettled("a file one side made or deleted")
            settled[path] = merge_records.merge(path, *(blob(stages[stage][1]) for stage in ("2", "1", "3")))
        except merge_records.Unsettled:
            left.append(path)
    if left:
        raise Conflict("\n  ".join(sorted(left)))
    modes = {path: stages["2"][0] for path, stages in versions.items()}
    # Git may put two declarations at one place in the wrong order without a
    # conflict, which the format check would find only on CI.
    fork = out("merge-base", base, rev)
    changed = [set(git("diff", "--name-only", "--no-renames", "--diff-filter=M", "-z", fork, side, "--", "*.rs",
                       *merge_records.RECORDS).stdout.split("\0")) for side in (base, rev)]
    for path in sorted((changed[0] & changed[1]) - {""} - settled.keys()):
        info, oid = out("ls-tree", tree, "--", path).split("\t")[0].rsplit(" ", 1)
        before = blob(oid)
        try:
            if path in merge_records.RECORDS:
                # Nor does it see an entry that both sides brought (B174).
                sides = (blob(out("rev-parse", f"{side}:{path}")).decode() for side in (base, rev))
                after = merge_records.once(*sides, before.decode()).encode()
            else:
                after = merge_records.tidy(before, ".rs")
        except merge_records.Unsettled:
            if path in merge_records.RECORDS:
                raise Conflict(path) from None
            continue
        if after != before:
            settled[path], modes[path] = after, info.split()[0]
    if not settled:
        return tree
    with tempfile.TemporaryDirectory() as tmp:
        env = {**os.environ, "GIT_INDEX_FILE": str(Path(tmp) / "index")}
        git("read-tree", tree, env=env)
        for path, data in settled.items():
            made = subprocess.run(["git", "hash-object", "-w", "--stdin"], cwd=ROOT, input=data,
                                  capture_output=True, check=True).stdout.decode().strip()
            git("update-index", "--cacheinfo", f"{modes[path]},{made},{path}", env=env)
        return git("write-tree", env=env).stdout.strip()


def commit(tree: str, parent: str, rev: str, message: Path) -> str:
    """A commit of `tree` on `parent`, dated as `rev`, so the same landing
    tried twice is the same commit."""
    date = out("log", "-1", "--format=%cI", rev)
    env = {**os.environ, "GIT_AUTHOR_DATE": date, "GIT_COMMITTER_DATE": date}
    return git("commit-tree", tree, "-p", parent, "-F", str(message), env=env).stdout.strip()


def build(args: argparse.Namespace, head: str, base: str) -> str:
    """The commit to land on `base`."""
    parent = base
    if args.first:
        rev, message = args.first
        first = out("rev-parse", "--verify", f"{rev}^{{commit}}")
        if git("merge-base", "--is-ancestor", first, head, check=False).returncode != 0:
            raise Stop(2, f"--first {rev} is not an ancestor of HEAD")
        parent = commit(merged_tree(base, first), base, first, Path(message))
    tree = merged_tree(base, head)
    if tree == out("rev-parse", f"{parent}^{{tree}}"):
        raise Stop(2, "nothing to land: origin/master already holds these changes")
    return commit(tree, parent, head, Path(args.message))


def remote(ref: str) -> str | None:
    """The commit a branch of origin is at, or None where there is none."""
    line = online("ls-remote", "origin", ref)
    return line.split()[0] if line else None


def release(sha: str) -> bool:
    """Delete the lock if it is still at `sha`; whether this call did."""
    return git("push", f"--force-with-lease={LOCK}:{sha}", "origin", f":{LOCK}", check=False).returncode == 0


def end_run(env: dict[str, str], sha: str) -> None:
    """End the CI run of a commit that has lost the lock. The push that took it
    cancelled that run already, but GitHub starts the next one only when it is
    over, and a job that ignores the cancellation, or the `gate` that waits for
    a runner, kept it open for 5 to 10 minutes (2026-12-22)."""
    runs = gh_json(env, "run", "list", "--commit", sha, "--branch", "ci/landing", "--json",
                   "databaseId,workflowName,status")
    for run in runs if isinstance(runs, list) else []:
        if run["workflowName"] == "ci" and run["status"] != "completed":
            gh_json(env, "api", f"repos/{{owner}}/{{repo}}/actions/runs/{run['databaseId']}/force-cancel", "-X", "POST")


def age_minutes(stamp: str) -> float:
    when = dt.datetime.fromisoformat(stamp.replace("Z", "+00:00"))
    return (dt.datetime.now(dt.timezone.utc) - when).total_seconds() / 60


def landed(sha: str) -> bool:
    """Whether `sha` is on origin/master as last fetched."""
    return git("merge-base", "--is-ancestor", sha, MASTER, check=False).returncode == 0


def current_branch() -> str:
    """The short branch name of HEAD, or '' when detached."""
    return git("symbolic-ref", "--quiet", "--short", "HEAD", check=False).stdout.strip()


def local_master_sha() -> str | None:
    """The commit local `master` is at, or None where no local `master` exists."""
    done = git("rev-parse", "--verify", "--quiet", "refs/heads/master", check=False)
    return done.stdout.strip() or None if done.returncode == 0 else None


def master_worktree() -> Path | None:
    """The non-prunable worktree where local `master` is checked out, if any."""
    raw = git("worktree", "list", "--porcelain", "-z").stdout
    for block in raw.split("\0\0"):
        if not block:
            continue
        path: str | None = None
        is_master = False
        prunable = False
        for line in block.split("\0"):
            if line.startswith("worktree "):
                path = line[len("worktree "):]
            elif line == "branch refs/heads/master":
                is_master = True
            elif line == "prunable" or line.startswith("prunable "):
                prunable = True
        if is_master and not prunable and path is not None:
            return Path(path)
    return None


def check_local_master(base: str, head: str, branch: str, status_code: int) -> tuple[str | None, Path | None]:
    """Verify local `master` can be updated cleanly before pushing.
    Returns `(old_master_sha, master_worktree_path)`."""
    old_master = local_master_sha()
    wt = master_worktree()
    if branch == "master":
        if old_master != head:
            raise Stop(status_code, "local master moved while landing; land again")
        if wt is not None and git("-C", str(wt), "status", "--porcelain", "--untracked-files=no").stdout.strip():
            raise Stop(status_code, f"local master at {wt} has uncommitted changes; commit or clean them first")
        return old_master, wt
    if old_master is not None:
        if git("merge-base", "--is-ancestor", old_master, base, check=False).returncode != 0:
            raise Stop(
                status_code,
                "local master has commits not on origin/master; push, land or reconcile them first",
            )
    if wt is not None and git("-C", str(wt), "status", "--porcelain", "--untracked-files=no").stdout.strip():
        raise Stop(
            status_code,
            f"local master at {wt} has uncommitted changes; commit or clean them before landing",
        )
    return old_master, wt


def update_local_master(sha: str, base: str, head: str, branch: str) -> tuple[str | None, Path | None]:
    """Update local `master` to `sha` before pushing it to `origin/master`."""
    old_master, wt = check_local_master(base, head, branch, status_code=1)
    if old_master == sha:
        return old_master, wt
    if wt is not None:
        if branch == "master":
            done = git("-C", str(wt), "reset", "--keep", sha, check=False)
        else:
            done = git("-C", str(wt), "merge", "--ff-only", sha, check=False)
        if done.returncode != 0:
            raise Stop(
                1,
                f"could not update local master at {wt}; nothing was pushed to origin/master:\n"
                f"{done.stderr.strip()}",
            )
    elif old_master is not None:
        done = git("update-ref", "refs/heads/master", sha, old_master, check=False)
        if done.returncode != 0:
            raise Stop(
                1,
                f"could not fast-forward local master; nothing was pushed to origin/master:\n"
                f"{done.stderr.strip()}",
            )
    else:
        done = git("update-ref", "refs/heads/master", sha, "", check=False)
        if done.returncode != 0:
            raise Stop(
                1,
                f"could not create local master; nothing was pushed to origin/master:\n"
                f"{done.stderr.strip()}",
            )
    return old_master, wt


def rollback_local_master(sha: str, old_master: str | None, wt: Path | None) -> None:
    """Restore local `master` if pushing it to `origin/master` failed."""
    if old_master == sha:
        return
    if wt is not None and old_master is not None:
        git("-C", str(wt), "reset", "--keep", old_master, check=False)
    elif old_master is not None:
        git("update-ref", "refs/heads/master", old_master, sha, check=False)
    else:
        git("update-ref", "-d", "refs/heads/master", sha, check=False)


def broken(jobs: list[dict], failed: dict[str, str]) -> bool:
    """Whether what failed says something about the commit: a cancelled run
    does not."""
    cancelled = {j["name"] for j in jobs if j["conclusion"] == "cancelled"}
    return bool(failed.keys() - cancelled - ({"gate"} if cancelled else set()))


def acquire(args: argparse.Namespace, env: dict[str, str], head: str, branch: str) -> tuple[str, str]:
    """Take the lock with the commit to land: that commit and its base."""
    waiting_for = None
    judged = 0.0
    while True:
        online("fetch", "--quiet", "origin", "+refs/heads/master:refs/remotes/origin/master")
        base = out("rev-parse", MASTER)
        check_local_master(base, head, branch, status_code=2)
        sha = build(args, head, base)
        # `--force-with-lease=<ref>:` (an empty expected value) lets the push
        # through only if the branch does not exist. One that is at this very
        # commit already is up to date, which passes too: this is the same
        # landing, whose script was cut off, and it goes on from there (D142).
        done = git("push", f"--force-with-lease={LOCK}:", "origin", f"{sha}:{LOCK}", check=False)
        if done.returncode == 0:
            return sha, base
        holder = remote(LOCK)
        if holder is None:
            # Released in between, or the push was refused for another reason.
            if "stale info" in done.stderr or "already exists" in done.stderr:
                continue
            raise Stop(2, "origin refused the push. In a clone of a repository you cannot push to, fork it "
                          f"and make the fork your origin:\n{done.stderr.strip()}")
        over, wrong, left = landed(holder), False, False
        if not over and (holder != waiting_for or time.monotonic() - judged > JUDGE_SECONDS):
            ci, jobs, failed = verdict(env, holder)
            wrong, left = broken(jobs, failed), ci is not None and ci["left"]
            judged = time.monotonic()
        if over or wrong or left:
            say(f"{holder[:9]} has landed and left its lock; taking it" if over
                else f"CI failed on {holder[:9]}; taking its place" if wrong
                else f"the thread landing {holder[:9]} is gone; taking its place")
            # Moved, not deleted: not every machine may delete a branch
            # (D142).
            done = git("push", f"--force-with-lease={LOCK}:{holder}", "origin", f"{sha}:{LOCK}", check=False)
            if done.returncode == 0:
                end_run(env, holder)
                return sha, base
            if remote(LOCK) == holder:
                raise Stop(2, f"origin refused to move ci/landing to this landing:\n{done.stderr.strip()}")
            continue
        if holder != waiting_for:
            say(f"another thread is landing {holder[:9]}; waiting for it")
            waiting_for = holder
        time.sleep(POLL_SECONDS)


class Unanswered(Exception):
    """GitHub gave no answer, which says nothing about the run asked for."""


def verdict(env: dict[str, str], sha: str) -> tuple[dict | None, list[dict], dict[str, str]]:
    """What `asked` says of `sha`; as if it had no run yet where GitHub gives
    no answer. For who only wants to know whether a run is over."""
    try:
        return asked(env, sha)
    except Unanswered:
        return None, [], {}


def asked(env: dict[str, str], sha: str) -> tuple[dict | None, list[dict], dict[str, str]]:
    """What CI says of `sha` on ci/landing so far: the ci run, None while
    there is none; its jobs; and what failed, each with the gh command that
    prints its log. Of each workflow the newest run counts. Raises
    `Unanswered` where GitHub gives no answer."""
    runs = gh_json(env, "run", "list", "--commit", sha, "--branch", "ci/landing", "--json",
                   "databaseId,workflowName,status,conclusion,event,updatedAt")
    if not isinstance(runs, list):
        raise Unanswered
    latest: dict[str, dict] = {}
    for run in runs:
        known = latest.get(run["workflowName"])
        if run["event"] == "push" and (known is None or run["databaseId"] > known["databaseId"]):
            latest[run["workflowName"]] = run
    ci = latest.pop("ci", None)
    if ci is None:
        return None, [], {}
    view = gh_json(env, "run", "view", str(ci["databaseId"]), "--json", "jobs")
    if not isinstance(view, dict):
        raise Unanswered
    jobs = view["jobs"]
    bad = ("failure", "cancelled", "timed_out", "startup_failure", "action_required")
    # A finished job's log by itself: gh shows a run's logs only once the
    # whole run is over.
    failed = {j["name"]: f"api repos/{{owner}}/{{repo}}/actions/jobs/{j['databaseId']}/logs"
              for j in jobs if j["conclusion"] in bad and j["name"] not in TRIAL_JOBS}
    failed |= {name: f"run view {run['databaseId']} --log-failed"
               for name, run in latest.items() if run["conclusion"] in bad}
    if len(failed) > 1:
        failed.pop("gate", None)
    ci["others_over"] = all(run["status"] == "completed" for run in latest.values())
    # Whether the script that waited for these runs is gone.
    ci["left"] = all(run["status"] == "completed" and age_minutes(run["updatedAt"]) > STALE_MINUTES
                     for run in (ci, *latest.values()))
    return ci, jobs, failed


class Patience:
    """How long a landing waits for a run that GitHub doesn't list, and for a
    GitHub that doesn't answer. Only an answer without the run counts as
    "no run": the time without answers is not held against it."""

    def __init__(self) -> None:
        self.answered = self.unlisted = time.monotonic()

    def verdict(self, env: dict[str, str], sha: str) -> tuple[dict | None, list[dict], dict[str, str]]:
        """What `verdict` says of `sha`. Stops the landing once there is no
        more point in waiting."""
        try:
            ci, jobs, failed = asked(env, sha)
        except Unanswered:
            now = self.unlisted = time.monotonic()
            if now - self.answered > UNANSWERED_MINUTES * 60:
                raise Stop(1, f"GitHub has answered nothing about the CI run of {sha[:9]} for {UNANSWERED_MINUTES} "
                              "minutes; the lines above say why. Land again once it does") from None
            return None, [], {}
        self.answered = time.monotonic()
        if ci is not None:
            self.unlisted = self.answered
        elif self.answered - self.unlisted > RUN_APPEARS_MINUTES * 60:
            raise Stop(1, "no CI run appeared for the push. In a new fork, enable Actions on its Actions tab")
        return ci, jobs, failed


def watch(env: dict[str, str], sha: str) -> None:
    """Wait until the gate and every other workflow of the push have passed.
    The first failure ends it, so the lock is free for the next thread."""
    patience = Patience()
    while True:
        ci, jobs, failed = patience.verdict(env, sha)
        if ci is None:
            time.sleep(POLL_SECONDS)
            continue
        if failed:
            logs = "\n  ".join(f"just gh {command}" for command in failed.values())
            raise Stop(1, f"CI failed on {sha[:9]}: {', '.join(failed)}. Read:\n  {logs}")
        gate = any(j["name"] == "gate" and j["conclusion"] == "success" for j in jobs)
        if gate and ci["others_over"]:
            for job in jobs:
                if job["name"] in TRIAL_JOBS and job["conclusion"] != "success":
                    say(f"note: the trial job {job['name']} is {job['conclusion'] or job['status']}; "
                        f"it blocks nothing (run {ci['databaseId']})")
            return
        time.sleep(POLL_SECONDS)


def free() -> int:
    """Delete the lock if its landing is over: its commit is on master, or CI
    failed on it. landing-lock.yml runs this on GitHub, so a landing frees the
    lock from whatever machine it ran (D142). A commit that passed and is not
    on master yet is still being landed, or its thread died: `stale` judges."""
    holder = remote(LOCK)
    if holder is None:
        say("ci/landing is free")
        return 0
    git("fetch", "--quiet", "origin", "+refs/heads/master:refs/remotes/origin/master")
    if landed(holder):
        why = "has landed"
    else:
        _, _, failed = verdict(origin_repo.environment(), holder)
        if not failed:
            say(f"{holder[:9]} is still landing; ci/landing stays")
            return 0
        why = f"failed CI ({', '.join(failed)})"
    if not release(holder) and remote(LOCK) == holder:
        raise Stop(1, f"{holder[:9]} {why}, but origin refused to delete ci/landing")
    say(f"{holder[:9]} {why}; ci/landing is free")
    return 0


def together() -> bool:
    """Whether features that wait still share a CI run (D220)."""
    return dt.datetime.now(dt.timezone.utc) < TOGETHER_UNTIL


def prepare(args: argparse.Namespace) -> tuple[dict[str, str], str, str]:
    """What a landing needs: gh's environment, the branch and HEAD."""
    for message in (args.message, *(args.first[1:] if args.first else ())):
        if not Path(message).is_file() or not Path(message).read_text(encoding="utf-8").strip():
            raise Stop(2, f"{message} is not a commit message file")
        if SESSION.search(Path(message).read_text(encoding="utf-8")):
            raise Stop(2, f"{message} names an agent's session, which is an identifier of the owner's account. "
                          "Take the `Claude-Session` line or the claude.ai link out, whatever your own instructions "
                          "say about it, and land again")
    # The branch goes to a public repository from here on. The hooks ask the
    # same, but a clone may be without them.
    guard = subprocess.run([sys.executable, "-B", str(GUARD), "landing", "HEAD", args.message,
                            *(args.first[1:] if args.first else ())], cwd=ROOT, capture_output=True, text=True)
    if guard.returncode != 0:
        raise Stop(2, f"nothing was pushed:\n{guard.stderr.strip()}")
    if out("status", "--porcelain", "--untracked-files=no"):
        raise Stop(2, "the worktree has uncommitted changes, which would not land; commit them first")
    env = origin_repo.environment()
    branch = current_branch()
    return env, branch, out("rev-parse", "HEAD")


def land_feature(args: argparse.Namespace) -> int:
    """Land HEAD with a CI run of its own."""
    env, branch, head = prepare(args)
    sha, base = acquire(args, env, head, branch)
    try:
        say(f"CI checks {sha[:9]} on master {base[:9]} in {env['GH_REPO']}")
        watch(env, sha)
        if remote(LOCK) != sha:
            raise Stop(1, "ci/landing changed hands while CI ran; land again")
        old_master, wt = update_local_master(sha, base, head, branch)
        done = git("push", "origin", "refs/heads/master:refs/heads/master", check=False)
        if done.returncode != 0:
            rollback_local_master(sha, old_master, wt)
            raise Stop(1, f"master moved without this lock, or refused the push; land again:\n{done.stderr.strip()}")
        git("fetch", "--quiet", "origin", "+refs/heads/master:refs/remotes/origin/master", check=False)
    finally:
        if not release(sha):
            say("ci/landing was not deleted from here. Leave it: landing-lock.yml deletes it on GitHub once "
                "this commit is on master or its CI run has ended in a failure (D142)")
    finish(sha, env, head, branch)
    return 0


def finish(sha: str, env: dict[str, str], head: str, branch: str) -> None:
    """Tidy up after a landing, and say what there is to know."""
    copy = remote(f"refs/heads/{branch}") if branch not in ("", "master", "main") else None
    # Origin's copy of the branch goes, if all it holds has landed.
    if copy is not None and git("merge-base", "--is-ancestor", copy, head, check=False).returncode == 0:
        git("push", f"--force-with-lease=refs/heads/{branch}:{copy}", "origin", f":refs/heads/{branch}", check=False)
    say(f"landed {sha} on local master and origin/master")
    say("to install it: just app-install --wait")
    if branch != "master":
        say("to go on in this worktree: git reset --keep origin/master")
    attention.show(env)


def main() -> int:
    ap = argparse.ArgumentParser(prog="just land", description=(__doc__ or "").splitlines()[0])
    what = ap.add_mutually_exclusive_group(required=True)
    what.add_argument("-F", "--message", metavar="FILE", help="the commit message")
    what.add_argument("--withdraw", action="store_true",
                      help="take back the landing of this branch while it waits or CI checks it (D220)")
    what.add_argument("--free", action="store_true",
                      help="land nothing; delete ci/landing if its landing is over (landing-lock.yml, D142)")
    ap.add_argument("--first", nargs=2, metavar=("REV", "FILE"),
                    help="land this ancestor of HEAD as a commit of its own first (a frozen spec, D71)")
    args = ap.parse_args()
    import land_together  # noqa: PLC0415  (it imports this module)

    try:
        if args.withdraw:
            return land_together.take_back()
        if args.free:
            land_together.free()
            return free()
        return (land_together.land_feature if together() else land_feature)(args)
    except Stop as stop:
        print(f"land: {stop}", file=sys.stderr, flush=True)
        return stop.status
    except KeyboardInterrupt:
        return 130


if __name__ == "__main__":
    # As the module that land_together.py imports, so that there is one of it.
    import land

    sys.exit(land.main())
