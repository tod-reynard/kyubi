# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check finished features on CI, update local master, then push it (D93, D103, D142, D220; `just land`).

    just land -F <message file>
    just land --first <rev> <message file> -F <message file>
    just land --withdraw
    python3 scripts/land.py --free    (landing-lock.yml, on GitHub)

HEAD's commits become one commit on the latest origin/master, merged with
whatever landed since the branch began. That commit is pushed to the branch
`ci/landing`, CI checks it, and once it passes local `master` is updated to
that commit first and then pushed to `origin/master`, so what master holds
passed as it is and local `master` never trails `origin/master`. When landing
from another branch, local `master` must be an ancestor of `origin/master` and
its checked-out worktree (if any) must have no uncommitted changes to tracked
files; otherwise the landing stops without pushing. The landing worktree and
its branch stay as they are unless HEAD itself is `master`.

One CI run at a time checks landings, and it checks every feature that waits
(D220). A landing starts by pushing a request, `land/<branch>`: a commit of
HEAD's tree whose message is the landing's. Whoever finds `ci/landing` free
puts the requests there, one commit each, in the order they came, its own
first, up to BATCH of them; one that conflicts with those before it waits for
the next run. Each waiting script sees its request in the run and watches it
too, and the first that sees it pass pushes master, so a batch lands although
the machine that started it is gone. When a batch fails, at most half of it
goes into the next run, until the one that fails is alone; that one's script
ends with CI's failure and the rest land. `--withdraw` takes a request back,
out of a run too.

`ci/landing` is the lock: it is created only where it does not exist, which
the server decides, and deleted at the end. A machine that may push but not
delete branches, as a cloud session's git proxy has it, leaves the lock and
its request to .github/workflows/landing-lock.yml, which runs `--free` on
GitHub (D142). A lock still there is taken over, by moving it rather than
deleting it: at once if its commit is on master or CI failed on it, and if its
holder died otherwise, once its CI run has been over for STALE_MINUTES. A
landing whose script was cut off goes on when it is started again, if neither
the branch nor the message changed.

Additions that both sides made to the project's records are merged here
(scripts/merge_records.py, D221). Any other conflict stops the landing.

`--first <rev> <file>` lands the tree of <rev>, an ancestor of HEAD, as a
commit of its own before the rest: a Verus feature's frozen spec, then its
proof (D71). CI checks the last commit of a run.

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
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from functools import cached_property
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import attention  # noqa: E402
import merge_records  # noqa: E402
import origin_repo  # noqa: E402

ROOT = origin_repo.ROOT
LOCK = "refs/heads/ci/landing"
MASTER = "refs/remotes/origin/master"
# A landing's request, `land/<branch>`, on origin and as fetched.
REQUESTS = "refs/heads/land/"
FETCHED = "refs/remotes/origin/land/"
# The most requests one CI run checks. More would fail more often, and what
# a failure costs grows with it.
BATCH = 6
POLL_SECONDS = 20
# How often a script asks that did not start the run it waits for. GitHub
# answers an account 5000 calls an hour, whatever the number of threads.
WAIT_SECONDS = 60
STALE_MINUTES = 30
# How long GitHub may take to list the run of a push.
RUN_APPEARS_MINUTES = 10
# Jobs of ci.yml that `gate` does not need: a failure there is reported and
# blocks nothing (docs/testing-and-automation.md, CI matrix).
TRIAL_JOBS = ("gui-windows", "leak-os-windows", "leak-os-linux")


class Stop(Exception):
    """Ends the landing with an exit status and a reason."""

    def __init__(self, status: int, reason: str) -> None:
        super().__init__(reason)
        self.status = status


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
        say(f"gh {args[0]} {args[1]} failed, trying again: {done.stderr.strip().splitlines()[-1:]}")
        return None
    return json.loads(done.stdout)


class Conflict(Exception):
    """A request that does not merge; the files."""


class Nothing(Exception):
    """A request whose changes are there already."""


