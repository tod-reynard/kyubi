# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Test `just land` and `just app-install` without GitHub (D93).

    uv run --no-project python scripts/land-test.py   (`just land-test`)

scripts/land.py runs against a bare git repository in a temporary directory,
with gh's answers made up here: a landing is one commit on the latest master
with the branch's changes merged, CI's failure lands nothing, the lock is
free afterwards either way, a second thread waits for the first and a dead
thread's lock is taken over, a machine that may not delete branches leaves the
lock to the workflow that may, a conflict stops before anything lands, and
a frozen spec lands as a commit of its own. Features that wait land with one
run, a batch that fails is split until its culprit is alone, and additions
both sides made to a record are merged (D220, D221). scripts/app-install.py installs,
replaces and rolls back made-up files in a temporary directory.
scripts/origin_repo.py reads the forms a remote's URL takes.
scripts/attention.py lists a workflow by its newest verdict. Standard library
and git only.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import contextlib
import hashlib
import importlib.util
import io
import multiprocessing
import os
import re
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from datetime import datetime, timedelta, timezone
from pathlib import Path

sys.dont_write_bytecode = True
os.environ["TZ"] = "UTC"  # Another zone is refused (D1402).
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
# A cloud machine has git put the privacy guard in every new repository
# (scripts/cloud.sh); these are for a moment and commit much.
os.environ["GIT_TEMPLATE_DIR"] = ""

import attention  # noqa: E402
import land  # noqa: E402
import land_together  # noqa: E402
import merge_records  # noqa: E402
import origin_repo  # noqa: E402
import start_checks  # noqa: E402

spec = importlib.util.spec_from_file_location("app_install", HERE / "app-install.py")
assert spec is not None and spec.loader is not None
app = importlib.util.module_from_spec(spec)
spec.loader.exec_module(app)

failures: list[str] = []


def expect(label: str, got: object, want: object) -> None:
    if got == want:
        print(f"land-test: ok: {label}")
    else:
        failures.append(f"{label}: got {got!r}, expected {want!r}")


class Sandbox:
    """A bare origin, the clone that lands, and gh's made-up answers."""

    def __init__(self, tmp: Path) -> None:
        self.origin, self.clone, self.tmp = tmp / "origin.git", tmp / "clone", tmp
        self.conclusion = "success"
        self.holder_gone = False
        # A commit fails if this says so of its tree's files.
        self.bad = lambda _files: False
        self.checked: list[str] = []
        self.clock = 1_700_000_000
        self.on_wait = lambda: None
        self.other_runs: list[dict] = []
        # The runs a script ended by force.
        self.ended: list[str] = []
        subprocess.run(["git", "init", "-q", "--bare", "-b", "master", str(self.origin)], check=True)
        subprocess.run(["git", "init", "-q", "-b", "master", str(self.clone)], check=True)
        for key, value in (("user.name", "test"), ("user.email", "test@example.invalid"),
                           ("core.autocrlf", "false"), ("commit.gpgsign", "false")):
            self.git("config", key, value)
        self.git("remote", "add", "origin", str(self.origin))
        self.commit("base", a="one\n")
        self.git("push", "-q", "origin", "master")
        self.git("checkout", "-q", "-b", "t3/work")
        (tmp / "message").write_text("Land the feature\n", encoding="utf-8")
        (tmp / "spec").write_text("Freeze the spec\n", encoding="utf-8")

    def git(self, *args: str) -> str:
        return subprocess.run(["git", *args], cwd=self.clone, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, subject: str, **files: str) -> str:
        for name, text in files.items():
            (self.clone / name).write_text(text, encoding="utf-8", newline="\n")
            self.git("add", name)
        self.git("commit", "-q", "-m", subject)
        return self.git("rev-parse", "HEAD")

    def locked(self) -> str:
        """The lock, held with a commit that is not on master."""
        sha = self.commit("theirs", c="theirs\n")
        self.git("push", "-q", "origin", f"HEAD:{land.LOCK}")
        self.git("reset", "-q", "--hard", "HEAD^")
        return sha

    def move_master(self, **files: str) -> None:
        """Another thread's commit on origin's master."""
        self.git("fetch", "-q", "origin", "master")
        self.git("checkout", "-q", "--detach", "FETCH_HEAD")
        self.commit("someone else", **files)
        self.git("push", "-q", "origin", "HEAD:master")
        self.git("checkout", "-q", "t3/work")

    def remote(self, ref: str) -> str:
        return self.git("ls-remote", "origin", ref).split("\t")[0]

    def judged(self, sha: str) -> str:
        """What CI says of a commit."""
        return "failure" if self.bad(self.git("ls-tree", "--name-only", sha).split()) else self.conclusion

    def gh(self, _env: object, *args: str) -> object:
        if args[0] == "api":
            self.ended.append(args[1])
            return {}
        if args[:2] == ("run", "view"):
            conclusion = self.judged(self.checked[-1])
            return {"jobs": [{"databaseId": 2, "name": "gate", "conclusion": conclusion, "status": "completed"},
                             {"databaseId": 3, "name": "gui-windows", "conclusion": "failure", "status": "completed"}]}
        if "--commit" not in args:
            return [{"headSha": sha, "conclusion": "failure", "createdAt": "2999-01-01T00:00:00Z"}
                    for sha in dict.fromkeys(self.checked)]
        sha = args[args.index("--commit") + 1]
        self.checked.append(sha)
        stamp = "2026-01-01T00:00:00Z" if self.holder_gone else "2999-01-01T00:00:00Z"
        return [{"databaseId": 1, "workflowName": "ci", "status": "completed", "updatedAt": stamp,
                 "conclusion": self.judged(sha), "event": "push"}, *self.other_runs]

    @contextlib.contextmanager
    def second(self):
        """A second of its own for what is asked for in it. Requests land in
        the order of their seconds, and the second tells two landings with one
        message apart, which a fast machine would make in the same one."""
        self.clock += 1
        os.environ["GIT_COMMITTER_DATE"] = os.environ["GIT_AUTHOR_DATE"] = f"@{self.clock} +0000"
        try:
            yield
        finally:
            del os.environ["GIT_COMMITTER_DATE"], os.environ["GIT_AUTHOR_DATE"]

    def ask(self, name: str, message: str = "", **files: str) -> str:
        """A feature of another thread that waits: its request on origin."""
        self.git("checkout", "-q", "-b", f"t3/{name}", "master")
        self.commit(f"work on {name}", **files)
        file = self.tmp / f"message-{name}"
        file.write_text(message or f"Land {name}\n", encoding="utf-8")
        land.ROOT = self.clone
        with contextlib.redirect_stdout(io.StringIO()), self.second():
            asked = land_together.request(argparse.Namespace(message=str(file), first=None), f"t3/{name}",
                                 self.git("rev-parse", "HEAD"))
        self.git("checkout", "-q", "t3/work")
        return asked.sha

    def waiting(self) -> list[str]:
        """The branches with a request on origin."""
        lines = self.git("ls-remote", "origin", f"{land_together.REQUESTS}*").splitlines()
        return sorted(line.split("\t")[1].removeprefix(land_together.REQUESTS) for line in lines)

    def land(self, first: str | None = None, root: Path | None = None) -> tuple[int, str]:
        land.ROOT = root or self.clone
        land.gh_json = self.gh
        attention.show = lambda _env: print("attention shown")
        land.time.sleep = lambda _seconds: self.on_wait()
        origin_repo.environment = lambda: {"GH_REPO": "owner/name"}
        sys.argv = ["land", "-F", str(self.tmp / "message"), *(("--first", first, str(self.tmp / "spec")) if first else ())]
        text = io.StringIO()
        with contextlib.redirect_stdout(text), contextlib.redirect_stderr(text), self.second():
            return land.main(), text.getvalue()


@contextlib.contextmanager
def sandbox():
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        # Two sandboxes can hold commits of the same name.
        land_together.SETTLED.clear()
        yield Sandbox(Path(tmp))


def test_a_session_link_stays_out() -> None:
    with sandbox() as box:
        box.commit("step one", b="b1\n")
        before = box.git("ls-remote", "origin")
        for line in ("Claude-Session: https://claude.ai/code/session_x", "See https://claude.ai/code/session_x."):
            (box.tmp / "message").write_text(f"Land the feature\n\n{line}\n", encoding="utf-8")
            status, report = box.land()
            expect("a message with a session link does not land", (status, "account" in report), (2, True))
        expect("and nothing was pushed", box.git("ls-remote", "origin"), before)


def test_a_threads_name_stays_out() -> None:
    with sandbox() as box:
        box.git("checkout", "-q", "-b", "claude/project-" + "thread-a1b2c3")
        box.commit("step one", b="b1\n")
        before = box.git("ls-remote", "origin")
        status, report = box.land()
        expect("a branch with a Claude thread's name does not land", (status, "git branch -m" in report), (2, True))
        expect("and its name is not pushed", box.git("ls-remote", "origin"), before)


def test_what_the_guard_refuses_stays_behind() -> None:
    """A request from a clone with an older guard would have the hook of
    whoever lands refuse the whole batch."""
    with sandbox() as box:
        box.ask("two", "Land two\n\nMerge branch 'claude/brave-noether-" + "2MaZ1'\n", c="c\n")
        box.commit("step one", b="b1\n")
        status, report = box.land()
        expect("a landing goes without a request the guard refuses",
               (status, "land/t3/two holds what the privacy guard refuses" in report, box.waiting()), (0, True, ["t3/two"]))


