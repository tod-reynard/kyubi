# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Land the features that wait in one CI run (D220, D1175; `just land`).

scripts/land.py calls this and holds what it needs of git, GitHub and local
master.

One CI run at a time checks landings, and here it checks every feature that
waits. A landing starts by pushing a request, `land/<branch>`: a commit on HEAD
whose message is the landing's. Whoever finds `ci/landing` free
puts the requests there, one commit each, in the order they came, its own
first and then those that unblock the rest (D336), up to BATCH of them; one
that conflicts with those before it waits for the next run. Each waiting script sees its request in the run and watches it
too, and the first that sees it pass pushes master, so a batch lands although
the machine that started it is gone. When a batch fails, at most half of it
goes into the next run, until the one that fails is alone; that one's script
ends with CI's failure and the rest land. `--withdraw` takes a request back,
out of a run too. A landing whose script was cut off goes on when it is
started again, if neither the branch nor the message changed. One that stops
at a conflict with master leaves its request, whose place the refitted one takes
(D797).

A machine that may push but not delete branches leaves its request, like the
lock, to landing-lock.yml, which runs `land.py --free` on GitHub (D142).
"""

from __future__ import annotations

import argparse
import contextlib
import datetime as dt
import os
import subprocess
import sys
import time
from collections.abc import Callable
from dataclasses import dataclass
from functools import cached_property
from pathlib import Path

import land
import origin_repo

# A landing's request, `land/<branch>`, on origin and as fetched.
REQUESTS = "refs/heads/land/"
FETCHED = "refs/remotes/origin/land/"
# The most requests one CI run checks (D335). More would fail more often, and
# what a failure costs grows with it.
BATCH = 12
# How often a script asks that did not start the run it waits for. GitHub
# answers an account 5000 calls an hour, whatever the number of threads.
WAIT_SECONDS = 60
# How long after a run has passed another script lands it: those whose
# features it holds ask every minute, so theirs are gone by then.
LEFT_MINUTES = 5
# How long a script that finds the lock free goes on merging what it had not
# merged before. A queue of forty takes minutes, in which a script that wants
# fewer features takes the lock, or nothing is checked.
HURRY_SECONDS = 60
# What `put_on` answered, by its two commits, which decide it. Merging a dozen
# requests takes minutes.
SETTLED: dict[tuple[str, str], str | Exception] = {}
# Whether the privacy guard lets a request out, by its commit.
LET_OUT: dict[str, bool] = {}
# The line in a landing's message, with what it repairs, that puts it ahead of
# the others that wait: for a repair of what stops everybody's runs (D336).
UNBLOCKS = "Unblocks-Landings:"
# Who made a commit, when, and its message: what a request and the commit that
# lands it have in common, and nothing else does.
FIELDS = "%H%x01%an%x01%ae%x01%at%x01%cn%x01%ce%x01%ct%x01%B"


class Nothing(Exception):
    """A request whose changes are there already."""


def identities(*revisions: str) -> dict[tuple[str, ...], str]:
    """The commits of a range, by who made each, when, and its message."""
    found = {}
    for record in land.git("log", "-z", f"--format={FIELDS}", *revisions).stdout.split("\0"):
        if record.strip():
            sha, *who, message = record.split("\1", 7)
            found[(*who, message.strip())] = sha
    return found


def one(sha: str) -> tuple[str, ...]:
    return next(iter(identities("-1", sha)))


def commit_tree(tree: str, parents: list[str], message: str, **env: str) -> str:
    """A commit in the object database alone. Its message goes to git as
    bytes, since Windows would turn a text's line ends into its own."""
    done = subprocess.run(["git", "commit-tree", tree, *(a for p in parents for a in ("-p", p)), "-F", "-"],
                          cwd=land.ROOT, input=f"{message}\n".encode(), capture_output=True, env={**os.environ, "TZ": "UTC", **env})
    if done.returncode != 0:
        raise land.Stop(2, f"git commit-tree failed: {done.stderr.decode(errors='replace').strip()}")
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
    """A feature that waits to land: a commit with the message it is to land
    with, whose parents are the branch's head and, for a spec that lands first,
    a commit of the spec's tree with its message. The request holds no files,
    so no workflow of the branch runs for the push."""

    ref: str
    sha: str

    @cached_property
    def who(self) -> tuple[str, ...]:
        return one(self.sha)

    @cached_property
    def parents(self) -> list[str]:
        return land.out("rev-list", "--parents", "-1", self.sha).split()[1:]

    @property
    def head(self) -> str:
        """The commit whose changes are to land."""
        return self.parents[0]

    @property
    def specs(self) -> list[str]:
        """The commit of a spec that lands first, or none."""
        return self.parents[1:]

    @property
    def unblocks(self) -> bool:
        """Whether its message says, and of what, that it unblocks the rest."""
        last = self.who[-1].strip().split("\n\n")[-1].splitlines()
        return any(line.startswith(UNBLOCKS) and line.removeprefix(UNBLOCKS).strip() for line in last)


