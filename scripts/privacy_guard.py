# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Keeps what names a person or their computer out of commits and pushes.

    just privacy                 look through every tracked and staged file,
                                 and have git ask this before it commits and
                                 pushes, in all worktrees of the clone

Git's hooks call it as `pre-commit`, `commit-msg FILE` and `pre-push REMOTE
URL`, `just land` as `landing COMMIT FILE...`, check.yml as `commits`, for
those that are not on master, and `just gh` as `gh PROGRAM ARGUMENT...`, which
runs it if it may. `install` only has git ask. All refuse:

- the user name and the computer's name of the machine they run on, and every
  line of `.git/privacy/words`, a list that never leaves the machine, in any
  case and as UTF-8 or UTF-16, in files, their names, messages and branches.
  A line `allow PATH: LINE` of that list lets the file PATH hold LINE, word
  for word, and nothing else anywhere;
- a home folder of anybody but the made-up people of the tests;
- links to an agent's session, project or page, and the ids of those and of
  the account;
- branches that Claude Code named: a thread's of a project, and those that end
  in a random code or a session's id;
- a time zone other than UTC in a commit, which says where somebody lives
  (`git config kyubi.anyTimeZone true` allows it);
- what machines leave behind (compiled Python, databases, logs, dumps, keys),
  and any binary file of a kind the repository does not hold yet;
- commits listed in `.git/old-commits`, which were taken out of the history.

What it finds is named by its kind and never printed: that would put it into a
log. It cannot read what a picture shows. It fails closed: if it cannot look,
nothing is committed or pushed. A copy runs from `.git/privacy`, so a branch
from before it existed is held to it too. Standard library and git only.
"""

from __future__ import annotations

import io
import os
import re
import shutil
import socket
import subprocess
import sys
import zipfile
import zlib
from collections.abc import Iterable, Iterator
from pathlib import Path

sys.dont_write_bytecode = True

# A branch with an older copy does not put it in the place of a newer one.
VERSION = 3

HOOKS = ("pre-commit", "commit-msg", "pre-push")
# User and computer names that say nothing about anybody.
NOBODY = {"root", "runner", "runneradmin", "user", "admin", "administrator", "system", "localhost", "ubuntu", "claude"}
# The home folders that files may name: CI's, and made-up people's.
HOMES = NOBODY | {"kai", "tester", "someone", "example", "kyubi", "name", "you", "me", "alice", "bob", "public",
                  "default", "vscode", "linuxbrew", "username", "some"}
HOME = re.compile(rb"(?:[A-Za-z]:|/[a-z]|/mnt/[a-z])(?:\\{1,4}|/)[Uu]sers(?:\\{1,4}|/)([\w.-]+)"
                  rb"|(?<![\w.:-])/(?:home|Users)/([\w.-]+)(?=[/\"'`\s])")
# An id of Claude's is a word for its kind, "_01" and some twenty letters.
SESSION = re.compile(rb"^Claude-Session:"
                     rb"|claude\.ai/[^\s\"'<>()\[\]]*?(?<![\w-])(?=[\w-]*[0-9A-Z])[\w-]{16,}"
                     rb"|\bsession_[0-9A-Za-z]{20,}|(?<![0-9A-Za-z])[a-z]{2,12}_01[0-9A-Za-z]{18,}", re.MULTILINE)