def test_landing() -> None:
    with sandbox() as box:
        box.commit("step one", b="b1\n")
        box.commit("step two", b="b2\n")
        box.git("push", "-q", "origin", "t3/work")
        head = box.git("rev-parse", "HEAD")
        box.move_master(c="theirs\n")
        before = box.remote("refs/heads/master")
        status, report = box.land()
        box.git("fetch", "-q", "origin")
        expect("a feature lands", status, 0)
        expect("local master moves to the landed commit",
               box.git("rev-parse", "master"), box.git("rev-parse", "origin/master"))
        expect("and what is open on master is listed", "attention shown" in report, True)
        expect("as one commit on the master that moved", box.git("rev-parse", "origin/master^"), before)
        expect("with its own message", box.git("log", "-1", "--format=%B", "origin/master"), "Land the feature")
        expect("holding its last state and the other thread's", (
            box.git("show", "origin/master:b"), box.git("show", "origin/master:c")), ("b2", "theirs"))
        expect("the lock is free again", box.remote(land.LOCK), "")
        expect("the branch's copy on origin is gone", box.remote("refs/heads/t3/work"), "")
        expect("the worktree has not moved", box.git("rev-parse", "HEAD"), head)
        expect("a failed trial job is only noted", "gui-windows is failure" in report, True)
        expect("and so is its request", box.waiting(), [])
        expect("landing it again has nothing to land", box.land()[0], 2)
        expect("and leaves no request", box.waiting(), [])


def test_failure() -> None:
    with sandbox() as box:
        box.commit("broken", b="b\n")
        before = box.remote("refs/heads/master")
        box.conclusion = "failure"
        status, report = box.land()
        expect("a failed gate fails the landing", (status, "gate" in report), (1, True))
        expect("leaves master alone", box.remote("refs/heads/master"), before)
        expect("and frees the lock", box.remote(land.LOCK), "")


def test_unanswered() -> None:
    """GitHub's answers run out while CI checks a feature (B689)."""

    def landing(silent: object, runs: object = None) -> tuple[int, str, float, bool]:
        """A landing whose CI takes three hours, with a clock that only its
        waits move. `silent(call, minutes)` says which of gh's calls fail."""
        with sandbox() as box:
            box.commit("mine", b="b\n")
            box.conclusion = ""
            now, real, judge = [0.0], land.time.monotonic, box.gh
            minutes = lambda: now[0] / 60

            def on_wait() -> None:
                now[0] += 300
                if minutes() >= 180:
                    box.conclusion = "success"

            def gh(env: object, *args: str) -> object:
                if silent(args[:2], minutes()):
                    return None
                return runs if args[:2] == ("run", "list") and runs is not None else judge(env, *args)

            box.on_wait, box.gh, land.time.monotonic = on_wait, gh, lambda: now[0]  # type: ignore[method-assign]
            try:
                status, report = box.land()
            finally:
                land.time.monotonic = real
            box.git("fetch", "-q", "origin")
            subject = box.git("log", "-1", "--format=%s", "origin/master")
            return status, report, minutes(), subject == "Land the feature"

    for what, call in (("the list of runs", ("run", "list")), ("the run's jobs", ("run", "view"))):
        status, _, _, there = landing(lambda args, at, call=call: args == call and at == 30)
        expect(f"one failed question for {what} does not end a landing", (status, there), (0, True))
    status, _, _, there = landing(lambda _args, at: at < 60)
    expect("nor does an hour without an answer from the start", (status, there), (0, True))
    status, _, _, there = landing(lambda _args, at: 20 <= at < 80 or 90 <= at < 150)
    expect("nor do two such hours with an answer between", (status, there), (0, True))
    status, report, after, there = landing(lambda _args, at: at >= 20)
    expect("a GitHub that never answers again does, and is named", (
        status, "GitHub has answered nothing" in report, "no CI run appeared" in report, 90 <= after <= 100, there),
        (1, True, False, True, False))
    status, report, after, there = landing(lambda _args, _at: False, runs=[])
    expect("a push without a run still does", (
        status, "no CI run appeared" in report, after <= 15, there), (1, True, True, False))
    status, report, after, there = landing(lambda _args, at: at < 30, runs=[])
    expect("counted from GitHub's first answer", (
        status, "no CI run appeared" in report, 39 <= after <= 45, there), (1, True, True, False))


def test_forgotten_failure() -> None:
    """A run whose verdict GitHub does not give is asked about again: its
    culprit would be forgotten (B689)."""
    with sandbox() as box:
        box.ask("two", c="c\n")
        box.commit("mine", b="b\n")
        land.ROOT = box.clone
        land_together.fetch()
        waiting = land_together.requests()
        tip = land_together.put_on(land.MASTER, waiting[0])
        box.git("push", "-q", "origin", f"{tip}:refs/heads/tried")
        box.checked, box.conclusion = [tip], "failure"
        known: dict[str, frozenset] = {}
        with contextlib.redirect_stdout(io.StringIO()):
            land.gh_json = lambda env, *args: None if "--commit" in args else box.gh(env, *args)
            silent = land_together.failures({}, waiting, known)
            land.gh_json = box.gh
            answered = land_together.failures({}, waiting, known)
        expect("a failed batch is not forgotten when GitHub gives no answer", (silent, answered),
               ([], [frozenset({waiting[0].who})]))


def test_lock() -> None:
    with sandbox() as box:
        box.locked()
        box.commit("mine", b="b\n")
        waits = []

        def holder_lands() -> None:
            waits.append(1)
            if len(waits) == 2:
                box.move_master(c="theirs\n")
                box.git("push", "-q", "origin", f":{land.LOCK}")

        box.on_wait = holder_lands
        status, report = box.land()
        box.git("fetch", "-q", "origin")
        expect("a second thread waits, then lands", (status, len(waits), "waiting" in report), (0, 2, True))
        expect("on top of what the first one landed", box.git("show", "origin/master:c"), "theirs")
    with sandbox() as box:
        box.locked()
        box.commit("mine", b="b\n")
        box.holder_gone = True
        status, report = box.land()
        expect("a dead thread's lock is taken over", (status, "is gone" in report), (0, True))
        expect("whose run is over, so nothing is ended", box.ended, [])
    with sandbox() as box:
        holder = box.locked()
        head = box.commit("mine", b="b\n")
        box.checked.append(holder)
        judge = box.gh
        box.gh = lambda env, *args: (  # type: ignore[method-assign]
            [{"databaseId": 1, "workflowName": "ci", "status": "in_progress", "conclusion": "", "event": "push",
              "updatedAt": "2999-01-01T00:00:00Z"},
             {"databaseId": 5, "workflowName": "fuzz", "status": "completed", "conclusion": "failure",
              "event": "push", "updatedAt": "2999-01-01T00:00:00Z"}] if holder in args else judge(env, *args))
        status, report = box.land()
        expect("a lock is taken at the first failure, while the run goes on", (
            status, f"CI failed on {holder[:9]}" in report, box.git("rev-parse", "HEAD")), (0, True, head))
        expect("and that run is ended, which the next one waits for", box.ended,
               ["repos/{owner}/{repo}/actions/runs/1/force-cancel"])


def test_free() -> None:
    """A machine that may push but not delete branches lands, and what
    landing-lock.yml runs on GitHub frees the lock behind it (D142)."""

    def free(box: Sandbox) -> tuple[int, bool]:
        """The exit status of `--free`, and whether the lock is free."""
        land.ROOT, land.gh_json = box.clone, box.gh
        origin_repo.environment = lambda: {"GH_REPO": "owner/name"}
        with contextlib.redirect_stdout(io.StringIO()):
            try:
                status = land.free()
            except land.Stop as stop:
                status = stop.status
        return status, box.remote(land.LOCK) == ""

    def deletes(box: Sandbox, allowed: bool) -> None:
        subprocess.run(["git", "config", "receive.denyDeletes", "false" if allowed else "true"],
                       cwd=box.origin, check=True)

    workflows = {}
    for path in (HERE.parent / ".github" / "workflows").glob("*.yml"):
        text = path.read_text(encoding="utf-8")
        name = re.search(r"^name: (.+)$", text, re.M)
        workflows[name[1] if name else path.name] = text
    listed = re.search(r"^    workflows: \[(.+)\]$", workflows["landing-lock"], re.M)
    expect("landing-lock.yml hears of every workflow a landing waits for",
           sorted(listed[1].split(", ")) if listed else [],
           sorted(name for name, text in workflows.items() if re.search(r'^    branches: \[.*"ci/\*\*"\]$', text, re.M)
                  and "branches-ignore: [main, master" not in text))

    mine = {name: re.findall(r"^  [\w-]+:\n(.*)", text[text.index("\njobs:"):], re.M) for name, text in workflows.items()
            if "branches-ignore: [main, master" in text}
    expect("a cloud thread's push takes no runner from the landings (D1176)", (
        sorted(mine), {first for jobs in mine.values() for first in jobs}),
        (["check", "check-verus"], {"    if: github.event.head_commit.author.email != 'noreply@anthropic.com'"}))

    with sandbox() as box:
        expect("freeing a free lock does nothing", free(box), (0, True))
        deletes(box, False)
        box.commit("mine", b="b\n")
        status, report = box.land()
        landed = box.remote("refs/heads/master")
        expect("a machine that may not delete branches lands and says who frees the lock",
               (status, box.remote(land.LOCK) == landed, "landing-lock.yml" in report), (0, True, True))
        expect("a refused deletion is an error on GitHub", free(box), (1, False))
        deletes(box, True)
        expect("a landed commit's lock is freed", free(box), (0, True))
    with sandbox() as box:
        box.locked()
        box.conclusion = ""
        expect("a lock whose CI still runs stays", free(box), (0, False))
        box.other_runs = [{"databaseId": 5, "workflowName": "fuzz", "status": "completed",
                           "conclusion": "failure", "event": "push", "updatedAt": "2999-01-01T00:00:00Z"}]
        box.other_runs.append({**box.other_runs[0], "databaseId": 6, "status": "in_progress", "conclusion": ""})
        expect("so does one whose failed run has a newer one", free(box), (0, False))
        box.other_runs.pop()
        expect("a failure in another workflow of the push frees it", free(box), (0, True))
    with sandbox() as box:
        box.locked()
        expect("a commit that passed and has not landed keeps its lock", free(box), (0, False))
        box.conclusion = "failure"
        expect("a failed gate frees it", free(box), (0, True))
    with sandbox() as box:
        deletes(box, False)
        holder = box.locked()
        box.commit("mine", b="b\n")
        box.holder_gone = True
        status, report = box.land()
        expect("a dead thread's lock is taken over without deleting it", (
            status, holder[:9] in report, box.remote(land.LOCK) == box.remote("refs/heads/master")), (0, True, True))
        box.holder_gone = False
        box.git("reset", "-q", "--hard", "origin/master")
        box.commit("next", b="next\n")
        status, report = box.land()
        expect("a lock whose commit is on master is taken at once", (status, "left its lock" in report), (0, True))
        box.git("reset", "-q", "--hard", "origin/master")
        box.commit("cut off", b="cut off\n")
        box.conclusion = ""

        def cut_off() -> None:
            raise land.Stop(9, "cut off")

        box.on_wait = cut_off
        withdraw, let_go = land_together.withdraw, land_together.let_go
        # A script that is killed cleans nothing up.
        land_together.withdraw = land_together.let_go = lambda _what: None
        box.land()
        land_together.withdraw, land_together.let_go = withdraw, let_go
        held, box.on_wait, box.conclusion = box.remote(land.LOCK), lambda: None, "success"
        waits = []
        box.on_wait = lambda: waits.append(1)
        expect("a landing that was cut off goes on where it was", (
            box.land()[0], waits, box.remote("refs/heads/master")), (0, [], held))
        box.holder_gone = True
        subprocess.run(["git", "config", "receive.denyNonFastForwards", "true"], cwd=box.origin, check=True)
        box.git("reset", "-q", "--hard", "origin/master")
        box.commit("more", b="more\n")
        box.git("push", "-q", "-f", str(box.origin), f"HEAD:{land.LOCK}")
        box.commit("else", b="else\n")
        box.git("commit", "-q", "--amend", "-m", "another")
        expect("a takeover origin refuses stops instead of trying for ever", box.land()[0], 2)