def request(args: argparse.Namespace, branch: str, head: str) -> Request:
    """This landing's request, pushed to origin. One that asks for the same
    is taken up again: its script was cut off. One that is replaced while it
    waits leaves its place in the line to the new one, so that fixing a clash
    with a feature ahead does not send a feature to the end each time."""
    ref = REQUESTS + (branch or head[:12])
    message = Path(args.message).read_text(encoding="utf-8").strip()
    parents, wanted = [head], [(head, message)]
    if args.first:
        rev, file = args.first
        first = land.out("rev-parse", "--verify", f"{rev}^{{commit}}")
        if land.git("merge-base", "--is-ancestor", first, head, check=False).returncode != 0:
            raise land.Stop(2, f"--first {rev} is not an ancestor of HEAD")
        wanted.append((first, Path(file).read_text(encoding="utf-8").strip()))
    there = land.remote(ref)
    place = {}
    if there is not None:
        land.online("fetch", "--quiet", "origin", there)
        old = land.out("rev-list", "--parents", "-1", there).split()
        asks = [(old[1], land.out("log", "-1", "--format=%B", there))] if len(old) > 1 else []
        asks += [(land.out("rev-parse", f"{spec}^"), land.out("log", "-1", "--format=%B", spec)) for spec in old[2:]]
        if asks == wanted:
            land.say("going on with the request made before")
            return Request(ref, there)
        waited = one(there)
        if waited not in on_master() and not land.landed(there):
            place = {"GIT_COMMITTER_DATE": f"@{waited[5]} +0000"}
    if args.first:
        first, text = wanted[1]
        parents.append(commit_tree(f"{first}^{{tree}}", [first], text))
    nothing = land.git("mktree", input="").stdout.strip()
    sha = commit_tree(nothing, parents, message, **place)
    done = land.git("push", f"--force-with-lease={ref}:{there or ''}", "origin", f"{sha}:{ref}", check=False)
    if done.returncode != 0:
        raise land.Stop(2, "origin refused the push. In a clone of a repository you cannot push to, fork it "
                      f"and make the fork your origin:\n{done.stderr.strip()}")
    return Request(ref, sha)


def withdraw(asked: Request) -> None:
    """Take a request back. Where branches cannot be deleted from here it is
    moved to master, where landing-lock.yml finds nothing left to land. No
    push here names its commit with a `+`, which would overrule the lease."""
    if land.git("push", f"--force-with-lease={asked.ref}:{asked.sha}", "origin", f":{asked.ref}",
           check=False).returncode != 0:
        land.git("push", f"--force-with-lease={asked.ref}:{asked.sha}", "origin",
                 f"{land.MASTER}:{asked.ref}", check=False)


def let_go(sha: str) -> None:
    """Free a lock whose run nobody waits for any more, and end the run. Where
    branches cannot be deleted from here the lock is moved to master, and
    landing-lock.yml deletes it."""
    if land.release(sha) or land.git("push", f"--force-with-lease={land.LOCK}:{sha}", "origin",
                                     f"{land.MASTER}:{land.LOCK}", check=False).returncode == 0:
        land.end_run(origin_repo.environment(), sha)


def give_up(asked: Request) -> None:
    """Take a request back, and out of the CI run that holds it: the run ends
    and the others in it start another."""
    withdraw(asked)
    holder = land.remote(land.LOCK)
    if holder is None:
        return
    land.online("fetch", "--quiet", "origin", holder)
    if asked.who in riders(holder):
        let_go(holder)


def fetch() -> None:
    land.online("fetch", "--quiet", "--prune", "origin", "+refs/heads/master:refs/remotes/origin/master",
           f"+{REQUESTS}*:{FETCHED}*")