# The branch that a thread of a Claude project starts on: whoever can see the
# project can tell from it whose repository this is. A branch is refused for
# the word alone, and a text for a whole name, so that rules can be written.
THREAD = "project-thread"
THREAD_NAME = re.compile(rb"project-thread-\w{4,}", re.IGNORECASE)
# Other sessions start on claude/<words>-<code>. The code was the session's own
# id once, and is five letters and digits or six since; a prefix other than
# claude/ can be set. What looks like a code is none if the documents use it.
CODE = re.compile(r"[0-9A-Za-z]{5,6}")
LONG_CODE = re.compile(r"(?=.*[0-9])(?=.*[a-z])[0-9A-Za-z]{16,}|.*[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")
# `claude/x`, `origin/claude/x`, and whatever git calls a branch in a merge.
BRANCH_IN_TEXT = re.compile(r"(?<![\w.-])(?:[\w.-]+/)*claude/[\w./-]*\w|(?<=branch ')[^'\s]+(?=')")
# What Claude Code tells its commands of the account and the session.
AGENT_IDS = ("CLAUDE_CODE_ACCOUNT_UUID", "CLAUDE_CODE_ORGANIZATION_UUID", "CLAUDE_CODE_REMOTE_SESSION_ID",
             "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CONTAINER_ID")
ZONE = re.compile(rb"^(?:author|committer|tagger) .* ([+-]\d{4})$", re.MULTILINE)
LEFT_BEHIND = re.compile(
    r"(?:^|/)(?:__pycache__|\.venv|node_modules|\.DS_Store|Thumbs\.db|desktop\.ini|\.env(?:\.[^/]*)?|\.netrc|id_(?:rsa|ed25519)[^/]*)(?:/|$)"
    r"|\.(?:pyc|pyo|pyd|pdb|dll|exe|so|dylib|obj|o|rlib|rmeta|log|dmp|mdmp|core|sqlite3?(?:-\w+)?|db|bundle|lnk|pem|key|p12|pfx|swp|orig|rej|etl)$",
    re.IGNORECASE)
BINARY = re.compile(
    r"\.(?:png|jpe?g|webp|avif|heic|gif|tiff|ico|bmp|mp4|m4a|mov|mkv|webm|mp3|ogg|wav|flac|ttf|otf|woff2|pdf|zip|br)$"
    r"|^fuzz/seeds/", re.IGNORECASE)
MOST = 64 * 1024 * 1024
# What the list lets one file hold, as a whole line.
ALLOWED = re.compile(r"allow ([^:]+): (.*\S)\s*")


class Refused(Exception):
    """Why nothing is committed or pushed."""


def git(*args: str, data: bytes | None = None) -> bytes:
    done = subprocess.run(["git", *args], input=data, capture_output=True)
    if done.returncode != 0:
        raise Refused(f"git {args[0]} failed: {done.stderr.decode(errors='replace').strip()[:300]}")
    return done.stdout


def home_of_git() -> Path:
    """The .git folder that all worktrees of the clone share."""
    return Path(git("rev-parse", "--path-format=absolute", "--git-common-dir").decode().strip())


def homes(data: bytes, low: bytes) -> Iterator[re.Match[bytes]]:
    """The home folders in `data`, which is `low` in lower case. The pattern
    over all of it would take minutes for the history of a long document."""
    for word in (b"users", b"/home/"):
        at = low.find(word)
        while at >= 0:
            yield from HOME.finditer(data[max(0, at - 16):at + 96])
            at = low.find(word, at + 1)