def test_refusals() -> None:
    with sandbox() as box:
        box.commit("mine", a="mine\n")
        box.move_master(a="theirs\n")
        before = box.remote("refs/heads/master")
        status, report = box.land()
        expect("a conflict stops the landing and names the file", (status, report.split()[-1]), (2, "a"))
        expect("with nothing pushed", (box.remote("refs/heads/master"), box.remote(land.LOCK)), (before, ""))
    with sandbox() as box:
        box.commit("mine", b="b\n")
        (box.clone / "a").write_text("not committed\n", encoding="utf-8")
        expect("uncommitted changes stop the landing", box.land()[0], 2)


def test_two_commits() -> None:
    with sandbox() as box:
        frozen = box.commit("the spec", s="spec\n")
        box.commit("the proof", p="proof\n")
        status, _ = box.land(first=frozen)
        box.git("fetch", "-q", "origin")
        expect("a spec and its proof land as two commits", (
            status, box.git("log", "-2", "--format=%s", "origin/master").split("\n")),
            (0, ["Land the feature", "Freeze the spec"]))
        expect("the first holding the spec alone", box.git("ls-tree", "--name-only", "origin/master^").split(), ["a", "s"])


def test_batch() -> None:
    """Features that wait land with one CI run (D220)."""
    with sandbox() as box:
        box.commit("mine", b="b\n")
        box.ask("two", c="c\n")
        box.ask("three", d="d\n")
        box.ask("with-two", c="other\n")
        before = box.remote("refs/heads/master")
        status, report = box.land()
        box.git("fetch", "-q", "origin")
        expect("what waits lands with the feature that starts the run", (
            status, len(set(box.checked)), box.git("log", "--format=%s", f"{before}..origin/master").split("\n")),
            (0, 1, ["Land three", "Land two", "Land the feature"]))
        expect("each as a commit of its own changes",
               box.git("show", "--format=", "--name-only", "origin/master^"), "c")
        expect("one that conflicts with the batch waits for the next", "land/t3/with-two conflicts" in report, True)
        land.ROOT = box.clone
        with contextlib.redirect_stdout(io.StringIO()):
            land_together.free()
        expect("GitHub deletes the requests that landed", box.waiting(), ["t3/with-two"])

    # The culprit of a batch of four ends alone, and the others land.
    with sandbox() as box:
        for name in ("two", "three", "four"):
            box.ask(name, **{name: "x\n"})
        box.commit("mine", b="b\n")
        box.bad = lambda files: "b" in files
        status, report = box.land()
        sizes = [len(box.git("rev-list", f"master..{sha}").split()) for sha in dict.fromkeys(box.checked)]
        expect("a batch that fails is halved until the culprit is alone", (status, sizes), (1, [4, 2, 1]))
        expect("which lands nothing and leaves the others waiting", (
            box.waiting(), "gate" in report), (["t3/four", "t3/three", "t3/two"], True))
        box.git("checkout", "-q", "t3/two")
        (box.tmp / "message").write_text("Land two\n", encoding="utf-8")
        status, _ = box.land()
        box.git("fetch", "-q", "origin")
        expect("the next run holds all the others, now that the culprit is known", (
            status, sorted(box.git("log", "-3", "--format=%s", "origin/master").split("\n"))),
            (0, ["Land four", "Land three", "Land two"]))

    # So does one of a full batch, which leaves the rest of the line waiting.
    with sandbox() as box:
        names = [f"n{number:02}" for number in range(13)]
        for name in names:
            box.ask(name, **{name: "x\n"})
        box.commit("mine", b="b\n")
        box.bad = lambda files: "b" in files
        status, _ = box.land()
        runs = [box.git("log", "--format=%s", f"master..{sha}").split("\n") for sha in dict.fromkeys(box.checked)]
        expect("a full batch holds twelve, the oldest first after the one that starts it", sorted(runs[0]),
               sorted(["Land the feature", *(f"Land {name}" for name in names[:11])]))
        expect("its culprit is alone after four that fail", (status, [len(batch) for batch in runs], len(box.waiting())),
               (1, [12, 6, 3, 2, 1], 13))


def test_place() -> None:
    """A request that is replaced while it waits keeps its place, and so does
    one whose script stopped at a conflict with master (D797)."""
    with sandbox() as box:
        def line() -> list[str]:
            land.ROOT = box.clone
            land_together.fetch()
            return [r.ref.removeprefix(land_together.REQUESTS) for r in land_together.requests()]

        def again(branch: str) -> None:
            box.git("checkout", "-q", branch)
            box.commit("a fix", fix=f"{box.clock}\n")
            with contextlib.redirect_stdout(io.StringIO()), box.second():
                land_together.request(argparse.Namespace(message=str(box.tmp / "message"), first=None), branch,
                                      box.git("rev-parse", "HEAD"))

        first = box.ask("one", c="c\n")
        box.ask("two", d="d\n")
        again("t3/one")
        expect("a request that is replaced is another one", box.remote("refs/heads/land/t3/one") != first, True)
        expect("and keeps its place in the line", line(), ["t3/one", "t3/two"])
        land.ROOT = box.clone
        land_together.withdraw(land_together.requests()[0])
        again("t3/one")
        expect("one that was withdrawn goes to the end", line(), ["t3/two", "t3/one"])
        # The request of a landed feature may stay behind; what the branch
        # asks for next is a new feature.
        landed = land_together.requests()[0]
        box.git("push", "-q", "origin", f"{land_together.put_on(land.MASTER, landed)}:refs/heads/master")
        land_together.fetch()
        again("t3/two")
        expect("and so does the next feature of a branch that landed one", line(), ["t3/one", "t3/two"])


    # A conflict with master ends the script, and its place is kept (D797).
    with sandbox() as box:
        box.commit("mine", a="mine\n")
        box.move_master(a="theirs\n")
        status, report = box.land()
        expect("a conflict with master leaves the request, and says so",
               (status, box.waiting(), "takes its place in the line" in report), (2, ["t3/work"], True))
        box.ask("later", d="d\n")
        box.git("reset", "-q", "--hard", "origin/master")
        box.commit("mine, refitted", b="b\n")
        box.conclusion = ""
        orders = []

        def look() -> None:
            land_together.fetch()
            orders.append([r.ref.removeprefix(land_together.REQUESTS) for r in land_together.requests()])
            box.conclusion = "success"

        box.on_wait = look
        status, _ = box.land()
        expect("the refitted feature stands where the first one did, and lands", (status, orders[:1]),
               (0, [["t3/work", "t3/later"]]))


