# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Test `just land` and `just app-install` without GitHub (D93).

    uv run --no-project python scripts/land-test.py   (`just land-test`)

scripts/land.py runs against a bare git repository in a temporary directory,
with gh's answers made up here: a landing is one commit on the latest master
with the branch's changes merged, CI's failure lands nothing, the lock is
free afterwards either way, a second thread waits for the first and a dead
thread's lock is taken over, a conflict stops before anything is pushed, and
a frozen spec lands as a commit of its own. scripts/app-install.py installs,
replaces and rolls back made-up files in a temporary directory.
scripts/origin_repo.py reads the forms a remote's URL takes.
scripts/attention.py lists a workflow by its newest verdict. Standard library
and git only.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import importlib.util
import io
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import attention  # noqa: E402
import land  # noqa: E402
import origin_repo  # noqa: E402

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
        self.on_wait = lambda: None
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

    def move_master(self, **files: str) -> None:
        """Another thread's commit on origin's master."""
        self.git("fetch", "-q", "origin", "master")
        self.git("checkout", "-q", "--detach", "FETCH_HEAD")
        self.commit("someone else", **files)
        self.git("push", "-q", "origin", "HEAD:master")
        self.git("checkout", "-q", "t3/work")

    def remote(self, ref: str) -> str:
        return self.git("ls-remote", "origin", ref).split("\t")[0]

    def gh(self, _env: object, *args: str) -> object:
        if args[:2] == ("run", "view"):
            return {"jobs": [{"databaseId": 2, "name": "gate", "conclusion": self.conclusion, "status": "completed"},
                             {"databaseId": 3, "name": "gui-windows", "conclusion": "failure", "status": "completed"}]}
        if "--branch" in args:
            return [{"databaseId": 1, "workflowName": "ci", "status": "completed",
                     "conclusion": self.conclusion, "event": "push"}]
        stamp = "2026-01-01T00:00:00Z" if self.holder_gone else "2999-01-01T00:00:00Z"
        return [{"status": "completed", "updatedAt": stamp}]

    def land(self, first: str | None = None) -> tuple[int, str]:
        land.ROOT = self.clone
        land.gh_json = self.gh
        attention.show = lambda _env: print("attention shown")
        land.time.sleep = lambda _seconds: self.on_wait()
        origin_repo.environment = lambda: {"GH_REPO": "owner/name"}
        args = argparse.Namespace(message=str(self.tmp / "message"),
                                  first=[first, str(self.tmp / "spec")] if first else None)
        text = io.StringIO()
        with contextlib.redirect_stdout(text):
            try:
                return land.land(args), text.getvalue()
            except land.Stop as stop:
                return stop.status, f"{text.getvalue()}{stop}"


@contextlib.contextmanager
def sandbox():
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        yield Sandbox(Path(tmp))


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
        expect("and what is open on master is listed", "attention shown" in report, True)
        expect("as one commit on the master that moved", box.git("rev-parse", "origin/master^"), before)
        expect("with its own message", box.git("log", "-1", "--format=%B", "origin/master"), "Land the feature")
        expect("holding its last state and the other thread's", (
            box.git("show", "origin/master:b"), box.git("show", "origin/master:c")), ("b2", "theirs"))
        expect("the lock is free again", box.remote(land.LOCK), "")
        expect("the branch's copy on origin is gone", box.remote("refs/heads/t3/work"), "")
        expect("the worktree has not moved", box.git("rev-parse", "HEAD"), head)
        expect("a failed trial job is only noted", "gui-windows is failure" in report, True)
        expect("landing it again has nothing to land", box.land()[0], 2)


def test_failure() -> None:
    with sandbox() as box:
        box.commit("broken", b="b\n")
        before = box.remote("refs/heads/master")
        box.conclusion = "failure"
        status, report = box.land()
        expect("a failed gate fails the landing", (status, "gate" in report), (1, True))
        expect("leaves master alone", box.remote("refs/heads/master"), before)
        expect("and frees the lock", box.remote(land.LOCK), "")


def test_lock() -> None:
    with sandbox() as box:
        box.commit("mine", b="b\n")
        box.git("push", "-q", "origin", f"master:{land.LOCK}")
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
        box.commit("mine", b="b\n")
        box.git("push", "-q", "origin", f"master:{land.LOCK}")
        box.holder_gone = True
        status, report = box.land()
        expect("a dead thread's lock is taken over", (status, "is gone" in report), (0, True))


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
    }

    def gh(_env: object, *args: str) -> object:
        if args[0] == "workflow":
            return [{"id": int(n), "path": f".github/workflows/w{n}.yml"} for n in runs]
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
        "issue 5, filed by a workflow",
        "code scanning alert 7",
    ])
    expect("what cannot be read is said", unread, ["Dependabot alerts: gh: disabled (HTTP 403)"])


def main() -> int:
    for test in (test_attention, test_landing, test_failure, test_lock, test_refusals, test_two_commits, test_install, test_urls):
        test()
    for f in failures:
        print(f"land-test: FAILED: {f}", file=sys.stderr)
    if not failures:
        print("land-test: passed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
