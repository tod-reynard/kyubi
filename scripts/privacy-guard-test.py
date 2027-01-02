# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Try to get a private word past scripts/privacy_guard.py.

    uv run --no-project python scripts/privacy-guard-test.py   (`just privacy-test`)

In a temporary repository with a remote beside it and a made-up user name:
each way that a name could leave is tried through git itself, with the hooks
that the guard installs. Standard library and git only.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

GUARD = Path(__file__).resolve().parent / "privacy_guard.py"
# Put together here, so that this file holds neither.
NAME = "Zor" + "blax"
THREAD = "project-" + "thread-" + "a1b2c3"
ID = "_01" + "AbCdEfGhIjKlMnOpQrStUv"
STRANGER = "C:" + "\\Users\\" + "Quentin\\code"
failures: list[str] = []


def run(where: Path, *args: str, data: str | None = None) -> subprocess.CompletedProcess[str]:
    env = {k: v for k, v in os.environ.items() if k not in ("CI", "USER", "LOGNAME", "GIT_DIR", "GIT_INDEX_FILE")}
    env |= {"TZ": "UTC", "CLAUDE_CODE_REMOTE_SESSION_ID": "cse_" + "9z" * 12, "USERNAME": NAME, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
    return subprocess.run(args, cwd=where, env=env, input=data, capture_output=True, text=True, encoding="utf-8")


def expect(label: str, got: object, want: object) -> None:
    if got == want:
        print(f"privacy-test: ok: {label}")
    else:
        failures.append(f"{label}: {got!r}, not {want!r}")


def refused(label: str, done: subprocess.CompletedProcess[str]) -> None:
    said = done.stdout + done.stderr
    expect(f"{label} is refused, unnamed", (done.returncode != 0, "privacy:" in said, NAME.lower() in said.lower()),
           (True, True, False))


def png(text: bytes) -> bytes:
    body = b"Comment\0\0" + zlib.compress(text)
    return b"\x89PNG\r\n\x1a\n" + len(body).to_bytes(4, "big") + b"zTXt" + body + bytes(4)


def ruleset() -> None:
    """The branches that GitHub refuses by itself: none with an ordinary name,
    and of Claude Code's most."""
    file = json.loads((GUARD.parent.parent / ".github" / "repository.json").read_text(encoding="utf-8"))
    patterns = file["rulesets"]["no-thread-names"]["conditions"]["ref_name"]["include"]
    # Ruby's File.fnmatch with FNM_PATHNAME, as far as the patterns use it.
    forms = [re.compile(re.escape(p).replace(r"\*\*/", "(?:[^/]+/)*").replace(r"\*", "[^/]*")
                        .replace(r"\[", "[").replace(r"\]", "]").replace(r"\-", "-")) for p in patterns]
    hits = lambda name: any(form.fullmatch(f"refs/heads/{name}") for form in forms)  # noqa: E731
    for name in ("master", "ci/landing", "land/0123456789ab", "claude/hash-by-sha256", "switch-to-argon2", "drop-base64",
                 "tidy-the-facade", "land/issue-123456", "claude/Fix-typos", "claude/matrix-sdk-0.21", "land/claude/spell-checking"):
        expect(f"GitHub lets {name} be made", hits(name), False)
    for name in (f"claude/{THREAD}", f"land/claude/{THREAD}", f"a/{THREAD}/b", "claude/brave-noether-2MaZ1",
                 "land/claude/brave-noether-EhDOB", "dev/brave-noether-91qsjn", "claude/brave-noether-x7k2q",
                 "claude/mend-the-list-011AbCdEfGhIjKlMnOpQrSt"):
        expect(f"GitHub refuses a made-up name of {len(name)} letters", hits(name), True)


def main() -> int:
    ruleset()
    with tempfile.TemporaryDirectory(prefix="guard-") as folder:
        repo, remote = Path(folder) / "clone", Path(folder) / "remote.git"
        repo.mkdir()
        git = lambda *args: run(repo, "git", *args)  # noqa: E731
        run(Path(folder), "git", "init", "-q", "--bare", str(remote))
        git("init", "-q", "-b", "work")
        for key, value in (("user.name", "A"), ("user.email", "a@example.org"), ("core.autocrlf", "false")):
            git("config", key, value)
        git("remote", "add", "origin", str(remote))
        (repo / "a.txt").write_text("fine\n", encoding="utf-8")
        git("add", "-A")
        expect("the guard passes a clean tree and installs itself", run(repo, sys.executable, str(GUARD)).returncode, 0)
        expect("a clean commit goes", git("commit", "-qm", "Clean").returncode, 0)
        expect("a clean push goes", git("push", "-q", "origin", "work").returncode, 0)

        with zipfile.ZipFile(Path(folder) / "z.zip", "w", zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("inside.txt", f"/home/{NAME}/x" * 9)
        ways = {
            "the name in a text": ("b.txt", f"by {NAME.upper()}\n".encode()),
            "the name in UTF-16": ("b.txt", f"by {NAME}\n".encode("utf-16")),
            "the name in a munged path": ("b.txt", f"C--Users-{NAME.lower()}-Code\n".encode()),
            "the name in a file's name": (f"{NAME}.txt", b"fine\n"),
            "the name packed in a picture": ("b.png", png(NAME.encode())),
            "the name packed in a zip": ("b.zip", (Path(folder) / "z.zip").read_bytes()),
            "somebody else's home": ("b.txt", STRANGER.encode()),
            "somebody else's home, escaped": ("b.json", STRANGER.replace("\\", "\\\\").encode()),
            "somebody's home right behind a made-up one": ("b.txt", ("C:" + "/Users/kai " + STRANGER).encode()),
            "compiled Python": ("__pycache__/b.cpython-314.pyc", b"fine"),
            "a log": ("b.log", b"fine"),
            "an unknown kind of binary": ("b.bin", b"a\0b"),
            "a session's link": ("b.txt", b"https://claude.ai/code/" + b"session_" + b"0123456789abcdefghij"),
            "a project's link": ("b.txt", ("https://claude.ai/code/project/" + "chan" + ID + "?thread=x").encode()),
            "a page's link": ("b.txt", ("https://claude.ai/" + "artifact/" + "U1aB2cD3eF4gH5iJ6kL7mN").encode()),
            "a bare id of Claude's": ("b.txt", ("see cmsg" + ID + ".").encode()),
            "this session's id under another word": ("b.txt", ("session-" + "9z" * 12).encode()),
            "a thread's name": ("b.txt", f"on claude/{THREAD}, yesterday".encode()),
        }
        for label, (path, data) in ways.items():
            file = repo / path
            file.parent.mkdir(exist_ok=True)
            file.write_bytes(data)
            git("add", "-A", "-f")
            refused(f"{label}, on a commit,", git("commit", "-qm", "More"))
            # Past the first hook, as from a clone without one.
            git("commit", "-q", "--no-verify", "-m", "More")
            refused(f"{label}, on a push,", git("push", "-q", "origin", "work"))
            # Taken out by a later commit it would still be in the history.
            git("rm", "-qf", "--", path)
            git("commit", "-q", "--no-verify", "-m", "Less")
            refused(f"{label}, on a push after it was removed,", git("push", "-q", "origin", "work"))
            git("reset", "-q", "--hard", "origin/work")

        (repo / "a.txt").write_text("more\n", encoding="utf-8")
        refused("the name in a message", git("commit", "-qam", f"Thank {NAME}"))
        git("commit", "-q", "--no-verify", "-am", f"Thank {NAME}")
        refused("the name in a pushed message", git("push", "-q", "origin", "work"))
        git("reset", "-q", "--hard", "origin/work")
        refused("the name in a branch", git("push", "-q", "origin", f"work:refs/heads/{NAME}/x"))
        for ref in (f"claude/{THREAD}", f"land/claude/{THREAD}", f"{THREAD.upper()}/x", THREAD[:-7],
                    "claude/brave-noether-2MaZ1", "land/claude/brave-noether-EhDOB", "dev/brave-noether-9849c2",
                    "claude/mend-the-list-011AbCdEfGhIjKlMnOpQrSt",
                    "claude/list-123e4567-e89b-12d3-a456-426614174000"):
            refused(f"a branch that Claude Code named ({len(ref)} letters)",
                    git("push", "-q", "origin", f"work:refs/heads/{ref}"))
        (repo / "words.md").write_text("Hashes are of SHA256, and the inbox holds them.\n", encoding="utf-8")
        git("add", "words.md")
        git("commit", "-qm", "Use some words")
        for ref in ("claude/hash-by-sha256", "claude/mend-the-inbox", "claude/some-crate-0.21", "claude/mend-the-list", "again", "fix-issue-12345"):
            expect(f"{ref} goes", git("push", "-q", "--dry-run", "origin", f"work:refs/heads/{ref}").returncode, 0)
        refused("a code of small letters alone", git("push", "-q", "origin", "work:refs/heads/claude/mend-the-list-zxqedl"))
        sha = git("rev-parse", "work").stdout.strip()
        expect("a commit by its hash goes", git("push", "-q", "--dry-run", "origin", f"{sha}:refs/heads/again").returncode, 0)
        for said in ("Merge branch 'claude/brave-noether-2MaZ1'", "Merge branch 'dev/brave-noether-9849c2'",
                     "Merge remote-tracking branch 'origin/claude/brave-noether-2MaZ1'",
                     "Merge pull request #5 from someone/claude/brave-noether-2MaZ1",
                     "See refs/heads/claude/brave-noether-2MaZ1"):
            refused(f"the message {said[:24]}…", git("commit", "-q", "--allow-empty", "-m", said))
        git("tag", "-a", "v0.1.0-beta1", "-m", "Merge branch 'claude/brave-noether-2MaZ1'")
        refused("a tag that says so", git("push", "-q", "origin", "v0.1.0-beta1"))
        git("tag", "-f", "-a", "v0.1.0-beta1", "-m", "Fine")
        expect("a tag's name goes", git("push", "-q", "--dry-run", "origin", "v0.1.0-beta1").returncode, 0)
        run(remote, "git", "update-ref", f"refs/heads/claude/{THREAD}", git("rev-parse", "work").stdout.strip())
        expect("one that got out can be deleted", git("push", "-q", "origin", f":refs/heads/claude/{THREAD}").returncode, 0)
        git("switch", "-q", "-c", f"claude/{THREAD}")
        refused("a landing from a branch with a thread's name", run(repo, sys.executable, str(GUARD), "landing", "HEAD"))
        refused("CI's look at such a branch", run(repo, "git", "-c", f"alias.ci=!GITHUB_REF_NAME=claude/{THREAD} "
                                                  f"'{Path(sys.executable).as_posix()}' '{GUARD.as_posix()}' commits", "ci"))
        git("commit", "-q", "--allow-empty", "-m", "Ours")
        git("branch", "side", "work")
        git("switch", "-q", "side")
        git("commit", "-q", "--allow-empty", "-m", "Theirs")
        git("switch", "-q", f"claude/{THREAD}")
        expect("a merge goes", git("merge", "-q", "--no-edit", "side").returncode, 0)
        expect("and does not name the branch it is on", git("log", "-1", "--format=%s").stdout.strip(), "Merge branch 'side'")
        git("switch", "-q", "side")
        git("commit", "-q", "--allow-empty", "-m", "More of theirs")
        refused("a merge that names a thread's branch", git("merge", "-q", "--no-edit", f"claude/{THREAD}"))
        git("merge", "--abort")
        git("switch", "-q", "work")
        git("branch", "-qD", "side", f"claude/{THREAD}")

        abroad = ("-c", "alias.abroad=!TZ=Etc/GMT-9 git commit -q --allow-empty -m Fine", "abroad")
        refused("a commit in another time zone", git(*abroad))
        git("-c", "alias.abroad=!TZ=Etc/GMT-9 git commit -q --no-verify --allow-empty -m Fine", "abroad")
        refused("a push of one", git("push", "-q", "origin", "work"))
        git("commit", "-q", "--allow-empty", "--amend", "--no-edit", "--reset-author")
        expect("one made again as the guard says goes", git("push", "-q", "--dry-run", "origin", "work").returncode, 0)
        git("-c", "alias.abroad=!TZ=Etc/GMT-9 git commit -q --no-verify --allow-empty -m Fine", "abroad")
        git("config", "kyubi.anyTimeZone", "true")
        expect("who allows it may", git("push", "-q", "--dry-run", "origin", "work").returncode, 0)
        git("config", "--unset", "kyubi.anyTimeZone")
        git("reset", "-q", "--hard", "origin/work")

        # A gh that says what it was called with, and what it was piped.
        stub = Path(folder) / "gh.py"
        stub.write_text("import sys\nprint('SENT', sys.argv[1:], '' if sys.stdin.isatty() else sys.stdin.read())\n", encoding="utf-8")
        program = stub.with_suffix(".cmd" if os.name == "nt" else ".sh")
        program.write_text(f'@"{sys.executable}" "{stub}" %*\n' if os.name == "nt" else
                           f'#!/bin/sh\nexec "{sys.executable}" "{stub}" "$@"\n', encoding="utf-8")
        program.chmod(0o755)
        gh = lambda *args, data="": run(repo, sys.executable, str(GUARD), "gh", str(program), *args, data=data)  # noqa: E731
        made_up = "claude/brave-noether-2MaZ1"
        body = Path(folder) / "body.md"
        body.write_text(f"Asked for in {THREAD}\n", encoding="utf-8")
        for label, args in {
            "a run's title": ("workflow", "run", "on-ci.yml", "--ref", "x", "-f", f"run=echo {NAME}"),
            "a run on a thread's branch": ("workflow", "run", "on-ci.yml", "--ref", f"claude/{THREAD}"),
            "a run's inputs from a pipe": ("workflow", "run", "on-ci.yml", "--ref", "b", "--json"),
            "a pull request": ("pr", "create", "--body", "https://claude.ai/code/project/" + "chan" + ID),
            "a pull request from a made-up branch": ("pr", "create", f"--head=someone:{made_up}"),
            "a pull request's title with one": ("pr", "create", "--title", f"Merge {made_up}"),
            "a long text": ("pr", "create", "--body", "long " * 900 + NAME),
            "a text in a file": ("pr", "create", "--body-file", str(body)),
            "a text in a file, in one word": ("pr", "create", f"--body-file={body}"),
            "a text in a file, in fewer letters": ("issue", "comment", "1", f"-F{body}"),
            "a text from a pipe": ("issue", "comment", "1", "-F-"),
            "a field from a file": ("api", "repos/a/b/issues", "-F", f"body=@{body}"),
            "a field from a pipe": ("api", "repos/a/b/issues", "-F", "body=@-"),
            "a request from a file": ("api", "-X", "POST", "repos/a/b/issues", "--input", str(body)),
            "a request from a pipe": ("api", "-XPOST", "repos/a/b/issues", "--input", "-"),
            "a field behind another flag": ("api", "repos/a/b/issues", f"-iftitle={THREAD}"),
            "a request whose last method sends": ("api", "x", "-X", "GET", "-XPOST", "-f", f"title={THREAD}"),
            "a commit that deletes a file": ("api", "-X", "DELETE", "repos/a/b/contents/x", "-f", f"message={THREAD}"),
            "a branch made by the API": ("api", "repos/a/b/git/refs", "-f", f"ref=refs/heads/{made_up}"),
            "a gist from a pipe": ("gist", "create"),
            "a flag's value that is a question's word": ("issue", "-t", "view", "create", "--body", THREAD),
        }.items():
            done = gh(*args, data=f"by {NAME}")
            refused(f"{label} through gh", done)
            expect("and gh was not called", "SENT" in done.stdout, False)
        for args in (("workflow", "run", "on-ci.yml", "--ref", "work", "-f", "run=just check"),
                     ("pr", "create", "--title", "Fine", "--body", "a long text " * 400),
                     ("api", f"repos/a/b/branches/claude/{THREAD}"),
                     ("api", "-X", "GET", "repos/a/b/actions/runs", "-f", f"branch=claude/{THREAD}"),
                     ("api", "-X", "DELETE", f"repos/a/b/git/refs/heads/claude/{THREAD}"),
                     ("api", "-X", "PUT", "repos/a/b/rulesets/12345", "-f", "name=x"),
                     ("run", "list", "--branch", f"claude/{THREAD}")):
            expect(f"gh {' '.join(args)[:60]} goes", (gh(*args).returncode, "SENT" in gh(*args).stdout), (0, True))
        expect("gh gets what was piped", "body 1" in gh("api", "x", "--input", "-", data="body 1").stdout, True)

        git("tag", "-a", "v1", "-m", f"by {NAME}")
        refused("the name in a tag", git("push", "-q", "origin", "v1"))
        git("config", "user.email", f"{NAME}@host.example")
        git("commit", "-q", "--no-verify", "--allow-empty", "-m", "Fine")
        refused("the name in an author's address", git("push", "-q", "origin", "work"))
        git("config", "user.email", "a@example.org")
        git("reset", "-q", "--hard", "origin/work")

        words = repo / ".git" / "privacy" / "words"
        with words.open("a", encoding="utf-8") as file:
            file.write("Grüner Weg\n")
        (repo / "a.txt").write_text("GRÜNER WEG 5\n", encoding="utf-8")
        refused("a word of the machine's own list", git("commit", "-qam", "More"))
        with words.open("a", encoding="utf-8") as file:
            file.write("allow a.txt: GRÜNER WEG 5\n")
        for path, text, label in (("a.txt", "GRÜNER WEG 5, and more", "a longer line than the list allows"),
                                  ("a.txt", "GRÜNER WEG 5\nGrüner Weg", "the word beside the line that is allowed"),
                                  ("c.txt", "GRÜNER WEG 5", "the allowed line in another file")):
            git("reset", "-q", "--hard")
            (repo / path).write_text(f"{text}\n", encoding="utf-8")
            git("add", path)
            refused(label, git("commit", "-qm", "More"))
        git("reset", "-q", "--hard")
        (repo / "a.txt").write_text("One\nGRÜNER WEG 5\n", encoding="utf-8")
        refused("the allowed line in a message", git("commit", "-qam", "GRÜNER WEG 5"))
        expect("a line that the list allows goes", git("commit", "-qam", "More").returncode, 0)
        expect("and is pushed", git("push", "-q", "origin", "work").returncode, 0)
        git("reset", "-q", "--hard", "HEAD")

        other = Path(folder) / "other"
        git("worktree", "add", "-q", "-b", "other", str(other))
        (other / "b.txt").write_text(NAME, encoding="utf-8")
        run(other, "git", "add", "-A")
        refused("the name in another worktree, without the script,", run(other, "git", "commit", "-qm", "More"))

        head = git("rev-parse", "HEAD").stdout
        (repo / ".git" / "old-commits").write_text(head, encoding="utf-8")
        refused("a commit that was taken out", git("push", "-q", "origin", "HEAD:refs/heads/again"))
        (repo / ".git" / "old-commits").unlink()

        guard = repo / ".git" / "privacy" / "guard.py"
        held = guard.read_bytes()
        guard.write_text("raise SystemExit('privacy: broken')", encoding="utf-8")
        git("commit", "-q", "--no-verify", "--allow-empty", "-m", "Fine")
        refused("a push with a broken guard", git("push", "-q", "origin", "work"))
        guard.write_bytes(held)
        expect("and it goes once the guard works", git("push", "-q", "origin", "work").returncode, 0)
        git("config", "core.hooksPath", "elsewhere")
        refused("hooks that git would not find", run(repo, sys.executable, str(GUARD)))
    for failure in failures:
        print(f"privacy-test: FAILED: {failure}", file=sys.stderr)
    print("privacy-test: " + ("failed" if failures else "passed"))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