def test_unblocks() -> None:
    """A repair that says what it unblocks goes before the others that wait
    (D336)."""
    with sandbox() as box:
        box.ask("one", c="c\n")
        box.ask("in-prose", "Land in-prose\n\nUnblocks-Landings: said\nin the text.\n\nCo-Authored-By: a\n", d="d\n")
        box.ask("of-nothing", "Land of-nothing\n\nUnblocks-Landings:\n", e="e\n")
        box.ask("repair", "Land repair\n\nUnblocks-Landings: a flaky test\nCo-Authored-By: a\n", f="f\n")
        box.commit("mine", b="b\n")
        land.ROOT = box.clone
        land_together.fetch()
        expect("a repair of what stops the others is first, by a filled line among the trailers",
               [r.ref.removeprefix(land_together.REQUESTS) for r in land_together.requests()],
               ["t3/repair", "t3/one", "t3/in-prose", "t3/of-nothing"])
        before = box.remote("refs/heads/master")
        status, _ = box.land()
        box.git("fetch", "-q", "origin")
        expect("and lands after the feature of the script that starts the run", (
            status, box.git("log", "--reverse", "--format=%s", f"{before}..origin/master").split("\n")),
            (0, ["Land the feature", "Land repair", "Land one", "Land in-prose", "Land of-nothing"]))


def test_prepared() -> None:
    """The next batch is merged while the run before it is checked."""
    with sandbox() as box:
        box.commit("mine", b="b\n")
        other = box.ask("two", c="c\n")
        box.ask("three", d="d\n")
        box.ask("with-two", c="other\n")
        land_together.fetch()
        theirs = next(r for r in land_together.requests() if r.sha == other)
        tip, _ = land_together.build(land.out("rev-parse", land.MASTER), theirs, [], [])
        box.git("push", "-q", "origin", f"{tip}:{land.LOCK}")
        box.conclusion = ""
        land_together.SETTLED.clear()
        real, late = land_together.merged, []

        def merged(on: str, asked: land_together.Request) -> str:
            late.append(asked.ref) if box.remote("refs/heads/master") == tip else None
            return real(on, asked)

        def other_lands() -> None:
            box.conclusion = "success"
            box.git("push", "-q", "origin", f"{tip}:refs/heads/master")
            box.git("push", "-q", "origin", f":{land.LOCK}")

        box.on_wait, land_together.merged = other_lands, merged
        try:
            status, report = box.land()
        finally:
            land_together.merged = real
        box.git("fetch", "-q", "origin")
        expect("a batch prepared while another run is checked lands", (
            status, box.git("log", "--format=%s", f"{tip}..origin/master").split("\n")),
            (0, ["Land three", "Land the feature"]))
        expect("and nothing is merged once that run is over", late, [])
        expect("a conflict in it is told once, when the batch starts", report.count("land/t3/with-two conflicts"), 1)


def test_lock_deleted() -> None:
    """GitHub deletes the lock of a run that failed while a script merges,
    after it saw the lock and before its push."""
    with sandbox() as box:
        holder = box.locked()
        box.commit("mine", b="b\n")
        box.checked.append(holder)
        box.bad = lambda files: "c" in files
        real, built = land_together.build, []

        def build(*args: object, **more: object) -> object:
            answer = real(*args, **more)
            if not built:
                box.git("push", "-q", "origin", f":{land.LOCK}")
            built.append(answer[0])
            return answer

        land_together.build = build
        try:
            status, _ = box.land()
        finally:
            land_together.build = real
        expect("a lock that is deleted meanwhile is taken with the commit made for it", (status, len(built)), (0, 1))


def test_hurry() -> None:
    """A script merges a long queue in good time."""
    with sandbox() as box:
        box.commit("mine", b="b\n")
        box.ask("one", c="c\n")
        box.ask("stale", a="theirs\n")
        box.ask("two", d="d\n")
        box.ask("with-one", c="other\n")
        box.move_master(a="master's\n")
        land.ROOT = box.clone
        land_together.fetch()
        one_, stale, two, with_one = land_together.requests()
        base = land.out("rev-parse", land.MASTER)
        real, tried = land_together.merged, []

        def merged(on: str, asked: land_together.Request) -> str:
            tried.append(asked)
            return real(on, asked)

        def batch(waiting: list, seconds: float | None = None) -> list:
            tried.clear()
            return land_together.build(base, one_, waiting, [], say=lambda _: None, seconds=seconds)[1]

        land_together.merged = merged
        try:
            expect("what conflicts stays out of a batch", batch([stale, two, with_one]), [one_, two])
            expect("what conflicts is tried on the base alone too", tried, [one_, stale, stale, two, with_one, with_one])
            batch([with_one, stale, two])
            expect("and what conflicts there is not merged again", stale in tried, False)
            land_together.SETTLED.clear()
            batch([two])
            expect("without time left a batch holds what was merged before", batch([two, with_one], seconds=-1),
                   [one_, two])
            expect("and nothing is merged for it", tried, [])
            land_together.SETTLED.clear()
            expect("or this landing alone", batch([two, with_one], seconds=-1), [one_])
        finally:
            land_together.merged = real


def test_batch_of_others() -> None:
    """What a script does about requests whose scripts are not here."""
    # What failed alone is not taken along, though its script is gone.
    with sandbox() as box:
        box.ask("dead", dead="x\n")
        box.commit("mine", b="b\n")
        box.bad = lambda files: "dead" in files
        status, _ = box.land()
        expect("a feature lands although one that waits is broken", (status, len(set(box.checked))), (0, 2))
        box.git("reset", "-q", "--hard", "origin/master")
        land.ROOT = box.clone
        land_together.fetch()
        dead = land_together.requests()[0]
        alone = land_together.put_on(land.MASTER, dead)
        box.git("push", "-q", "-f", "origin", f"{alone}:{land.LOCK}")
        box.checked = [alone]
        box.commit("more", e="e\n")
        box.checked.clear()
        status, _ = box.land()
        expect("and the next does not try it again", (status, len(dict.fromkeys(box.checked)), box.waiting()),
               (0, 2, ["t3/dead"]))

    # A script whose feature is in another's run waits for that run.
    for died in (False, True):
        with sandbox() as box:
            box.commit("mine", b="b\n")
            other = box.ask("two", c="c\n")
            with contextlib.redirect_stdout(io.StringIO()):
                land_together.request(argparse.Namespace(message=str(box.tmp / "message"), first=None), "t3/work",
                             box.git("rev-parse", "HEAD"))
            land_together.fetch()
            theirs = next(r for r in land_together.requests() if r.sha == other)
            tip, batch = land_together.build(land.out("rev-parse", land.MASTER), theirs, land_together.requests(), [])
            box.git("push", "-q", "origin", f"{tip}:{land.LOCK}")
            if not died:
                box.conclusion = ""

            def other_lands() -> None:
                box.git("push", "-q", "origin", f"{tip}:refs/heads/master")
                box.git("push", "-q", "origin", f":{land.LOCK}")

            box.on_wait = other_lands
            status, _ = box.land()
            expect("a feature in another's run lands with it" + (", whose script is gone" if died else ""), (
                status, len(batch), set(box.checked), box.remote("refs/heads/master"), box.git("rev-parse", "master")),
                (0, 2, {tip}, tip, tip))

    # A run that passed is landed by whoever waits, once its scripts are
    # gone; one whose request was taken back is not, nor one that failed.
    for case in ("passed", "just now", "taken back", "failed"):
        with sandbox() as box:
            box.commit("mine", b="b\n")
            other = box.ask("two", c="c\n")
            land_together.fetch()
            theirs = next(r for r in land_together.requests() if r.sha == other)
            tip, _ = land_together.build(land.out("rev-parse", land.MASTER), theirs, [], [])
            box.git("push", "-q", "origin", f"{tip}:{land.LOCK}")
            box.holder_gone = case != "just now"
            if case == "failed":
                box.bad = lambda files: "c" in files
            if case == "taken back":
                box.git("push", "-q", "origin", f":{theirs.ref}")
            waits = []

            def later() -> None:
                waits.append(1)
                box.holder_gone = True

            box.on_wait = later
            status, report = box.land()
            box.git("fetch", "-q", "origin")
            there = box.git("rev-list", "origin/master").split()
            expect(f"a run whose scripts are gone lands as it is if it may: {case}", (
                status, tip in there, "landing it for them" in report, bool(waits)),
                (0, case in ("passed", "just now"), case in ("passed", "just now"), case == "just now"))
            expect("and the script goes on with its own feature", box.git("log", "-1", "--format=%s", "origin/master"),
                   "Land the feature")

    # One that was withdrawn after its batch failed takes the blame.
    with sandbox() as box:
        box.commit("mine", b="b\n")
        for name in ("two", "three", "four"):
            box.ask(name, **{name: "x\n"})
        withdrawn = []

        def culprit(files: list[str]) -> bool:
            if "two" in files and not withdrawn:
                withdrawn.append(1)
                box.git("push", "-q", "origin", f":{land_together.REQUESTS}t3/two")
            return "two" in files

        box.bad = culprit
        status, _ = box.land()
        sizes = [len(box.git("rev-list", f"master@{{1}}..{sha}").split()) for sha in dict.fromkeys(box.checked)]
        expect("a withdrawn culprit leaves the others in one run", (status, sizes, box.waiting()),
               (0, [4, 3], ["t3/four", "t3/three"]))

    # A conflict that turns up after a batch failed ends the script and leaves
    # the request, for the refitted one to take its place (D797).
    with sandbox() as box:
        box.commit("mine", b="b\n")
        box.ask("two", c="c\n")
        moved = []

        def bad(files: list[str]) -> bool:
            if "c" in files and not moved:
                moved.append(1)
                box.move_master(b="theirs\n")
            return "c" in files

        box.bad = bad
        status, _ = box.land()
        expect("a feature that conflicts after its batch failed keeps its request", (status, box.waiting()),
               (2, ["t3/two", "t3/work"]))

    # A withdrawn landing leaves the run, and its script stops.
    with sandbox() as box:
        box.commit("mine", b="b\n")
        box.ask("two", c="c\n")
        box.conclusion = ""

        def taken_back() -> None:
            box.conclusion = "success"
            land_together.take_back()

        box.on_wait = taken_back
        status, report = box.land()
        expect("a landing can be withdrawn", (status, "withdrawn" in report, box.remote(land.LOCK), box.waiting()),
               (2, True, "", ["t3/two"]))