class Private:
    """What this machine knows and nobody else should."""

    def __init__(self) -> None:
        env = os.environ.get
        names = {
            "this machine's user name": {env("USERNAME"), env("USER"), env("LOGNAME"), Path.home().name},
            "this machine's name": {env("COMPUTERNAME"), env("HOSTNAME"), socket.gethostname().split(".")[0]},
            # The same id goes by several words, such as session_ and cse_.
            "an id of the agent's account or session": {(env(key) or "").rsplit("_", 1)[-1] for key in AGENT_IDS},
        }
        self.allowed: dict[str, set[bytes]] = {}
        words = home_of_git() / "privacy" / "words"
        if words.is_file():
            listed = set()
            for line in words.read_text(encoding="utf-8").splitlines():
                if allowed := ALLOWED.fullmatch(line):
                    self.allowed.setdefault(allowed[1], set()).add(allowed[2].encode("utf-8"))
                elif not line.startswith("#"):
                    listed.add(line.strip())
            names["a word of .git/privacy/words"] = listed
        self.needles: list[tuple[str, bytes]] = []
        for what, found in names.items():
            for name in found:
                if not name or len(name) < 4 or name.lower() in NOBODY:
                    continue
                low = name.lower()
                self.needles += [(what, low.encode("utf-8")), (what, low.encode("utf-16-le"))]
        self.ascii = all(needle.isascii() for _, needle in self.needles)

    def but_allowed(self, path: str, data: bytes) -> bytes:
        """`data` of the file at `path`, without the lines it may hold."""
        allowed = self.allowed.get(path)
        if not allowed:
            return data
        return b"\n".join(line for line in data.split(b"\n") if line.strip() not in allowed)

    def in_bytes(self, data: bytes) -> Iterator[str]:
        low = data.lower()
        seen = {what for what, needle in self.needles if needle in low}
        if not (self.ascii or data.isascii()):
            # bytes.lower() leaves letters outside ASCII as they are.
            text = data.decode("utf-8", "ignore").lower().encode("utf-8")
            seen |= {what for what, needle in self.needles if needle in text}
        yield from sorted(seen)
        for found in homes(data, low):
            name = (found[1] or found[2]).decode("utf-8", "replace").strip(".").lower()
            if len(name) > 1 and name not in HOMES:
                yield "a home folder that is no made-up person's"
                break
        if (b"claude" in low or b"session_" in low or b"_01" in low) and SESSION.search(data):
            yield "a link to an agent's session, or an id of Claude's"
        if THREAD.encode() in low and THREAD_NAME.search(data):
            yield "the name of a Claude project's thread"


def unpacked(path: str, data: bytes) -> Iterator[bytes]:
    """`data`, and what lies compressed in it, as far as it is known how."""
    yield data
    if data.startswith(b"\x89PNG\r\n\x1a\n"):
        at = 8
        while at + 8 <= len(data):
            size, kind = int.from_bytes(data[at:at + 4], "big"), data[at + 4:at + 8]
            body = data[at + 8:at + 8 + size]
            if kind in (b"zTXt", b"iTXt", b"iCCP"):
                for start in [m.start() for m in re.finditer(rb"\x78[\x01\x5e\x9c\xda]", body)]:
                    try:
                        yield zlib.decompressobj().decompress(body[start:], MOST)
                        break
                    except zlib.error:
                        continue
            at += size + 12
    elif data.startswith(b"PK\x03\x04"):
        try:
            with zipfile.ZipFile(io.BytesIO(data)) as archive:
                for inside in archive.infolist():
                    yield inside.filename.encode()
                    if inside.file_size <= MOST and not inside.flag_bits & 1:
                        yield archive.read(inside)
        except (zipfile.BadZipFile, zlib.error, NotImplementedError, EOFError):
            return


def look(private: Private, path: str, data: bytes) -> list[str]:
    """What is wrong with a file."""
    wrong: list[str] = []
    if LEFT_BEHIND.search(path):
        wrong.append("a kind of file that machines leave behind")
    elif b"\0" in data and not BINARY.search(path):
        wrong.append("a binary file of a kind the repository does not hold (BINARY in scripts/privacy_guard.py)")
    wrong += [f"{what}, in its name" for what in private.in_bytes(path.encode())]
    for part in unpacked(path, data):
        wrong += private.in_bytes(private.but_allowed(path, part))
    return list(dict.fromkeys(wrong))