def on_master() -> dict[tuple[str, ...], str]:
    """The newest commits of master, far more than land while one waits."""
    return identities("-300", land.MASTER)


def requests() -> list[Request]:
    """The requests on origin as last fetched that have not landed: what
    unblocks the rest, then the oldest first."""
    there = on_master()
    lines = land.out("for-each-ref", "--format=%(objectname) %(refname)", f"--no-merged={land.MASTER}", FETCHED)
    refs = [line.split() for line in lines.splitlines()]
    # All at once: a script that finds the lock free is in a hurry.
    whose = {sha: who for who, sha in identities("--no-walk", *(sha for sha, _ in refs)).items()} if refs else {}
    found = []
    for sha, ref in refs:
        asked = Request(REQUESTS + ref.removeprefix(FETCHED), sha)
        if sha in whose:
            asked.__dict__["who"] = whose[sha]
        if asked.who not in there:
            found.append(asked)
    return sorted(found, key=lambda r: (not r.unblocks, int(r.who[5]), r.ref))


def put_on(tip: str, asked: Request) -> str:
    """The commit, or two with a spec, that land a request on `tip`."""
    key = (land.out("rev-parse", tip), asked.sha)
    if key not in SETTLED:
        try:
            SETTLED[key] = merged(key[0], asked)
        except (Nothing, land.Conflict) as why:
            SETTLED[key] = why
    answer = SETTLED[key]
    if isinstance(answer, Exception):
        raise answer
    return answer


def merged(tip: str, asked: Request) -> str:
    """`put_on` for a pair it has not seen."""
    tree = land.merged_tree(tip, asked.head)
    parent = tip
    for spec in asked.specs:
        parent = made_as(spec, land.merged_tree(tip, spec), tip)
    if tree == land.out("rev-parse", f"{parent}^{{tree}}"):
        raise Nothing
    return made_as(asked.sha, tree, parent)


def merges(base: str, tip: str, asked: Request) -> str:
    """`put_on` for the next of a batch on `base`. One that conflicts is tried
    on `base` alone too, and if it conflicts there it is not merged again
    when the batch before it changes, which it does with every request."""
    why = SETTLED.get((base, asked.sha))
    if isinstance(why, land.Conflict):
        raise why
    try:
        return put_on(tip, asked)
    except land.Conflict:
        with contextlib.suppress(Nothing, land.Conflict):
            put_on(base, asked)
        raise