def test_leases() -> None:
    """What is taken back is this landing's own, not what replaced it."""
    with sandbox() as box:
        subprocess.run(["git", "config", "receive.denyDeletes", "true"], cwd=box.origin, check=True)
        old = land_together.Request(f"{land_together.REQUESTS}t3/two", box.ask("two", c="c\n"))
        new = box.ask("three", d="d\n")
        box.git("push", "-q", "-f", "origin", f"{new}:{old.ref}", f"{new}:{land.LOCK}")
        box.git("fetch", "-q", "origin")
        land_together.withdraw(old)
        land_together.let_go(old.sha)
        expect("a request and a lock that others replaced stay", (box.remote(old.ref), box.remote(land.LOCK)), (new, new))
        land_together.withdraw(land_together.Request(old.ref, new))
        land_together.let_go(new)
        master = box.remote("refs/heads/master")
        expect("and its own move to master where they cannot be deleted", (
            box.remote(old.ref), box.remote(land.LOCK)), (master, master))


def test_records() -> None:
    """Additions both sides made to a record merge by themselves (D221)."""
    table = "| Family | Entries |\n|---|---|\n| W. Walk | {} | no |\n| O. Every OS | {} | no |\n"
    base = "## Records\n\n" + table.format("2: B1, B3", "1: B2") + "\n### B3. Three\n\n- **Found by**: a test.\n"

    def entry(number: int) -> str:
        return f"\n### B{number}. Number {number}\n\n- **Found by**: a test.\n"

    def merged(ours: str, theirs: str) -> str:
        try:
            return merge_records.merge("docs/bug-ledger.md", ours.encode(), base.encode(), theirs.encode()).decode()
        except merge_records.Unsettled as why:
            return f"unsettled: {why}"

    ours = base.replace("2: B1, B3", "3: B1, B3, B10") + entry(10)
    theirs = base.replace("2: B1, B3", "4: B1, B3, B4, B5").replace("1: B2", "2: B2, B4") + entry(4) + entry(5)
    expect("entries both sides added stand in the order of their numbers, and the table counts them",
           merged(ours, theirs),
           base.replace("2: B1, B3", "5: B1, B3, B4, B5, B10").replace("1: B2", "2: B2, B4")
           + entry(4) + entry(5) + entry(10))
    expect("a number both sides took is a conflict", merged(base + entry(4), base + entry(4) + entry(5) + "x\n")[:9],
           "unsettled")
    expect("so is a line both sides changed", merged(base.replace("Three", "3"), base.replace("Three", "III"))[:9],
           "unsettled")
    expect("and an addition that is no entry", merged(base + "\nmore\n", base + "\nother\n")[:9], "unsettled")
    items = [f"\n- [ ] Item {n}\n  of a list.\n" for n in range(2)]
    expect("items of a list are both kept", merged(base + items[0], base + items[1]), base + items[0] + items[1])

    with sandbox() as box:
        (box.clone / "docs").mkdir()
        record = box.clone / "docs" / "bug-ledger.md"

        def write(text: str) -> None:
            record.write_text(text, encoding="utf-8", newline="\n")
            box.git("add", "docs")

        write(base)
        box.git("commit", "-q", "-m", "the record")
        box.git("push", "-q", "origin", "HEAD:master")
        box.git("branch", "-f", "master", "HEAD")
        write(ours)
        box.commit("mine", b="b\n")
        box.git("checkout", "-q", "--detach", "master")
        write(theirs)
        box.commit("theirs", c="c\n")
        box.git("push", "-q", "origin", "HEAD:master")
        box.git("checkout", "-q", "t3/work")
        status, _ = box.land()
        box.git("fetch", "-q", "origin")
        expect("a landing merges a record both sides added to", (
            status, box.git("show", "origin/master:docs/bug-ledger.md")), (0, merged(ours, theirs).strip()))
        expect("and holds both sides' other files", box.git("ls-tree", "--name-only", "origin/master").split(),
               ["a", "b", "c", "docs"])


def test_shared_entry() -> None:
    """An entry two features both carry lands once (B174)."""
    first, last, one, two = (f"### Check {n}\n\n- **What failed**: {n}.\n\n" for n in ("first", "last", "one", "two"))
    base = f"# Checks\n\n{first}{last}".strip() + "\n"

    def merged(ours: str, theirs: str) -> str:
        try:
            return merge_records.merge("docs/check-ledger.md", *(
                f"# Checks\n\n{side}".strip().encode() + b"\n" for side in (ours, first + last, theirs))).decode()
        except merge_records.Unsettled:
            return "unsettled"

    def text(*entries: str) -> str:
        return "# Checks\n\n" + "".join(entries).strip() + "\n"

    expect("one that both added at the end stands once",
           merged(first + last + one, first + last + two + one), text(first, last, one, two))
    expect("and where it was the first of one side's",
           merged(first + last + one, first + last + one + two), text(first, last, one, two))
    changed = one.replace("failed**: one", "failed**: other")
    expect("one heading over two texts is a conflict", merged(first + last + one, first + last + two + changed), "unsettled")
    code = "```sh\n# Run it\n```\n\n"
    expect("a comment in a code block is no heading",
           merged(first + last + one + code, first + last + two + code), text(first, last, one, code, two, code))

    for copy, wanted in ((one, (0, text(first, one, last, two))), (changed, (2, None))):
        with sandbox() as box:
            (box.clone / "docs").mkdir()
            record = box.clone / "docs" / "check-ledger.md"

            def write(text: str) -> None:
                record.write_text(text, encoding="utf-8", newline="\n")
                box.git("add", "docs")

            write(base)
            box.git("commit", "-q", "-m", "the record")
            box.git("push", "-q", "origin", "HEAD:master")
            box.git("branch", "-f", "master", "HEAD")
            write(text(first, last, two, one))
            box.commit("mine", b="b\n")
            box.git("checkout", "-q", "--detach", "master")
            write(text(first, copy, last))
            box.commit("theirs", c="c\n")
            box.git("push", "-q", "origin", "HEAD:master")
            box.git("checkout", "-q", "t3/work")
            status, _ = box.land()
            box.git("fetch", "-q", "origin")
            there = box.git("show", "origin/master:docs/check-ledger.md") + "\n"
            expect("git sees no conflict in two copies at two places, and a landing does",
                   (status, there if status == 0 else None), wanted)