def blobs(wanted: Iterable[tuple[str, str]]) -> Iterator[tuple[str, bytes]]:
    """The contents of (object, path)s."""
    paths = dict.fromkeys(wanted)
    if not paths:
        return
    asked = "".join(f"{blob}\n" for blob, _ in paths).encode()
    done = subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    assert done.stdin is not None and done.stdout is not None
    import threading  # noqa: PLC0415

    def ask(to: io.BufferedWriter = done.stdin) -> None:  # type: ignore[assignment]
        to.write(asked)
        to.close()

    threading.Thread(target=ask, daemon=True).start()
    for blob, path in paths:
        head = done.stdout.readline().decode().split()
        if len(head) != 3:
            raise Refused(f"git has no object {blob[:9]} for {path!r}")
        data = done.stdout.read(int(head[2]))
        done.stdout.read(1)
        yield path, data


def raw(*args: str) -> list[tuple[str, str]]:
    """The (object, path)s that a `git diff… --raw -z` says were written."""
    fields = git(*args).decode("utf-8", "surrogateescape").split("\0")
    found = []
    for head, path in zip(fields[::2], fields[1::2], strict=False):
        _, mode, _, blob, _ = head.lstrip(":").split(" ")
        if mode != "160000":
            found.append((blob, path))
    return found


def of_commits(new: list[str]) -> list[tuple[str, str]]:
    """The (object, path)s that any of the commits wrote."""
    out = git("diff-tree", "--stdin", "-r", "-m", "--root", "--no-commit-id", "--no-renames", "--diff-filter=ACMRT",
              "--raw", "-z", "--no-abbrev", data="".join(f"{commit}\n" for commit in new).encode())
    fields = iter(out.decode("utf-8", "surrogateescape").split("\0"))
    found = {}
    for head in fields:
        if not head.startswith(":"):
            continue
        _, mode, _, blob, _ = head.lstrip(":").split(" ")
        path = next(fields)
        if mode != "160000":
            found[blob, path] = None
    return list(found)


def shown(path: str, private: Private) -> str:
    """A path to say, unless it is what may not be said."""
    return "a file" if any(private.in_bytes(path.encode())) else path


def check_files(private: Private, files: Iterable[tuple[str, str]]) -> list[str]:
    wrong = []
    for path, data in blobs(files):
        wrong += [f"{shown(path, private)}: {what}" for what in look(private, path, data)]
    return wrong


def coded(branch: str) -> bool:
    """Whether a branch's name ends in a code that says nothing of its task."""
    if branch.startswith("refs/tags/"):  # Claude Code makes none.
        return False
    branch = re.sub(r"^(?:refs/heads/)?(?:land/)?", "", branch)
    last = re.split(r"[-_/]", branch)[-1]
    if LONG_CODE.fullmatch(last) or LONG_CODE.fullmatch(branch):
        return True
    if branch == last or not CODE.fullmatch(last) or last.isdigit():
        return False

    def documents_hold(*pattern: str) -> bool:
        return subprocess.run(["git", "grep", "-q", *pattern, "HEAD", "--", "*.md"], capture_output=True).returncode == 0

    # Small letters alone are a word where no document can say otherwise.
    return not documents_hold("-wiF", "-e", last) and (not re.fullmatch("[a-z]+", last) or documents_hold("-e", "."))


def check_branch(private: Private, *names: str) -> list[str]:
    """What is wrong with the names of a branch."""
    wrong = [f"a branch's name: {what}" for name in names for what in private.in_bytes(name.encode())]
    if any(THREAD in name.lower() for name in names) or any(map(coded, names)):
        wrong.append("a branch's name: Claude Code made it up (a thread's name, or a random code at the end), and it can "
                     "be traced to an account. Name the branch after its task, in words: git branch -m <task>. An "
                     "ordinary last word of five or six letters that no document uses looks the same: take another")
    return wrong


def check_message(private: Private, data: bytes) -> list[str]:
    """What is wrong with a message, such as git's own for a merge."""
    wrong = list(private.in_bytes(data))
    if any(map(coded, set(BRANCH_IN_TEXT.findall(data.decode("utf-8", "replace"))))):
        wrong.append("the name of a branch that Claude Code made up")
    return wrong


