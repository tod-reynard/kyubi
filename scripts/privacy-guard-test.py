# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Try to get a private word past scripts/privacy_guard.py.

    uv run --no-project python scripts/privacy-guard-test.py   (`just privacy-test`)

In a temporary repository with a remote beside it and a made-up user name:
each way that a name could leave is tried through git itself, with the hooks
that the guard installs. Standard library and git only.
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

GUARD = Path(__file__).resolve().parent / "privacy_guard.py"
# Put together here, so that this file holds neither.
NAME = "Zor" + "blax"
STRANGER = "C:" + "\\Users\\" + "Quentin\\code"
failures: list[str] = []


def run(where: Path, *args: str, data: str | None = None) -> subprocess.CompletedProcess[str]:
    env = {k: v for k, v in os.environ.items() if k not in ("CI", "USER", "LOGNAME", "GIT_DIR", "GIT_INDEX_FILE")}
    env |= {"USERNAME": NAME, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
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


def main() -> int:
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
        git("reset", "-q", "--hard")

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