def test_additions() -> None:
    """Additions both sides made to a list, a table, a sentence or code, and
    what stays a conflict (D223, D225)."""
    real, merge_records.tidy = merge_records.tidy, lambda data, _kind: data

    def merged(path: str, base: str, ours: str, theirs: str) -> str:
        """The same from both sides, apart from the order of what has none."""
        try:
            return merge_records.merge(path, *(side.encode() for side in (ours, base, theirs))).decode()
        except merge_records.Unsettled:
            return "unsettled"

    record, lists, code = "docs/verification.md", "docs/implementation/verus.md", "crates/a/src/lib.rs"
    top, end = "# Title\n\n", "\nEnd.\n"
    try:
        table = top + "| 1 | One |\n"
        expect("rows both sides added stand by their numbers",
               merged(record, table + end, table + "| 3 | Three |\n" + end, table + "| 2 | Two |\n" + end),
               table + "| 2 | Two |\n| 3 | Three |\n" + end)
        expect("one number for two rows is a conflict",
               merged(record, table + end, table + "| 2 | Two |\n" + end, table + "| 2 | II |\n" + end), "unsettled")
        contents = top + "  - [1. One](#1-one)\n"
        expect("and so do items of a list of contents",
               merged(record, contents + end, contents + "  - [3. C](#3-c)\n" + end, contents + "  - [2. B](#2-b)\n" + end),
               contents + "  - [2. B](#2-b)\n  - [3. C](#3-c)\n" + end)
        expect("both sides' words in one row are kept",
               merged(record, table.replace("One", "One of a") + end, table.replace("One", "One of a, b") + end,
                      table.replace("One", "The One of a") + end),
               table.replace("One", "The One of a, b") + end)
        expect("a row whose words one side took out is a conflict",
               merged(record, table + end, table.replace("One", "Uno") + end, table.replace("One", "One, a") + end),
               "unsettled")
        two = table + "| 2 | Two |\n" + end
        expect("neighbouring rows of which each side changed one are as each has them",
               merged(record, two, two.replace("One", "Uno"), two.replace("Two", "Zwei")),
               two.replace("One", "Uno").replace("Two", "Zwei"))
        expect("a row both sides changed is a conflict, also beside such a row",
               merged(record, two, two.replace("One", "Uno").replace("Two", "Dos"), two.replace("Two", "Zwei")),
               "unsettled")
        expect("so is one whose first cell a side changed",
               merged(record, two, two.replace("| 1 | One", "| 3 | Uno"), two.replace("Two", "Zwei")), "unsettled")

        def sentence(items: str) -> str:
            return f"{top}The list: {items}. More follows.\n{end}"

        for label, base, ours, theirs, want in (
                ("with commas", "a (x), b (y)", "a (x), b (y), c (z)", "a (x), b (y), d (w)", "a (x), b (y), c (z), d (w)"),
                ("with an and", "a (x) and b (y)", "a (x), b (y) and c (z)", "a (x), b (y) and d (w)",
                 "a (x), b (y), c (z) and d (w)"),
                ("grown by two and by one", "a (x) and b (y)", "a (x), b (y), c (z) and e (v and u)",
                 "a (x), b (y) and d (w)", "a (x), b (y), c (z), e (v and u) and d (w)"),
                ("grown before its last item and after it", "a (x) and b (y)", "a (x), c (z), e (v) and b (y)",
                 "a (x), b (y) and d (w)", "a (x), c (z), e (v), b (y) and d (w)")):
            expect(f"a sentence's list {label} gets both sides' items",
                   merged(lists, sentence(base), sentence(ours), sentence(theirs)), sentence(want))
        bold = "The list: a, b. The names\nare **new**.\n"
        for one, two in (("c", "d"), ("d", "c")):
            expect("a line that starts with a bold word is no item of a list",
                   merged(lists, bold, bold.replace("a, b. The names\nare **new**", f"a, {one}, b. The names are\n**new**"),
                          bold.replace("a, b. The names\nare **new**", f"a, {two}, b. The names are\n**new**")),
                   f"The list: a, {one}, {two}, b. The names are **new**.\n")
        expect("a list whose items one side put in another order is a conflict",
               merged(lists, sentence("a (x) and b (y)"), sentence("a (x), c (z) and b (y)"), sentence("b (y), a (x) and d (w)")),
               "unsettled")
        expect("a sentence one side reworded is a conflict",
               merged(lists, sentence("a, b"), sentence("a, c"), sentence("a, b, d")), "unsettled")
        expect("so is one in any other document",
               merged("docs/tor.md", sentence("a"), sentence("a, c"), sentence("a, d")), "unsettled")

        lib = "mod a;\n\nfn f() {}\n"
        expect("declarations both sides added are both kept",
               merged(code, lib, lib.replace("mod a;\n", "mod a;\nmod b;\n"), lib.replace("mod a;\n", "mod a;\nmod c;\n")),
               lib.replace("mod a;\n", "mod a;\nmod b;\nmod c;\n"))
        use = "use a::{B, C};\n"
        expect("and so are names both sides import",
               "".join(merged(code, use, use.replace("C", "C, D"), use.replace("C", "C, E")).split()), "usea::{B,C,D,E};")
        for one, two, want in (
            ("use a::{B, C};\n", "use a::{B, D};\n", "use a::{B, C, D};\n"),
            ("use a::B;\n", "use a::{B, D};\n", "use a::{B, D};\n"),
            ("use a::B;\n", "use a::B;\nuse c::D;\n", "use a::{B};\nuse c::D;\n"),
            ("use a::{B, C};\n", "use a::{\n    B, D as E,\n};\n", "use a::{B, C, D as E};\n"),
            ("use a::{B, C};\n", "use a::D;\n", "use a::{B, C};\nuse a::D;\n"),
            ("use a::B;\n", "pub(crate) use a::B;\n", "use a::B;\npub(crate) use a::B;\n"),
            ("use a::B;\n", "use a::B as C;\n", "use a::B;\nuse a::B as C;\n"),
            ("use a::{B, c::D};\n", "use a::B;\n", "use a::{B, c::D};\nuse a::B;\n"),
            ("use a::B;\n", "#[cfg(test)]\nuse a::B;\n", "use a::B;\n#[cfg(test)]\nuse a::B;\n"),
        ):
            # Both sides took an import out and put a longer one elsewhere.
            text = "use a::B;\nuse x::Y;\n\nfn f() {}\n"
            moved = [text.replace("use a::B;\nuse x::Y;\n", f"use x::Y;\n{side}") for side in (one, two)]
            expect("a name that both sides import at one place is imported once",
                   merged(code, text, *moved), f"use x::Y;\n{want}\nfn f() {{}}\n")
        expect("code both sides changed is a conflict",
               merged(code, "    f(1);\n", "    f(1, 2);\n", "    f(1, 3);\n"), "unsettled")
        expect("and so is code one side took out",
               merged(code, "    f(1);\n", "", "    f(1, 3);\n"), "unsettled")
        glob = "    One, Two as _, Three, Four, Five, Six, div, prelude::*, uniform_list,\n"
        began = time.monotonic()
        kept = merged(code, glob, glob.replace("Two as _", "Two"), glob.replace("div", "div, list"))
        expect("a long line of names with a glob is settled or left at once (B516)",
               (kept, time.monotonic() - began < 5), ("unsettled", True))
        call = "    f(a, b);\n"
        expect("a call is no import", merged(code, call, call.replace("b", "b, c"), call.replace("b", "b, d")), "unsettled")
        note = "//! The core. It holds a.\nfn f() {}\n"
        expect("a comment gets both sides' sentences",
               merged(code, note, note.replace("a.", "a. For b: c."), note.replace("a.", "a. For d: e.")),
               note.replace("a.", "a. For b: c. For d: e."))
    finally:
        merge_records.tidy = real


def test_protocol() -> None:
    """The automation protocol's number, which many features raise (D226)."""
    real, merge_records.tidy = merge_records.tidy, lambda data, _kind: data
    crate, snapshot = sorted(merge_records.PROTOCOL)

    def merged(path: str, ours: str, base: str, theirs: str, **options: str) -> str:
        try:
            return merge_records.merge(path, *(side.encode() for side in (ours, base, theirs)), **options).decode()
        except merge_records.Unsettled:
            return "unsettled"

    try:
        for path, line in ((crate, "/// The version.\npub const PROTOCOL_VERSION: u32 = {};\n\nfn f() {{}}\n"),
                           (snapshot, '{{\n  "protocol_version": {},\n  "schema": 1\n}}\n')):
            def number(landed: int, base: int, new: int) -> str:
                """The same whether the feature is merged into master or
                master into the feature's branch."""
                sides = [line.format(n) for n in (landed, base, new)]
                there = merged(path, *sides)
                expect("the number is the same in a landing and in a branch",
                       merged(path, *reversed(sides), landed="theirs"), there)
                return there

            expect("a higher number stays", number(46, 45, 47), line.format(47))
            expect("a lower one becomes the next after the landed one", number(48, 45, 46), line.format(49))
            expect("a number one side lowered is a conflict", number(44, 45, 46), "unsettled")
        text = '{{\n  "protocol_version": 45,\n  "schema": {}\n}}\n'
        expect("a schema both sides changed at one place is a conflict",
               merged(snapshot, *(text.format(n) for n in (2, 1, 3))), "unsettled")
        expect("a number elsewhere is one",
               merged("crates/a/src/lib.rs", *(f"pub const PROTOCOL_VERSION: u32 = {n};\n" for n in (2, 1, 3))), "unsettled")
        same = Path(__file__).resolve().parent.parent
        expect("the files are where the rule looks", [(same / path).is_file() for path in (crate, snapshot)], [True, True])
        expect("and hold one such line each",
               [len(re.findall(rf"(?m)^{merge_records.VERSION.pattern}", (same / path).read_text(encoding="utf-8")))
                for path in (crate, snapshot)], [1, 1])
    finally:
        merge_records.tidy = real


def test_removals() -> None:
    """Neighbouring entries of which each side took out others (D224)."""

    def merged(base: str, ours: str, theirs: str) -> str:
        """The same from both sides."""
        found = set()
        for sides in ((ours, base, theirs), (theirs, base, ours)):
            try:
                found.add(merge_records.merge("TODO.md", *(f"# Title\n\n{side}## Done\n".encode() for side in sides))
                          .decode().removeprefix("# Title\n\n").removesuffix("## Done\n"))
            except merge_records.Unsettled:
                found.add("unsettled")
        return " or ".join(sorted(found))

    one, two, three = (f"- [ ] Item {n}. Its text,\n      over two lines.\n\n" for n in ("one", "two", "three"))
    expect("two open items that two features finished both go", merged(one + two, two, one), "")
    expect("and the one that neither finished stays", merged(one + two + three, two + three, one + three), three)
    expect("also between the two", merged(one + three + two, three + two, one + three), three)
    expect("an item one side changed and the other took out is a conflict",
           merged(one + two, one.replace("two lines", "some lines") + two, two), "unsettled")
    expect("so is one whose first line changed below one taken out",
           merged(one + two, one + two.replace("Item two", "Item 2"), two), "unsettled")
    expect("and one that both took out, each with a neighbour",
           merged(one + two + three, three, one), "unsettled")
    expect("and one put in where the other side took one out",
           merged(one + two, one + three + two, two), "unsettled")


def test_install() -> None:
    def build(where: Path, commit: str) -> Path:
        where.mkdir()
        for name in (*app.PROGRAMS, "commit"):
            (where / name).write_text(commit, encoding="utf-8")
        (where / "SHA256SUMS").write_text("".join(
            f"{hashlib.sha256((where / n).read_bytes()).hexdigest()}  {n}\n" for n in (*app.PROGRAMS, "commit")),
            encoding="utf-8")
        return where

    def run(*args: str) -> int:
        old = sys.argv
        sys.argv = ["app-install", *args]
        try:
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                return app.main()
        except SystemExit as stop:
            return int(stop.code or 0)
        finally:
            sys.argv = old

    app.menu_entry = lambda _where: None
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        to = Path(tmp) / "installed"
        builds = {c: build(Path(tmp) / f"build-{c}", c) for c in ("one", "two", "three")}
        steps = [run("--to", str(to), "--from", str(builds[c])) for c in ("one", "two", "three")]
        kept = (app.installed_commit(to), app.installed_commit(to / "previous"))
        expect("builds install over each other, keeping the one before", (steps, kept), ([0, 0, 0], ("three", "two")))
        status = run("--to", str(to), "--rollback")
        kept = (app.installed_commit(to), app.installed_commit(to / "previous"))
        expect("a rollback swaps the two", (status, kept), (0, ("two", "three")))
        (builds["one"] / app.PROGRAMS[1]).write_text("damaged", encoding="utf-8")
        status = run("--to", str(to), "--from", str(builds["one"]))
        expect("a damaged build is refused", (status, app.installed_commit(to)), (1, "two"))