def zones(data: bytes) -> list[str]:
    """Whether a commit or a tag says in which time zone it was made. CI has
    nobody to tell, and a fork's commits are its own matter."""
    if os.environ.get("CI") or not set(ZONE.findall(data.split(b"\n\n", 1)[0])) - {b"+0000", b"-0000"}:
        return []
    allowed = subprocess.run(["git", "config", "--type=bool", "--get", "kyubi.anyTimeZone"], capture_output=True)
    return [] if allowed.stdout.strip() == b"true" else [
        "a time zone that is not UTC, which says where somebody lives. Set TZ=UTC; for a commit that is made: "
        "TZ=UTC git commit --amend --no-edit --reset-author. Or allow it: git config kyubi.anyTimeZone true"]


def check_commits(private: Private, new: list[str]) -> list[str]:
    """What is wrong with commits: their files, names and messages."""
    wrong = [f"commit {commit[:9]}: {what}, in its message or its author"
             for commit, data in blobs((commit, commit) for commit in new)
             for what in (*check_message(private, data), *zones(data))]
    return wrong + (check_files(private, of_commits(new)) if new else [])


def gone(tip: str) -> list[str]:
    """Whether a tip holds commits that were taken out of the history."""
    listed = home_of_git() / "old-commits"
    if not listed.is_file():
        return []
    old = set(listed.read_text(encoding="utf-8").split())
    if old.isdisjoint(git("rev-list", tip).decode().split()):
        return []
    return [f"{tip[:9]} holds commits that were taken out of the history (.git/old-commits)"]


def new_commits(tip: str) -> list[str]:
    known = git("for-each-ref", "--format=%(objectname)", "refs/remotes/origin/master", "refs/privacy/seen")
    without = [f"^{sha}" for sha in known.decode().split()]
    return git("rev-list", tip, *without).decode().split()


def pre_commit() -> list[str]:
    against = "HEAD"
    if subprocess.run(["git", "rev-parse", "--verify", "--quiet", "HEAD"], capture_output=True).returncode != 0:
        against = git("hash-object", "-t", "tree", "--stdin", data=b"").decode().strip()
    by = b"author " + git("var", "GIT_AUTHOR_IDENT").strip()
    return zones(by) + check_files(Private(), raw("diff-index", "--cached", "--no-renames", "--diff-filter=ACMRT",
                                                  "--raw", "-z", "--no-abbrev", against))


def commit_msg(file: str) -> list[str]:
    said = b"\n".join(line for line in Path(file).read_bytes().splitlines() if not line.startswith(b"#"))
    return [f"the message: {what}" for what in check_message(Private(), said)]


def pre_push(lines: Iterable[str]) -> list[str]:
    private, wrong = Private(), []
    for line in lines:
        local_ref, sha, remote_ref, _ = line.split()
        if set(sha) == {"0"}:  # It goes, and a name that got out has to.
            continue
        wrong += check_branch(private, *(ref for ref in (local_ref, remote_ref) if ref.startswith("refs/")))
        kind = git("cat-file", "-t", sha).decode().strip()
        if kind == "tag":
            data = git("cat-file", "tag", sha)
            wrong += [f"tag {sha[:9]}: {what}" for what in (*check_message(private, data), *zones(data))]
        elif kind != "commit":
            wrong.append(f"{sha[:9]} is a {kind}, not a commit")
            continue
        wrong += gone(sha) or check_commits(private, new_commits(sha))
    return wrong


def landing(tip: str, *messages: str) -> list[str]:
    """What `just land` asks before anything leaves: the same as a push, with
    the files of the messages. The hooks have to be there."""
    install()
    private = Private()
    branch = subprocess.run(["git", "symbolic-ref", "--quiet", "--short", "HEAD"], capture_output=True, text=True)
    wrong = check_branch(private, branch.stdout.strip()) + gone(tip) + check_commits(private, new_commits(tip))
    for file in messages:
        wrong += commit_msg(file)
    return wrong


