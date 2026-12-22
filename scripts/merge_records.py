# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Merge the project's records when both sides only added entries to them (D221; `just merge-records`).

    git merge origin/master    (stops on a conflict)
    just merge-records         (settles what it can, and stages it)

Nearly every feature adds a decision, a bug or a checked item at the same
place of the same few documents, and git calls that a conflict every time,
though neither side touched the other's text. This settles exactly two kinds
of conflict, in the documents of RECORDS alone:

- both sides added whole entries at one place, and the base has nothing
  there: both are kept, numbered ones (`### D221. ...`) in the order of their
  numbers, and each side's in the order that side has them;
- both sides added bugs to the same rows of the family table of
  docs/bug-ledger.md: the rows get the bugs of both, counted anew.

Everything else stays a conflict: an entry both sides changed, a number taken
twice, text that is no whole entry, any other file. scripts/land.py uses the
same function for a landing. Standard library and git only.
"""

from __future__ import annotations

import re
import subprocess
import sys
import tempfile
from pathlib import Path

RECORDS = {
    "TODO.md",
    "docs/architecture.md",
    "docs/bug-ledger.md",
    "docs/check-ledger.md",
    "docs/open-questions.md",
    "docs/verification-ledger.md",
    "docs/verification.md",
}

HUNK = re.compile(
    r"^<<<<<<< [^\n]*\n(.*?)^\|\|\|\|\|\|\| [^\n]*\n(.*?)^=======\n(.*?)^>>>>>>> [^\n]*\n", re.M | re.S
)
# An entry starts with a heading, or with a list item at the margin that is a
# task or a numbered question.
ENTRY = re.compile(r"#{2,6} |- \[[ x]\] |- \*\*Q\d+\.")
NUMBERED = re.compile(r"(#{2,6} )([A-Z]*)(\d+)\.")
BUGS = re.compile(r"\| (\d+): (B\d+(?:, B\d+)*) \|")


class Unsettled(Exception):
    """The conflict is a person's or an agent's to settle; why."""


def added(ours: str, theirs: str) -> str:
    """Two additions at one place, both kept."""
    sides = []
    for text in (ours, theirs):
        body = text.strip("\n")
        if not ENTRY.match(body):
            raise Unsettled("an addition that is no whole entry")
        lead = len(text) - len(text.lstrip("\n"))
        sides.append((lead, len(text) - lead - len(body), body))
    if sides[0][:2] != sides[1][:2]:
        raise Unsettled("additions that do not start and end alike")
    lead, tail, _ = sides[0]
    bodies = [body for _, _, body in sides]
    heads = [NUMBERED.match(body) for body in bodies]
    if heads[0] and heads[1] and heads[0].group(1, 2) == heads[1].group(1, 2):
        mark = re.escape("".join(heads[0].group(1, 2)))
        first, second = (
            [(int(re.match(rf"{mark}(\d+)", e)[1]), e.strip("\n"))  # type: ignore[index]
             for e in re.split(rf"(?m)^(?={mark}\d+\.)", body) if e.strip()]
            for body in bodies
        )
        numbers = [n for n, _ in first + second]
        if len(set(numbers)) != len(numbers):
            raise Unsettled(f"a number both sides took: {sorted(n for n in numbers if numbers.count(n) > 1)[0]}")
        # As two sorted lists merge, so entries a side holds out of the order
        # of their numbers stay as that side has them.
        bodies = []
        while first and second:
            bodies.append((first if first[0][0] < second[0][0] else second).pop(0)[1])
        bodies += [e for _, e in first + second]
    return "\n" * lead + "\n\n".join(bodies) + "\n" * tail


def rows(ours: str, base: str, theirs: str) -> str:
    """Rows of the family table to which both sides added bugs."""
    sides = [text.splitlines() for text in (ours, base, theirs)]
    if len({len(side) for side in sides}) != 1:
        raise Unsettled("lines both sides changed")
    out = []
    for row in zip(*sides):
        found = [BUGS.search(line) for line in row]
        if not all(found):
            raise Unsettled("lines both sides changed")
        lists = [m[2].split(", ") for m in found if m]
        if any(int(m[1]) != len(bugs) for m, bugs in zip(found, lists) if m):
            raise Unsettled("a row of the family table counts its bugs wrongly")
        if not (set(lists[1]) <= set(lists[0]) and set(lists[1]) <= set(lists[2])):
            raise Unsettled("a bug taken out of a row of the family table")
        rest = [BUGS.sub("|#|", line) for line in row]
        if rest[0] != rest[1] and rest[2] != rest[1]:
            raise Unsettled("a row of the family table both sides changed")
        bugs = sorted({*lists[0], *lists[2]}, key=lambda bug: int(bug[1:]))
        kept = rest[2] if rest[0] == rest[1] else rest[0]
        out.append(kept.replace("|#|", f"| {len(bugs)}: {', '.join(bugs)} |") + "\n")
    return "".join(out)


def merge(ours: bytes, base: bytes, theirs: bytes) -> bytes:
    """The three versions of a record merged; Unsettled where that takes a
    decision."""
    with tempfile.TemporaryDirectory() as tmp:
        names = []
        for name, data in (("ours", ours), ("base", base), ("theirs", theirs)):
            (Path(tmp) / name).write_bytes(data)
            names.append(name)
        # With the base shown, git leaves a conflict whole: without, it
        # would split two entries at the lines they happen to share.
        done = subprocess.run(["git", "merge-file", "-p", "--diff3", *names], cwd=tmp, capture_output=True)
    if done.returncode < 0 or done.returncode >= 128:
        raise Unsettled(done.stderr.decode(errors="replace").strip() or "git merge-file failed")
    text = done.stdout.decode("utf-8")

    def settle(hunk: re.Match[str]) -> str:
        mine, before, other = hunk.group(1, 2, 3)
        return rows(mine, before, other) if before.strip() else added(mine, other)

    return HUNK.sub(settle, text).encode("utf-8")


def main() -> int:
    """Settle the records in conflict in the merge under way."""

    def git(*args: str) -> bytes:
        return subprocess.run(["git", *args], cwd=root, check=True, capture_output=True).stdout

    root = Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], check=True, capture_output=True,
                               text=True).stdout.strip())
    left = []
    for path in git("diff", "--name-only", "--diff-filter=U", "-z").decode().split("\0"):
        if not path:
            continue
        try:
            if path not in RECORDS:
                raise Unsettled("no record")
            versions = [git("show", f":{stage}:{path}") for stage in (2, 1, 3)]
            merged = merge(*versions)
        except (Unsettled, subprocess.CalledProcessError) as why:
            left.append(path)
            print(f"merge-records: {path} is yours to settle: {why}")
            continue
        (root / path).write_bytes(merged)
        git("add", "--", path)
        print(f"merge-records: {path} holds both sides' entries")
    return 1 if left else 0


if __name__ == "__main__":
    sys.exit(main())