def test_urls() -> None:
    for url, want in (
        ("https://github.com/owner/name.git", "owner/name"),
        ("https://user@github.com/owner/name", "owner/name"),
        ("git@github.com:owner/name.git", "owner/name"),
        ("ssh://git@ssh.github.com:443/owner/na.me.git", "owner/na.me"),
        ("https://git.example.org/owner/name", "git.example.org/owner/name"),
    ):
        expect(f"origin's repository in {url}", origin_repo.parse(url), want)


def test_attention() -> None:
    def run(number: int, conclusion: str, event: str = "schedule") -> dict:
        return {"databaseId": number, "event": event, "status": "completed", "conclusion": conclusion,
                "createdAt": "2026-01-02T00:00:00Z", "headSha": "a" * 40}

    runs = {
        "1": [run(11, "success"), run(12, "failure")],
        # Run 21 ended as a failure with no job that failed: no runner came.
        "2": [run(21, "failure"), run(22, "cancelled"), run(23, "failure"), run(24, "success")],
        "3": [run(31, "failure", "workflow_dispatch"), run(32, "success")],
        "4": [run(41, "cancelled"), run(42, "cancelled"), run(43, "cancelled")],
        "5": [run(23, "failure")],
    }

    good = {"event": "push", "headSha": "b" * 40}
    by_hand = {"event": "workflow_dispatch", "headSha": "c" * 40}
    ahead = {"status": "ahead", "total_commits": 102}

    def gh(_env: object, *args: str) -> object:
        if args[0] == "workflow":
            return [{"id": int(n), "path": f".github/workflows/w{n}.yml"} for n in runs]
        if "success" in args:
            return [by_hand, good] if "2" in args else []
        if "/compare/" in args[1]:
            first = 1 if args[1].endswith("&page=1") else 101
            return {**ahead, "commits": [{"sha": f"{n:040}"[::-1], "commit": {"message": f"Landing {n}\n\nWhy."}}
                                         for n in range(first, min(first + 100, 103))]}
        if args[:2] == ("run", "list"):
            return runs[args[args.index("--workflow") + 1]]
        if args[:2] == ("run", "view"):
            return {"jobs": [{"name": "lint", "conclusion": "failure" if args[2] == "23" else "cancelled"}]}
        if args[0] == "issue":
            return [{"number": 5, "title": "Nightly", "author": {"login": "app/github-actions"}},
                    {"number": 6, "title": "A person's", "author": {"login": "someone"}}]
        if "code-scanning" in args[1]:
            return [{"number": 7, "rule": {"id": "rust/x", "severity": "error"},
                     "most_recent_instance": {"location": {"path": "a.rs"}}}]
        if "dependabot" in args[1]:
            raise attention.Unreadable("gh: disabled (HTTP 403)")
        return []

    real, attention.gh = attention.gh, gh
    try:
        found, unread = attention.report({})
    finally:
        attention.gh = real
    expect("the newest verdict counts, not a run without one", [line.split(":")[0] for line in found], [
        "w2.yml failed on 2026-01-02 at aaaaaaaaa (lint); 2 runs since gave no verdict",
        "w4.yml has given no verdict in its last 3 scheduled runs (cancelled, or no runner)",
        "w5.yml failed on 2026-01-02 at aaaaaaaaa (lint)",
        "issue 5, filed by a workflow",
        "code scanning alert 7",
    ])
    expect("what cannot be read is said", unread, ["Dependabot alerts: gh: disabled (HTTP 403)"])
    under = [line.strip() for line in found[0].splitlines()[1:]]
    expect("a failure names the landings since the last good run (D1177)", (
        under[:2], under[15:], len(under)), (
        ["102 landings since the last good run, at bbbbbbbbb:", "100000000 Landing 1"],
        ["510000000 Landing 15", "... and 87 more, up to the last:", "201000000 Landing 102"], 18))
    expect("a failure with no good run before it says so", found[2].splitlines()[1:], [
        "      no good run is known, so any landing before it may have broken it"])


def test_start_checks() -> None:
    """The slow checks of master run one at a time, each at most every four
    hours and only where it changed (D1179)."""
    now = datetime(2027, 1, 2, 12, tzinfo=timezone.utc)
    paths = (".", ":(exclude)docs", ":(exclude,glob)*.md")

    def run(hours: float, conclusion: str = "success", status: str = "completed") -> dict:
        return {"status": status, "conclusion": conclusion, "createdAt": f"{now - timedelta(hours=hours):%Y-%m-%dT%H:%M:%SZ}"}

    with sandbox() as box:
        good = box.git("rev-parse", "HEAD")

        def faked(act: Callable[[], object], runs: dict[str, list[dict]], answer: object = good) -> object:
            def gh(_env: object, *args: str) -> object:
                name = args[args.index("--workflow") + 1]
                if "success" not in args:
                    return runs.get(name, [])
                if isinstance(answer, Exception):
                    raise answer
                return [{"event": "workflow_dispatch", "headSha": answer}] if answer else []

            real, attention.gh = attention.gh, gh
            root, origin_repo.ROOT = origin_repo.ROOT, box.clone
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    return act()
            finally:
                attention.gh, origin_repo.ROOT = real, root

        def ask(answer: object) -> tuple[bool, list[str]]:
            return faked(lambda: start_checks.since_good({}, "ci-e2e.yml", paths), {}, answer)

        def choose(after: str = "", **hours: dict | list[dict]) -> str:
            names = {"windows": "ci-windows.yml", "e2e": "ci-e2e.yml", "codeql": "codeql.yml", "release": "release-check.yml"}
            runs = {names[key]: one if isinstance(one, list) else [one] for key, one in hours.items()}
            return faked(lambda: start_checks.choose({}, now, after), runs)

        old = {"windows": run(9), "e2e": run(10), "codeql": run(8), "release": run(20)}
        expect("nothing is started for a master already checked", (ask(good)[0], choose(**old)), (False, ""))
        expect("but once a week it is", choose(**{**old, "codeql": run(24 * 8)}), "codeql.yml")
        (box.clone / "docs").mkdir(exist_ok=True)
        box.commit("Only words", **{"docs/a.txt": "a\n", "README.md": "b\n"})
        changed, lines = ask(good)
        expect("documentation alone starts no check", (changed, lines[0], lines[1].split(" ", 1)[1]),
               (False, f"1 landing since the last good run, at {good[:9]}:", "Only words"))
        box.commit("Code", b="b\n")
        changed, lines = ask(good)
        expect("a change is checked and named", (changed, [line.split(" ", 1)[1] for line in lines[1:3]]),
               (True, ["Only words", "Code"]))
        expect("in doubt it is checked", [ask(answer)[0] for answer in (
            "", "d" * 40, attention.Unreadable("gh: no answer"))], [True, True, True])
        expect("the one that waits longest starts, if what it checks changed", choose(**old), "ci-e2e.yml")
        expect("one that never ran is first", choose(windows=run(9), e2e=run(10), release=run(20)), "codeql.yml")
        expect("none starts while another runs", choose(**{**old, "windows": run(1, "", "in_progress")}), "")
        expect("but one may while the one that asks for it ends", choose(
            "ci-windows.yml", **{**old, "windows": run(1, "", "in_progress")}), "ci-e2e.yml")
        expect("none starts twice in four hours, failed or not", choose(
            windows=run(3.9, "failure"), e2e=run(3), codeql=run(1), release=run(2)), "")
        expect("a run that was cancelled is no run", choose(
            windows=[run(1, "cancelled"), run(5)], e2e=run(3), codeql=run(1), release=run(2)), "ci-windows.yml")

    files = {path.name: path.read_text(encoding="utf-8") for path in (HERE.parent / ".github" / "workflows").glob("*.yml")}
    triggers = {name: text.split("\njobs:")[0] for name, text in files.items()}
    expect("both scripts mean the same checks", tuple(start_checks.CHECKS), attention.STARTED)
    for name in start_checks.CHECKS:
        expect(f"{name} is started by master-checks.yml, not by a landing or a schedule",
               [word in triggers[name] for word in ("workflow_dispatch:", "branches:", "schedule:")], [True, False, False])
        names = re.findall(r"^  ([\w-]+):\n", files[name].split("\njobs:")[1], re.M)
        last = files[name].split("\n  next:\n")[1]
        expect(f"the last job of {name} waits for all others and asks for the next check", (
            names[-1], re.search(r"needs: \[(.+)\]", last)[1].split(", "), f"-f after={name}\n" in last),
            ("next", names[:-1], True))
    starter = triggers["master-checks.yml"]
    expect("master-checks.yml follows a nightly run", (
        "    workflows: [kani]\n" in starter, "schedule:" in triggers["kani.yml"]), (True, True))
    expect("a landing that starts no check is one of documentation alone",
           re.search(r"paths-ignore: (.+)", starter)[1], '["docs/**", "*.md", ".agents/**", ".claude/**"]')
    expect("release-check.yml is started for the paths a pull request names",
           [path.removeprefix(":(glob)") for path in start_checks.RELEASE],
           re.findall(r'^      - "(.+)"$', triggers["release-check.yml"], re.M))
    systems = re.search(r"^ +os: (.+macos.+)$", files["release-check.yml"], re.M)[1]
    expect("a run of release-check.yml that master-checks.yml starts asks for no macOS runner",
           "github.event_name == 'workflow_dispatch' && github.actor != 'github-actions[bot]'" in systems, True)
    expect("a version's tag starts every check a release needs",
           sorted(name for name, text in files.items() if 'tags: ["v*"]' in text),
           ["app.yml", "ci-e2e.yml", "ci-macos.yml", "ci-ui-stress.yml", "ci-windows.yml", "release-check.yml"])

    every = {name: attention.interval(text) for name, text in files.items() if attention.interval(text)}
    expect("how often a schedule starts is read from its file", (every["kani.yml"], every["upstream.yml"]),
           (timedelta(days=1), timedelta(days=7)))
    expect("a schedule counts as silent after two runs and some hours", [
        attention.overdue(timedelta(days=1), now - timedelta(hours=hours), now) for hours in (25, 51, 53)], [False, False, True])

    def job(text: str, name: str) -> str:
        return re.search(rf"^  {name}:\n((?:    .*\n|\n)+)", text, re.M)[1]

    def steps(text: str) -> str:
        return re.sub(r"save-if: .*", "", text[text.index("    steps:"):]).strip()

    landing, there = job(files["ci.yml"], "clippy-windows"), job(files["ci-windows.yml"], "clippy")
    expect("a landing compiles on Windows as ci-windows.yml does, whose cache it reads (D1178)",
           steps(landing), steps(there))
    settings = re.compile(r"^ +(CARGO_\w+: .+)$", re.M)
    expect("and with the same settings of cargo, which the cache's key holds",
           sorted(settings.findall(files["ci.yml"].split("\njobs:")[0] + landing)),
           sorted(settings.findall(files["ci-windows.yml"].split("\njobs:")[0])))
    expect("gate waits for it", "clippy-windows" in re.search(r"needs: \[(.+)\]", job(files["ci.yml"], "gate"))[1], True)