# What of gh publishes nothing, by its second word; questions have to pass,
# since a name that got out has to be found.
ASKS = {"view", "list", "status", "watch", "download", "checks", "diff", "delete", "cancel", "rerun"}
# Arguments of gh that name a branch: `--head x`, `--head=x`, `-f ref=x`.
REF_FLAGS = ("--head", "--ref", "--base", "--branch", "-H", "-B", "-r")
REF_ARGUMENT = re.compile(r"(?:--(?:head|ref|base|branch)=|-[HBr]|(?:-[a-zA-Z]*[fF]|--(?:raw-)?field=)?(?:head|ref|base|branch)=)(.+)")


def publishes(args: tuple[str, ...]) -> bool:
    """Whether a call of gh may put something on GitHub."""
    if args[:1] != ("api",):
        return not (args[:1] == ("search",) or args[1:2] and args[1] in ASKS)
    method, sends = "", False
    for flag, arg in zip(("", *args), args, strict=False):
        said = re.fullmatch(r"(?:-X|--method)=?(\w+)", arg)
        method = said[1] if said else arg if flag in ("-X", "--method") else method
        sends |= bool(re.match(r"-[a-zA-Z]*[fF]|--(?:raw-)?field|--input", arg))
    return method.upper() not in ("GET", "HEAD") and (sends or method.upper() not in ("", "DELETE"))


def github(program: str, *args: str) -> int:
    """Runs gh, unless what it would publish may not get out: the title of a
    run, a comment, a pull request, and the files and the pipe it reads."""
    if not publishes(args):
        return subprocess.run([program, *args]).returncode
    piped = None
    if (any(re.fullmatch(r"-|-[a-zA-Z]*F-|--[\w-]+=-|(?:.*=)?@-", arg) for arg in args) or args[:2] == ("gist", "create")
            or args[:2] == ("workflow", "run") and "--json" in args):
        piped = sys.stdin.buffer.read()
    # A cloud machine's gh (scripts/cloud.sh) is called anywhere, and asks the
    # guard of one clone. gh itself is to see its surroundings as they are.
    env, clone = dict(os.environ), os.environ.pop("KYUBI_GUARD_REPO", None)
    env.pop("KYUBI_GUARD_REPO", None)
    if clone:
        os.environ["GIT_DIR"] = clone
    private, said, refs = Private(), ["\n".join(args).encode(), piped or b""], []
    for flag, arg in zip(("", *args), args, strict=False):
        # `file`, `--body-file=file`, `-Ffile`, `-F body=@file`.
        for name in {arg, arg.partition("=")[2], arg.rpartition("@")[2], arg[2:]}:
            try:
                if name and len(name) < 1000 and Path(name).is_file():
                    said.append(Path(name).read_bytes())
            except (OSError, ValueError):
                continue
        named = REF_ARGUMENT.fullmatch(arg)
        refs += [named[1]] if named else [arg] if flag in REF_FLAGS else []
    wrong = [f"what gh would send: {what}" for data in said for what in check_message(private, data)]
    wrong += check_branch(private, *(ref.rpartition(":")[2] for ref in refs))
    return report(wrong) or subprocess.run([program, *args], input=piped, env=env).returncode


def tree() -> list[str]:
    """Every tracked file as it is staged."""
    listed = git("ls-files", "--stage", "-z").decode("utf-8", "surrogateescape").split("\0")
    files = []
    for line in filter(None, listed):
        head, path = line.split("\t", 1)
        mode, blob, _ = head.split(" ")
        if mode != "160000":
            files.append((blob, path))
    return check_files(Private(), files)