def blob(oid: str) -> bytes:
    return subprocess.run(["git", "cat-file", "blob", oid], cwd=ROOT, capture_output=True, check=True).stdout


def merged_tree(base: str, rev: str) -> str:
    """The tree of `rev` merged into `base`, without touching the worktree,
    with the records' additions merged (D221)."""
    done = git("merge-tree", "--write-tree", "-z", "--no-messages", base, rev, check=False)
    if done.returncode not in (0, 1):
        raise Stop(2, f"git merge-tree failed: {done.stderr.strip()}")
    tree, *entries = done.stdout.split("\0")
    if done.returncode == 0:
        return tree
    versions: dict[str, dict[str, tuple[str, str]]] = {}
    for entry in filter(None, entries):
        info, path = entry.split("\t", 1)
        mode, oid, stage = info.split()
        versions.setdefault(path, {})[stage] = (mode, oid)
    settled: dict[str, bytes] = {}
    left = []
    for path, stages in versions.items():
        try:
            if path not in merge_records.RECORDS or len(stages) != 3:
                raise merge_records.Unsettled("no record")
            settled[path] = merge_records.merge(*(blob(stages[stage][1]) for stage in ("2", "1", "3")))
        except merge_records.Unsettled:
            left.append(path)
    if left:
        raise Conflict("\n  ".join(sorted(left)))
    with tempfile.TemporaryDirectory() as tmp:
        env = {**os.environ, "GIT_INDEX_FILE": str(Path(tmp) / "index")}
        git("read-tree", tree, env=env)
        for path, data in settled.items():
            made = subprocess.run(["git", "hash-object", "-w", "--stdin"], cwd=ROOT, input=data,
                                  capture_output=True, check=True).stdout.decode().strip()
            git("update-index", "--cacheinfo", f"{versions[path]['2'][0]},{made},{path}", env=env)
        return git("write-tree", env=env).stdout.strip()


# Who made a commit, when, and its message: what a request and the commit that
# lands it have in common, and nothing else does.
FIELDS = "%H%x01%an%x01%ae%x01%at%x01%cn%x01%ce%x01%ct%x01%B"


def identities(*revisions: str) -> dict[tuple[str, ...], str]:
    """The commits of a range, by who made each, when, and its message."""
    found = {}
    for record in git("log", "-z", f"--format={FIELDS}", *revisions).stdout.split("\0"):
        if record.strip():
            sha, *who, message = record.split("\1", 7)
            found[(*who, message.strip())] = sha
    return found


def one(sha: str) -> tuple[str, ...]:
    return next(iter(identities("-1", sha)))


def commit_tree(tree: str, parents: list[str], message: str, **env: str) -> str:
    """A commit in the object database alone. Its message goes to git as
    bytes, since Windows would turn a text's line ends into its own."""
    done = subprocess.run(["git", "commit-tree", tree, *(a for p in parents for a in ("-p", p)), "-F", "-"], cwd=ROOT,
                          input=f"{message}\n".encode(), capture_output=True, env={**os.environ, "TZ": "UTC", **env})
    if done.returncode != 0:
        raise Stop(2, f"git commit-tree failed: {done.stderr.decode(errors='replace').strip()}")
    return done.stdout.decode().strip()


def made_as(source: str, tree: str, parent: str) -> str:
    """A commit of `tree` on `parent` with the message, people and dates of
    `source`, so that whoever makes it makes the same commit."""
    an, ae, at, cn, ce, ct, message = one(source)
    return commit_tree(tree, [parent], message,
                       GIT_AUTHOR_NAME=an, GIT_AUTHOR_EMAIL=ae, GIT_AUTHOR_DATE=f"@{at} +0000",
                       GIT_COMMITTER_NAME=cn, GIT_COMMITTER_EMAIL=ce, GIT_COMMITTER_DATE=f"@{ct} +0000")