def test_local_master() -> None:
    # Master checked out in the main worktree; feature lands from a second worktree.
    with sandbox() as box:
        box.git("checkout", "-q", "master")
        worktree = box.tmp / "wt-work"
        box.git("worktree", "add", "-q", str(worktree), "t3/work")
        (worktree / "b").write_text("from-wt\n", encoding="utf-8", newline="\n")
        subprocess.run(["git", "add", "b"], cwd=worktree, check=True)
        subprocess.run(["git", "commit", "-q", "-m", "worktree feature"], cwd=worktree, check=True)

        # Verify local master is already updated before `git push origin refs/heads/master:refs/heads/master` runs.
        real_git = land.git
        seen_local_before_push: list[tuple[str, str]] = []

        def spy_git(*args: str, check: bool = True, **kw: object) -> subprocess.CompletedProcess[str]:
            if args[:3] == ("push", "origin", "refs/heads/master:refs/heads/master"):
                local_head = box.git("rev-parse", "master")
                remote_head = box.remote("refs/heads/master")
                seen_local_before_push.append((local_head, remote_head))
            return real_git(*args, check=check, **kw)

        land.git = spy_git
        try:
            status, _ = box.land(root=worktree)
        finally:
            land.git = real_git
        landed = box.remote("refs/heads/master")
        expect("worktree landing updates checked-out local master", (
            status, box.git("rev-parse", "master"), (box.clone / "b").read_text(encoding="utf-8")),
            (0, landed, "from-wt\n"))
        expect("local master is updated before pushing to origin",
               seen_local_before_push, [(landed, box.git("rev-parse", f"{landed}^"))])

    # Dirty local master worktree stops before taking the lock.
    with sandbox() as box:
        box.git("checkout", "-q", "master")
        worktree = box.tmp / "wt-dirty"
        box.git("worktree", "add", "-q", str(worktree), "t3/work")
        (worktree / "b").write_text("from-wt\n", encoding="utf-8", newline="\n")
        subprocess.run(["git", "add", "b"], cwd=worktree, check=True)
        subprocess.run(["git", "commit", "-q", "-m", "worktree feature"], cwd=worktree, check=True)
        (box.clone / "a").write_text("dirty\n", encoding="utf-8", newline="\n")
        before = box.remote("refs/heads/master")
        status, report = box.land(root=worktree)
        expect("dirty local master stops landing before CI", (status, "uncommitted" in report), (2, True))
        expect("dirty local master pushes nothing", (box.remote("refs/heads/master"), box.remote(land.LOCK)), (before, ""))

    # Unpushed commit on local master stops landing from another branch.
    with sandbox() as box:
        box.git("checkout", "-q", "master")
        box.commit("unpushed on master", u="local\n")
        box.git("checkout", "-q", "t3/work")
        box.commit("branch work", b="b\n")
        before = box.remote("refs/heads/master")
        status, report = box.land()
        expect("unpushed local master commit stops landing", (status, "not on origin/master" in report), (2, True))
        expect("unpushed local master pushes nothing", (box.remote("refs/heads/master"), box.remote(land.LOCK)), (before, ""))

    # Local master becomes dirty while CI runs: stops before pushing and frees the lock.
    with sandbox() as box:
        box.git("checkout", "-q", "master")
        worktree = box.tmp / "wt-race"
        box.git("worktree", "add", "-q", str(worktree), "t3/work")
        (worktree / "b").write_text("from-wt\n", encoding="utf-8", newline="\n")
        subprocess.run(["git", "add", "b"], cwd=worktree, check=True)
        subprocess.run(["git", "commit", "-q", "-m", "worktree feature"], cwd=worktree, check=True)
        before = box.remote("refs/heads/master")
        orig_gh = box.gh

        def dirty_during_ci(env: object, *args: str) -> object:
            if args[:2] == ("run", "view"):
                (box.clone / "a").write_text("edited during ci\n", encoding="utf-8", newline="\n")
            return orig_gh(env, *args)

        box.gh = dirty_during_ci  # type: ignore[method-assign]
        status, report = box.land(root=worktree)
        expect("local master dirtied during CI stops before push", (status, "uncommitted" in report), (1, True))
        expect("nothing pushed and lock freed when master dirtied during CI",
               (box.remote("refs/heads/master"), box.remote(land.LOCK)), (before, ""))

    # Push failure rolls back local master and its checked-out working tree.
    with sandbox() as box:
        box.git("checkout", "-q", "master")
        worktree = box.tmp / "wt-rollback"
        box.git("worktree", "add", "-q", str(worktree), "t3/work")
        (worktree / "b").write_text("from-wt\n", encoding="utf-8", newline="\n")
        subprocess.run(["git", "add", "b"], cwd=worktree, check=True)
        subprocess.run(["git", "commit", "-q", "-m", "worktree feature"], cwd=worktree, check=True)
        before_local = box.git("rev-parse", "master")
        orig_gh = box.gh

        def move_origin_without_lock(env: object, *args: str) -> object:
            if args[:2] == ("run", "view"):
                other = box.tmp / "wt-other"
                subprocess.run(["git", "clone", "-q", str(box.origin), str(other)], check=True)
                for key, value in (("user.name", "test"), ("user.email", "test@example.invalid"),
                                   ("core.autocrlf", "false"), ("commit.gpgsign", "false")):
                    subprocess.run(["git", "config", key, value], cwd=other, check=True)
                (other / "c").write_text("raced\n", encoding="utf-8", newline="\n")
                subprocess.run(["git", "add", "c"], cwd=other, check=True)
                subprocess.run(["git", "commit", "-q", "-m", "raced"], cwd=other, check=True)
                subprocess.run(["git", "push", "-q", "origin", "master"], cwd=other, check=True)
            return orig_gh(env, *args)

        box.gh = move_origin_without_lock  # type: ignore[method-assign]
        status, _ = box.land(root=worktree)
        expect("push rejection fails and rolls back local master", (
            status, box.git("rev-parse", "master"), (box.clone / "b").exists(), box.remote(land.LOCK)),
            (1, before_local, False, ""))

    # Landing directly from local master squashes commits, updates master, and pushes.
    with sandbox() as box:
        box.move_master(c="theirs\n")
        box.git("checkout", "-q", "master")
        box.commit("step one", b="b1\n")
        box.commit("step two", b="b2\n")
        status, report = box.land()
        landed = box.remote("refs/heads/master")
        expect("landing directly from master updates local master and pushes", (
            status, box.git("rev-parse", "master"), (box.clone / "b").read_text(encoding="utf-8"),
            (box.clone / "c").read_text(encoding="utf-8"), "git reset --keep" in report),
            (0, landed, "b2\n", "theirs\n", False))


TESTS = (test_attention, test_start_checks, test_landing, test_a_session_link_stays_out, test_local_master, test_failure, test_unanswered,
         test_lock, test_free, test_refusals, test_two_commits, test_records, test_batch, test_place, test_unblocks,
         test_a_threads_name_stays_out, test_what_the_guard_refuses_stays_behind,
         test_prepared, test_lock_deleted, test_hurry, test_batch_of_others, test_forgotten_failure, test_leases,
         test_shared_entry, test_additions, test_protocol, test_removals, test_install, test_urls)


def run(number: int) -> tuple[str, list[str]]:
    """One test's report and failures, in a process of its own: a test puts
    made-up functions into the modules it tests."""
    test = TESTS[number]
    failures.clear()
    text = io.StringIO()
    with contextlib.redirect_stdout(text):
        print(f"land-test: {test.__name__}")
        test()
    return text.getvalue(), list(failures)


def main() -> int:
    found = []
    with concurrent.futures.ProcessPoolExecutor(
            mp_context=multiprocessing.get_context("spawn"), max_tasks_per_child=1) as pool:
        for report, wrong in pool.map(run, range(len(TESTS))):
            print(report, end="", flush=True)
            found += wrong
    for f in found:
        print(f"land-test: FAILED: {f}", file=sys.stderr)
    if not found:
        print("land-test: passed")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