def install() -> None:
    """Has git ask a copy of this file, in every worktree of the clone."""
    common = home_of_git()
    copy = common / "privacy" / "guard.py"
    copy.parent.mkdir(exist_ok=True)
    held = re.search(r"^VERSION = (\d+)$", copy.read_text(encoding="utf-8"), re.MULTILINE) if copy.is_file() else None
    here = Path(__file__).resolve()
    if here != copy.resolve() and (held is None or int(held[1]) <= VERSION):
        shutil.copyfile(here, copy)
    # With a hooks folder of its own git would never look here.
    set_to = subprocess.run(["git", "config", "--get", "core.hooksPath"], capture_output=True, text=True).stdout.strip()
    if set_to:
        raise Refused(f"core.hooksPath is set to {set_to!r}, so git would not ask the guard; unset it")
    for hook in HOOKS:
        file = common / "hooks" / hook
        file.parent.mkdir(exist_ok=True)
        text = SHIM.replace("HOOK", hook)
        if not file.is_file() or file.read_text(encoding="utf-8", errors="replace") != text:
            if file.is_file() and "privacy" not in file.read_text(encoding="utf-8", errors="replace"):
                shutil.move(file, file.with_suffix(".before-privacy-guard"))
            file.write_text(text, encoding="utf-8", newline="\n")
            file.chmod(0o755)
    # "Merge branch 'x' into y" would tell y, a name that need not get out.
    if subprocess.run(["git", "config", "--get", "merge.suppressDest"], capture_output=True).stdout.strip() != b"**":
        git("config", "merge.suppressDest", "**")
    words = copy.parent / "words"
    if not words.is_file():
        words.write_text("# One word or phrase a line that no commit may hold. This file stays on this machine.\n",
                         encoding="utf-8")


SHIM = """#!/bin/sh
# Written by `just privacy` (scripts/privacy_guard.py). Nothing is let through
# where the guard cannot run.
guard="$(git rev-parse --git-common-dir)/privacy/guard.py"
for python in "uv run --no-project --quiet python" python3 python; do
    if $python -c "import sys; sys.exit(sys.version_info < (3, 10))" >/dev/null 2>&1 </dev/null; then
        exec $python -B "$guard" HOOK "$@"
    fi
done
echo "privacy: no Python to run $guard with; nothing is let through" >&2
exit 1
"""


def main(args: list[str]) -> int:
    match args:
        case []:
            if not os.environ.get("CI"):
                install()
            wrong = tree()
        case ["install"]:
            install()
            wrong = []
        case ["commits"]:
            wrong = check_branch(Private(), os.environ.get("GITHUB_REF_NAME", ""))
            wrong += check_commits(Private(), new_commits("HEAD"))
        case ["landing", tip, *messages]:
            wrong = landing(tip, *messages)
        case ["branch"]:
            on = subprocess.run(["git", "symbolic-ref", "--quiet", "--short", "HEAD"], capture_output=True, text=True)
            wrong = check_branch(Private(), on.stdout.strip())
        case ["commits", tip, base]:
            wrong = check_commits(Private(), git("rev-list", tip, f"^{base}").decode().split())
        case ["gh", program, *rest]:
            return github(program, *rest)
        case ["pre-commit", *_]:
            wrong = pre_commit()
        case ["commit-msg", file, *_]:
            wrong = commit_msg(file)
        case ["pre-push", *_]:
            wrong = pre_push(filter(None, (line.strip() for line in sys.stdin)))
        case _:
            print(__doc__)
            return 2
    return report(wrong)


def report(wrong: list[str]) -> int:
    for what in list(dict.fromkeys(wrong))[:40]:
        print(f"privacy: {what}", file=sys.stderr)
    if wrong:
        print("privacy: REFUSED. Take it out; don't go past this with --no-verify (AGENTS.md).", file=sys.stderr)
    return 1 if wrong else 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Refused as why:
        print(f"privacy: {why}; nothing is let through", file=sys.stderr)
        sys.exit(1)
    except Exception as why:  # noqa: BLE001  (its text may hold what it read)
        print(f"privacy: the guard broke ({type(why).__name__}); nothing is let through", file=sys.stderr)
        sys.exit(1)