@dataclass(frozen=True)
class Request:
    """A feature that waits to land: a commit of its branch's tree with the
    message it is to land with, whose parents are the branch's head and, for a
    spec that lands first, a commit of the spec's tree with its message."""

    ref: str
    sha: str

    @cached_property
    def who(self) -> tuple[str, ...]:
        return one(self.sha)

    @cached_property
    def specs(self) -> list[str]:
        """The commit of a spec that lands first, or none."""
        return out("rev-list", "--parents", "-1", self.sha).split()[2:]


def request(args: argparse.Namespace, branch: str, head: str) -> Request:
    """This landing's request, pushed to origin. One that asks for the same
    is taken up again: its script was cut off."""
    ref = REQUESTS + (branch or head[:12])
    message = Path(args.message).read_text(encoding="utf-8").strip()
    parents, wanted = [head], [(head, message)]
    if args.first:
        rev, file = args.first
        first = out("rev-parse", "--verify", f"{rev}^{{commit}}")
        if git("merge-base", "--is-ancestor", first, head, check=False).returncode != 0:
            raise Stop(2, f"--first {rev} is not an ancestor of HEAD")
        wanted.append((first, Path(file).read_text(encoding="utf-8").strip()))
    there = remote(ref)
    if there is not None:
        online("fetch", "--quiet", "origin", there)
        old = out("rev-list", "--parents", "-1", there).split()
        asks = [(old[1], out("log", "-1", "--format=%B", there))] if len(old) > 1 else []
        asks += [(out("rev-parse", f"{spec}^"), out("log", "-1", "--format=%B", spec)) for spec in old[2:]]
        if asks == wanted:
            say("going on with the request made before")
            return Request(ref, there)
    if args.first:
        first, text = wanted[1]
        parents.append(commit_tree(f"{first}^{{tree}}", [first], text))
    sha = commit_tree(f"{head}^{{tree}}", parents, message)
    done = git("push", f"--force-with-lease={ref}:{there or ''}", "origin", f"{sha}:{ref}", check=False)
    if done.returncode != 0:
        raise Stop(2, "origin refused the push. In a clone of a repository you cannot push to, fork it "
                      f"and make the fork your origin:\n{done.stderr.strip()}")
    return Request(ref, sha)


def withdraw(asked: Request) -> None:
    """Take a request back. Where branches cannot be deleted from here it is
    moved to master, where landing-lock.yml finds nothing left to land."""
    if git("push", f"--force-with-lease={asked.ref}:{asked.sha}", "origin", f":{asked.ref}",
           check=False).returncode != 0:
        git("push", f"--force-with-lease={asked.ref}:{asked.sha}", "origin", f"+{MASTER}:{asked.ref}", check=False)


def let_go(sha: str) -> None:
    """Free a lock whose run nobody waits for any more. Where branches cannot
    be deleted from here it is moved to master, which ends the run, and
    landing-lock.yml deletes it."""
    if not release(sha):
        git("push", f"--force-with-lease={LOCK}:{sha}", "origin", f"+{MASTER}:{LOCK}", check=False)


def give_up(asked: Request) -> None:
    """Take a request back, and out of the CI run that holds it: the run ends
    and the others in it start another."""
    withdraw(asked)
    holder = remote(LOCK)
    if holder is None:
        return
    online("fetch", "--quiet", "origin", holder)
    if asked.who in riders(holder):
        let_go(holder)


def fetch() -> None:
    online("fetch", "--quiet", "--prune", "origin", "+refs/heads/master:refs/remotes/origin/master",
           f"+{REQUESTS}*:{FETCHED}*")


def on_master() -> dict[tuple[str, ...], str]:
    """The newest commits of master, far more than land while one waits."""
    return identities("-300", MASTER)


def requests() -> list[Request]:
    """The requests on origin as last fetched that have not landed, oldest
    first."""
    there = on_master()
    found = []
    for line in out("for-each-ref", "--format=%(objectname) %(refname)", FETCHED).splitlines():
        sha, ref = line.split()
        asked = Request(REQUESTS + ref.removeprefix(FETCHED), sha)
        if asked.who not in there and not landed(sha):
            found.append(asked)
    return sorted(found, key=lambda r: (int(r.who[5]), r.ref))