def build(base: str, own: Request, waiting: list[Request], failed: list[frozenset],
          say: Callable[[str], None] = land.say, seconds: float | None = None) -> tuple[str, list[Request]]:
    """The commits to check on `base`: this script's request, then what else
    waits and merges. Whoever was in a batch that failed goes into one of at
    most half its size, so the culprit is alone after a few runs, and what
    failed alone goes with nobody. After `seconds`, only what was merged
    before still goes in."""
    end = None if seconds is None else time.monotonic() + seconds
    left = {r.who for r in waiting} | {own.who}

    def most(asked: Request) -> int:
        """The largest batch a request may be in."""
        sizes = [0 if len(lot) == 1 else (len(lot & left) + 1) // 2 for lot in failed if asked.who in lot]
        return min(sizes, default=BATCH)

    try:
        tip = put_on(base, own)
    except Nothing:
        raise land.Stop(2, "nothing to land: origin/master already holds these changes") from None
    batch, room = [own], most(own)
    for asked in waiting:
        if asked.ref == own.ref or len(batch) >= min(room, most(asked)):
            continue
        if end is not None and time.monotonic() > end and (tip, asked.sha) not in SETTLED:
            continue
        try:
            after = merges(base, tip, asked)
            if not may_go(asked, tip, after):
                say(f"{asked.ref.removeprefix('refs/heads/')} holds what the privacy guard refuses and is left out. "
                    "Whose it is: merge origin/master, take it out and land again")
                continue
            tip = after
        except land.Conflict:
            say(f"{asked.ref.removeprefix('refs/heads/')} conflicts with this batch and waits for the next")
            continue
        except Nothing:
            continue
        batch.append(asked)
        room = min(room, most(asked))
    return tip, batch


def may_go(asked: Request, before: str, after: str) -> bool:
    """Whether the guard lets a request's commits out. One from a clone with an
    older guard would have this clone's hook refuse the whole batch."""
    if asked.sha not in LET_OUT:
        done = subprocess.run([sys.executable, "-B", str(land.GUARD), "commits", after, before], cwd=land.ROOT, capture_output=True)
        LET_OUT[asked.sha] = done.returncode == 0
    return LET_OUT[asked.sha]


def riders(tip: str) -> frozenset:
    """Who is in the batch whose last commit is `tip`."""
    return frozenset(identities(tip, f"^{land.MASTER}"))


def failures(env: dict[str, str], waiting: list[Request], known: dict[str, frozenset]) -> list[frozenset]:
    """The batches CI failed that hold a request still waiting and whose
    culprit is not known. `known` keeps what was found, by commit."""
    oldest = min(int(r.who[5]) for r in waiting)
    runs = land.gh_json(env, "run", "list", "--branch", "ci/landing", "--limit", "40", "--json",
                   "headSha,conclusion,createdAt")
    for run in runs if isinstance(runs, list) else []:
        sha = run.get("headSha")
        if (sha is None or sha in known or run["conclusion"] not in ("failure", "timed_out", "cancelled")
                or dt.datetime.fromisoformat(run["createdAt"].replace("Z", "+00:00")).timestamp() < oldest):
            continue
        # GitHub still hands out a commit that no branch holds any more.
        if land.git("fetch", "--quiet", "origin", sha, check=False).returncode != 0:
            continue
        try:
            _, jobs, failed = land.asked(env, sha)
        except land.Unanswered:
            # Asked again the next time, or its culprit would be forgotten.
            continue
        known[sha] = riders(sha) if land.broken(jobs, failed) else frozenset()
    names = {r.who for r in waiting}
    # A frozen spec is a commit of its request, not another request.
    specs = {one(spec) for r in waiting for spec in r.specs}
    lots = [lot - specs for lot in known.values()]
    alone = {who for lot in lots if len(lot) == 1 for who in lot}
    # What neither waits nor landed was taken back, most likely as the culprit.
    there = names | on_master().keys()
    return [lot for lot in lots if lot & names and lot <= there and (len(lot) == 1 or not lot & alone)]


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
    prepared = None
    refused = 0
    while True:
        fetch()
        base = land.out("rev-parse", land.MASTER)
        if own.who in on_master():
            return None
        if land.out("for-each-ref", "--format=%(objectname)", FETCHED + own.ref.removeprefix(REQUESTS)) != own.sha:
            raise land.Stop(2, "this landing's request was withdrawn, or replaced by a newer landing of this branch")
        land.check_local_master(base, head, branch, status_code=2)
        holder = land.remote(land.LOCK)
        if holder is not None and not land.landed(holder):
            land.online("fetch", "--quiet", "origin", holder)
            lot = riders(holder)
            ci, jobs, failed = land.verdict(env, holder)
            wrong = bool(known.get(holder)) or land.broken(jobs, failed)
            if own.who in lot and not wrong:
                return Run(holder, base, lot, mine=False)
            if (passed(ci, jobs, failed) and land.age_minutes(ci["updatedAt"]) > LEFT_MINUTES
                    and one(holder) in {r.who for r in requests()}
                    and land.git("merge-base", "--is-ancestor", base, holder, check=False).returncode == 0):
                land.say(f"{holder[:9]} passed, but the threads landing it are gone; landing it for them")
                push_master(Run(holder, base, lot, mine=False), head, branch)
                continue
            if not wrong and not (ci is not None and ci["left"]):
                if holder != waiting_for:
                    land.say(f"another thread is landing {holder[:9]}; waiting for it")
                    foresee(own, base, holder)
                    waiting_for = holder
                there = (holder, requests())
                if there != prepared:
                    begun = time.monotonic()
                    foresee_batch(own, holder, there[1], failures(env, [own, *there[1]], known))
                    # The rest after another look at the lock.
                    prepared = there if time.monotonic() - begun < HURRY_SECONDS else None
                time.sleep(WAIT_SECONDS)
                continue
            if wrong:
                known[holder] = lot
            land.say(f"CI failed on {holder[:9]}; taking its place" if wrong
                else f"the thread landing {holder[:9]} is gone; taking its place")
        elif holder is not None:
            land.say(f"{holder[:9]} has landed and left its lock; taking it")
        waiting = requests()
        sha, batch = build(base, own, waiting, failures(env, [own, *waiting], known), seconds=HURRY_SECONDS)
        # `--force-with-lease=<ref>:` (an empty expected value) lets the push
        # through only if the branch does not exist. A lock left behind is
        # moved, not deleted: not every machine may delete a branch (D142).
        # GitHub deletes it too, often while this script merges. Then the
        # commit is as good for the free lock, if master is where it was.
        left = [holder] if holder is None else [holder, None]
        for old in left:
            if old != holder and (land.remote(land.LOCK) or land.remote("refs/heads/master") != base):
                break
            done = land.git("push", f"--force-with-lease={land.LOCK}:{old or ''}", "origin", f"{sha}:{land.LOCK}",
                            check=False)
            if done.returncode == 0:
                break
        if done.returncode == 0:
            if holder is not None:
                land.end_run(env, holder)
            for other in batch[1:]:
                land.say(f"with it: {other.ref.removeprefix('refs/heads/')}, \"{other.who[-1].splitlines()[0]}\"")
            return Run(sha, base, frozenset(r.who for r in batch), mine=True)
        if land.remote(land.LOCK) == holder:
            refused += 1
            if refused == 3:
                raise land.Stop(2, f"origin refused to move ci/landing to this landing:\n{done.stderr.strip()}")
            time.sleep(land.POLL_SECONDS)


def foresee(own: Request, base: str, holder: str) -> None:
    """Stop at a conflict with master, and tell of one with what is being
    landed, so that it can be merged before this landing's turn."""
    try:
        put_on(base, own)
    except Nothing:
        return
    try:
        put_on(holder, own)
    except land.Conflict as conflict:
        land.say(f"this branch conflicts with {holder[:9]}. Once that lands, merge origin/master, resolve and land "
                 f"again:\n  {conflict.files}")
    except Nothing:
        pass


def foresee_batch(own: Request, holder: str, waiting: list[Request], failed: list[frozenset]) -> None:
    """Merge the next batch while the run before it is checked, for `put_on`
    to remember, so that the next run starts as soon as that one lands."""
    try:
        build(holder, own, waiting, failed, say=lambda _: None, seconds=HURRY_SECONDS)
    except (land.Conflict, land.Stop):
        pass


def passed(ci: dict | None, jobs: list[dict], failed: dict[str, str]) -> bool:
    """Whether the gate and every other workflow of a push have passed."""
    gate = any(j["name"] == "gate" and j["conclusion"] == "success" for j in jobs)
    return ci is not None and gate and ci["others_over"] and not failed


def watch(env: dict[str, str], run: Run) -> tuple[dict[str, str], bool] | None:
    """Wait until the gate and every other workflow of the push have passed:
    no failures. The first failure ends it, so the next run can start: the
    jobs that failed, and whether that is the commit's doing. None when
    another commit has taken the lock."""
    patience = land.Patience()
    while True:
        ci, jobs, failed = patience.verdict(env, run.sha)
        if passed(ci, jobs, failed):
            for job in jobs:
                if job["name"] in land.TRIAL_JOBS and job["conclusion"] != "success":
                    land.say(f"note: the trial job {job['name']} is {job['conclusion'] or job['status']}; "
                             f"it blocks nothing (run {ci['databaseId']})")
            return {}, False
        # Asked after the verdict: taking the lock cancels the run before.
        if land.remote(land.LOCK) != run.sha:
            return None
        if failed:
            return failed, land.broken(jobs, failed)
        time.sleep(land.POLL_SECONDS if run.mine else WAIT_SECONDS)


def push_master(run: Run, head: str, branch: str) -> bool:
    """Local master, then origin's, to a run that passed; whether the run
    still held the lock. Every script that waited for the run does this, and
    the first one's push counts."""
    fetch()
    if land.landed(run.sha):
        base = land.out("rev-parse", land.MASTER)
        land.update_local_master(base, base, head, branch)
        return True
    if land.remote(land.LOCK) != run.sha:
        return False
    old_master, wt = land.update_local_master(run.sha, run.base, head, branch)
    done = land.git("push", "origin", "refs/heads/master:refs/heads/master", check=False)
    fetch()
    if done.returncode != 0 and not land.landed(run.sha):
        land.rollback_local_master(run.sha, old_master, wt)
        raise land.Stop(1, f"master moved without this lock, or refused the push; land again:\n{done.stderr.strip()}")
    return True


def free() -> None:
    """Delete the requests that have landed or were withdrawn, for
    landing-lock.yml on GitHub, as land.free() does the lock."""
    fetch()
    waiting = {r.ref for r in requests()}
    for line in land.out("for-each-ref", "--format=%(objectname) %(refname)", FETCHED).splitlines():
        sha, ref = line.split()
        ref = REQUESTS + ref.removeprefix(FETCHED)
        if ref not in waiting:
            gone = land.git("push", f"--force-with-lease={ref}:{sha}", "origin", f":{ref}", check=False).returncode == 0
            land.say(f"{ref.removeprefix('refs/heads/')} is over{'' if gone else ', but was not deleted'}")


def take_back() -> int:
    """Withdraw the landing of the branch checked out here."""
    fetch()
    ref = REQUESTS + (land.current_branch() or land.out("rev-parse", "HEAD")[:12])
    there = next((r for r in requests() if r.ref == ref), None)
    if there is None:
        raise land.Stop(2, f"no landing of {ref.removeprefix(REQUESTS)} is waiting")
    give_up(there)
    land.say(f"the landing of {ref.removeprefix(REQUESTS)} is withdrawn; its script will stop")
    return 0


def land_feature(args: argparse.Namespace) -> int:
    """Land HEAD, with the other features that wait."""
    env, branch, head = land.prepare(args)
    fetch()
    # What would stop the landing stops it before anything is pushed.
    land.check_local_master(land.out("rev-parse", land.MASTER), head, branch, status_code=2)
    own = request(args, branch, head)
    known: dict[str, frozenset] = {}
    failed: dict[str, str] = {}
    try:
        while True:
            # Until it is in a run again, nobody else depends on this script.
            alone, run = True, None
            run = acquire(own, env, head, branch, known)
            if run is None:
                break
            alone = not run.batch & {r.who for r in requests() if r.ref != own.ref}
            land.say(f"CI checks {run.sha[:9]} on master {run.base[:9]} in {env['GH_REPO']}")
            failed = {}
            answer = watch(env, run)
            if answer is None:
                land.say(f"another commit took ci/landing from {run.sha[:9]}; starting over")
                continue
            failed, commits_fault = answer
            if not failed:
                if push_master(run, head, branch):
                    break
                land.say(f"{run.sha[:9]} passed, but another commit took ci/landing; starting over")
                continue
            logs = "\n  ".join(f"just gh {command}" for command in failed.values())
            what = f"CI failed on {run.sha[:9]}: {', '.join(failed)}. Read:\n  {logs}"
            if alone or not commits_fault:
                raise land.Stop(1, what)
            known[run.sha] = run.batch
            land.say(f"{what}\n  It checked several features, so at most half of them go into the next run. If this "
                     "one is at fault, run `just land --withdraw`, fix it and land again")
    except BaseException as stop:
        # A run that others are in goes on without this script, unless it was
        # interrupted, which takes this feature out of the run.
        if isinstance(stop, KeyboardInterrupt):
            give_up(own)
        elif isinstance(stop, land.Conflict):
            # The refitted feature takes this request's place (D797).
            name = own.ref.removeprefix(REQUESTS)
            land.say("the request stays, and what "
                     + ("this branch" if branch else f"a branch called {name}")
                     + " asks to land next takes its place in the line; `just land --withdraw` gives it up")
        elif alone or run is None:
            withdraw(own)
            # A run that failed goes on for its other jobs' results until
            # the next landing takes its place.
            if run is not None:
                (land.release if failed else let_go)(run.sha)
        else:
            land.say("other features are in the same run, so it goes on, and this one with it")
        raise
    if run is None:
        fetch()
        base = land.out("rev-parse", land.MASTER)
        land.update_local_master(base, base, head, branch)
    elif not land.release(run.sha) and land.remote(land.LOCK) == run.sha:
        land.say("ci/landing was not deleted from here. Leave it: landing-lock.yml deletes it on GitHub once "
                 "this commit is on master or its CI run has ended in a failure (D142)")
    land.git("push", f"--force-with-lease={own.ref}:{own.sha}", "origin", f":{own.ref}", check=False)
    land.finish(on_master()[own.who], env, head, branch)
    return 0