def put_on(tip: str, asked: Request) -> str:
    """The commit, or two with a spec, that land a request on `tip`."""
    tree = merged_tree(tip, asked.sha)
    parent = tip
    for spec in asked.specs:
        parent = made_as(spec, merged_tree(tip, spec), tip)
    if tree == out("rev-parse", f"{parent}^{{tree}}"):
        raise Nothing
    return made_as(asked.sha, tree, parent)


def build(base: str, own: Request, waiting: list[Request], failed: list[frozenset]) -> tuple[str, list[Request]]:
    """The commits to check on `base`: this script's request, then what else
    waits and merges. Whoever was in a batch that failed goes into one of at
    most half its size, so the culprit is alone after a few runs, and what
    failed alone goes with nobody."""
    left = {r.who for r in waiting} | {own.who}

    def most(asked: Request) -> int:
        """The largest batch a request may be in."""
        sizes = [0 if len(lot) == 1 else (len(lot & left) + 1) // 2 for lot in failed if asked.who in lot]
        return min(sizes, default=BATCH)

    try:
        tip = put_on(base, own)
    except Conflict as files:
        raise conflict(files) from None
    except Nothing:
        raise Stop(2, "nothing to land: origin/master already holds these changes") from None
    batch, room = [own], most(own)
    for asked in waiting:
        if asked.ref == own.ref or len(batch) >= min(room, most(asked)):
            continue
        try:
            tip = put_on(tip, asked)
        except Conflict:
            say(f"{asked.ref.removeprefix('refs/heads/')} conflicts with this batch and waits for the next")
            continue
        except Nothing:
            continue
        batch.append(asked)
        room = min(room, most(asked))
    return tip, batch


def remote(ref: str) -> str | None:
    """The commit a branch of origin is at, or None where there is none."""
    line = online("ls-remote", "origin", ref)
    return line.split()[0] if line else None


def release(sha: str) -> bool:
    """Delete the lock if it is still at `sha`; whether this call did."""
    return git("push", f"--force-with-lease={LOCK}:{sha}", "origin", f":{LOCK}", check=False).returncode == 0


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


def riders(tip: str) -> frozenset:
    """Who is in the batch whose last commit is `tip`."""
    return frozenset(identities(tip, f"^{MASTER}"))


def failures(env: dict[str, str], waiting: list[Request], known: dict[str, frozenset]) -> list[frozenset]:
    """The batches CI failed that hold a request still waiting and whose
    culprit is not known. `known` keeps what was found, by commit."""
    oldest = min(int(r.who[5]) for r in waiting)
    runs = gh_json(env, "run", "list", "--branch", "ci/landing", "--limit", "40", "--json",
                   "headSha,conclusion,createdAt")
    for run in runs if isinstance(runs, list) else []:
        sha = run.get("headSha")
        if (sha is None or sha in known or run["conclusion"] not in ("failure", "timed_out", "cancelled")
                or dt.datetime.fromisoformat(run["createdAt"].replace("Z", "+00:00")).timestamp() < oldest):
            continue
        # GitHub still hands out a commit that no branch holds any more.
        if git("fetch", "--quiet", "origin", sha, check=False).returncode != 0:
            continue
        _, jobs, failed = verdict(env, sha)
        known[sha] = riders(sha) if broken(jobs, failed) else frozenset()
    names = {r.who for r in waiting}
    # A frozen spec is a commit of its request, not another request.
    specs = {one(spec) for r in waiting for spec in r.specs}
    lots = [lot - specs for lot in known.values()]
    alone = {who for lot in lots if len(lot) == 1 for who in lot}
    return [lot for lot in lots if lot & names and (len(lot) == 1 or not lot & alone)]


@dataclass(frozen=True)
class Run:
    """A CI run that this landing's commit is in."""

    sha: str
    base: str
    batch: frozenset
    mine: bool  # this script started it


def acquire(own: Request, env: dict[str, str], head: str, branch: str, known: dict[str, frozenset]) -> Run | None:
    """Get this landing's commit into a CI run: one that holds it already, or
    one of its own once the lock is free. None when it is on master."""
    waiting_for = None
    refused = 0
    while True:
        fetch()
        base = out("rev-parse", MASTER)
        if own.who in on_master():
            return None
        if out("for-each-ref", "--format=%(objectname)", FETCHED + own.ref.removeprefix(REQUESTS)) != own.sha:
            raise Stop(2, "this landing's request was withdrawn, or replaced by a newer landing of this branch")
        check_local_master(base, head, branch, status_code=2)
        holder = remote(LOCK)
        if holder is not None and not landed(holder):
            online("fetch", "--quiet", "origin", holder)
            lot = riders(holder)
            ci, jobs, failed = verdict(env, holder)
            wrong = bool(known.get(holder)) or broken(jobs, failed)
            if own.who in lot and not wrong:
                return Run(holder, base, lot, mine=False)
            if not wrong and not (ci is not None and ci["left"]):
                if holder != waiting_for:
                    say(f"another thread is landing {holder[:9]}; waiting for it")
                    foresee(own, base, holder)
                    waiting_for = holder
                time.sleep(WAIT_SECONDS)
                continue
            if wrong:
                known[holder] = lot
            say(f"CI failed on {holder[:9]}; taking its place" if wrong
                else f"the thread landing {holder[:9]} is gone; taking its place")
        elif holder is not None:
            say(f"{holder[:9]} has landed and left its lock; taking it")
        waiting = requests()
        sha, batch = build(base, own, waiting, failures(env, [own, *waiting], known))
        # `--force-with-lease=<ref>:` (an empty expected value) lets the push
        # through only if the branch does not exist. A lock left behind is
        # moved, not deleted: not every machine may delete a branch (D142).
        done = git("push", f"--force-with-lease={LOCK}:{holder or ''}", "origin", f"{sha}:{LOCK}", check=False)
        if done.returncode == 0:
            for other in batch[1:]:
                say(f"with it: {other.ref.removeprefix('refs/heads/')}, \"{other.who[-1].splitlines()[0]}\"")
            return Run(sha, base, frozenset(r.who for r in batch), mine=True)
        if remote(LOCK) == holder:
            refused += 1
            if refused == 3:
                raise Stop(2, f"origin refused to move ci/landing to this landing:\n{done.stderr.strip()}")
            time.sleep(POLL_SECONDS)


def foresee(own: Request, base: str, holder: str) -> None:
    """Stop at a conflict with master, and tell of one with what is being
    landed, so that it can be merged before this landing's turn."""
    try:
        put_on(base, own)
    except Conflict as files:
        raise conflict(files) from None
    except Nothing:
        return
    try:
        put_on(holder, own)
    except Conflict as files:
        say(f"this branch conflicts with {holder[:9]}. Once that lands, merge origin/master, resolve and land "
            f"again:\n  {files}")
    except Nothing:
        pass


def conflict(files: Conflict) -> Stop:
    return Stop(2, "the branch conflicts with origin/master; merge origin/master into it, resolve and commit, then "
                   f"land again:\n  {files}")


def verdict(env: dict[str, str], sha: str) -> tuple[dict | None, list[dict], dict[str, str]]:
    """What CI says of `sha` on ci/landing so far: the ci run, None while
    there is none; its jobs; and what failed, each with the gh command that
    prints its log. Of each workflow the newest run counts."""
    runs = gh_json(env, "run", "list", "--commit", sha, "--branch", "ci/landing", "--json",
                   "databaseId,workflowName,status,conclusion,event,updatedAt")
    latest: dict[str, dict] = {}
    for run in runs if isinstance(runs, list) else []:
        known = latest.get(run["workflowName"])
        if run["event"] == "push" and (known is None or run["databaseId"] > known["databaseId"]):
            latest[run["workflowName"]] = run
    ci = latest.pop("ci", None)
    if ci is None:
        return None, [], {}
    view = gh_json(env, "run", "view", str(ci["databaseId"]), "--json", "jobs")
    jobs = view["jobs"] if isinstance(view, dict) else []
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


def watch(env: dict[str, str], run: Run) -> tuple[dict[str, str], bool] | None:
    """Wait until the gate and every other workflow of the push have passed:
    no failures. The first failure ends it, so the next run can start: the
    jobs that failed, and whether that is the commit's doing. None when
    another commit has taken the lock."""
    pushed = time.monotonic()
    while True:
        ci, jobs, failed = verdict(env, run.sha)
        gate = any(j["name"] == "gate" and j["conclusion"] == "success" for j in jobs)
        if ci is not None and gate and ci["others_over"] and not failed:
            for job in jobs:
                if job["name"] in TRIAL_JOBS and job["conclusion"] != "success":
                    say(f"note: the trial job {job['name']} is {job['conclusion'] or job['status']}; "
                        f"it blocks nothing (run {ci['databaseId']})")
            return {}, False
        # Asked after the verdict: taking the lock cancels the run before.
        if remote(LOCK) != run.sha:
            return None
        if failed:
            return failed, broken(jobs, failed)
        if ci is None and time.monotonic() - pushed > RUN_APPEARS_MINUTES * 60:
            raise Stop(1, "no CI run appeared for the push. In a new fork, enable Actions on its Actions tab")
        time.sleep(POLL_SECONDS if run.mine else WAIT_SECONDS)


def push_master(run: Run, head: str, branch: str) -> bool:
    """Local master, then origin's, to a run that passed; whether the run
    still held the lock. Every script that waited for the run does this, and
    the first one's push counts."""
    fetch()
    if landed(run.sha):
        base = out("rev-parse", MASTER)
        update_local_master(base, base, head, branch)
        return True
    if remote(LOCK) != run.sha:
        return False
    old_master, wt = update_local_master(run.sha, run.base, head, branch)
    done = git("push", "origin", "refs/heads/master:refs/heads/master", check=False)
    fetch()
    if done.returncode != 0 and not landed(run.sha):
        rollback_local_master(run.sha, old_master, wt)
        raise Stop(1, f"master moved without this lock, or refused the push; land again:\n{done.stderr.strip()}")
    return True


def free() -> int:
    """Delete the lock if its landing is over: its commit is on master, or CI
    failed on it. landing-lock.yml runs this on GitHub, so a landing frees the
    lock from whatever machine it ran (D142). A commit that passed and is not
    on master yet is still being landed, or its thread died: `stale` judges.
    The requests that have landed or were withdrawn go too (D220)."""
    fetch()
    waiting = {r.ref for r in requests()}
    for line in out("for-each-ref", "--format=%(objectname) %(refname)", FETCHED).splitlines():
        sha, ref = line.split()
        ref = REQUESTS + ref.removeprefix(FETCHED)
        if ref not in waiting:
            gone = git("push", f"--force-with-lease={ref}:{sha}", "origin", f":{ref}", check=False).returncode == 0
            say(f"{ref.removeprefix('refs/heads/')} is over{'' if gone else ', but was not deleted'}")
    holder = remote(LOCK)
    if holder is None:
        say("ci/landing is free")
        return 0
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


def take_back() -> int:
    """Withdraw the landing of the branch checked out here."""
    fetch()
    ref = REQUESTS + (current_branch() or out("rev-parse", "HEAD")[:12])
    there = next((r for r in requests() if r.ref == ref), None)
    if there is None:
        raise Stop(2, f"no landing of {ref.removeprefix(REQUESTS)} is waiting")
    give_up(there)
    say(f"the landing of {ref.removeprefix(REQUESTS)} is withdrawn; its script will stop")
    return 0


def land(args: argparse.Namespace) -> int:
    for message in (args.message, *(args.first[1:] if args.first else ())):
        if not Path(message).is_file() or not Path(message).read_text(encoding="utf-8").strip():
            raise Stop(2, f"{message} is not a commit message file")
    if out("status", "--porcelain", "--untracked-files=no"):
        raise Stop(2, "the worktree has uncommitted changes, which would not land; commit them first")
    env = origin_repo.environment()
    branch = current_branch()
    head = out("rev-parse", "HEAD")
    fetch()
    # What would stop the landing stops it before anything is pushed.
    check_local_master(out("rev-parse", MASTER), head, branch, status_code=2)
    own = request(args, branch, head)
    known: dict[str, frozenset] = {}
    alone, run, failed = True, None, {}
    try:
        while run := acquire(own, env, head, branch, known):
            alone = not run.batch & {r.who for r in requests() if r.ref != own.ref}
            say(f"CI checks {run.sha[:9]} on master {run.base[:9]} in {env['GH_REPO']}")
            failed = {}
            answer = watch(env, run)
            if answer is None:
                say(f"another commit took ci/landing from {run.sha[:9]}; starting over")
                continue
            failed, commits_fault = answer
            if not failed:
                if push_master(run, head, branch):
                    break
                say(f"{run.sha[:9]} passed, but another commit took ci/landing; starting over")
                continue
            logs = "\n  ".join(f"just gh {command}" for command in failed.values())
            what = f"CI failed on {run.sha[:9]}: {', '.join(failed)}. Read:\n  {logs}"
            if alone or not commits_fault:
                raise Stop(1, what)
            known[run.sha] = run.batch
            say(f"{what}\n  It checked several features, so at most half of them go into the next run. If this "
                "one is at fault, run `just land --withdraw`, fix it and land again")
    except BaseException as stop:
        # A run that others are in goes on without this script, unless it was
        # interrupted, which takes this feature out of the run.
        if isinstance(stop, KeyboardInterrupt):
            give_up(own)
        elif alone or run is None:
            withdraw(own)
            # A run that failed goes on for its other jobs' results until
            # the next landing takes its place.
            if run is not None:
                (release if failed else let_go)(run.sha)
        else:
            say("other features are in the same run, so it goes on, and this one with it")
        raise
    if run is None:
        fetch()
        base = out("rev-parse", MASTER)
        update_local_master(base, base, head, branch)
    elif not release(run.sha) and remote(LOCK) == run.sha:
        say("ci/landing was not deleted from here. Leave it: landing-lock.yml deletes it on GitHub once "
            "this commit is on master or its CI run has ended in a failure (D142)")
    git("push", f"--force-with-lease={own.ref}:{own.sha}", "origin", f":{own.ref}", check=False)
    sha = on_master()[own.who]
    copy = remote(f"refs/heads/{branch}") if branch not in ("", "master", "main") else None
    # Origin's copy of the branch goes, if all it holds has landed.
    if copy is not None and git("merge-base", "--is-ancestor", copy, head, check=False).returncode == 0:
        git("push", f"--force-with-lease=refs/heads/{branch}:{copy}", "origin", f":refs/heads/{branch}", check=False)
    say(f"landed {sha} on local master and origin/master")
    say("to install it: just app-install --wait")
    if branch != "master":
        say("to go on in this worktree: git reset --keep origin/master")
    attention.show(env)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(prog="just land", description=(__doc__ or "").splitlines()[0])
    what = ap.add_mutually_exclusive_group(required=True)
    what.add_argument("-F", "--message", metavar="FILE", help="the commit message")
    what.add_argument("--free", action="store_true",
                      help="land nothing; delete ci/landing if its landing is over (landing-lock.yml, D142)")
    what.add_argument("--withdraw", action="store_true",
                      help="take back the landing of this branch that waits or is being checked")
    ap.add_argument("--first", nargs=2, metavar=("REV", "FILE"),
                    help="land this ancestor of HEAD as a commit of its own first (a frozen spec, D71)")
    args = ap.parse_args()
    try:
        return free() if args.free else take_back() if args.withdraw else land(args)
    except Stop as stop:
        print(f"land: {stop}", file=sys.stderr, flush=True)
        return stop.status
    except KeyboardInterrupt:
        return 130


if __name__ == "__main__":
    sys.exit(main())
