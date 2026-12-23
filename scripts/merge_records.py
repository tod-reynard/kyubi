# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Merge the project's records when both sides only added to them (D221 to D226; `just merge-records`).

    git merge origin/master    (stops on a conflict)
    just merge-records         (settles what it can, and stages it)

Nearly every feature adds a decision, a bug or a checked item at the same
place of the same few documents, and git calls that a conflict every time,
though neither side touched the other's text. This settles these kinds of
conflict alone. In the documents of RECORDS:

- both sides added whole entries at one place, and the base has nothing
  there: both are kept, numbered ones (`### D221. ...`) in the order of their
  numbers, and each side's in the order that side has them;
- both sides added bugs to the same rows of the family table of
  docs/bug-ledger.md: the rows get the bugs of both, counted anew;
- both sides added rows to a table or items to a list, one line each: both are
  kept, by their numbers where each has one;
- each side took out whole entries that the other left as they were, such as
  the open items of TODO.md that each finished: all of them go (D224);
- each side changed other rows of a table, whose first cells stay: each row is
  as the side that changed it has it (D225).

An entry with a heading that both sides added, word for word, stands once,
wherever each put it; one heading over two texts is a conflict (B174).

In LISTS, documents that list the verified components or the actions in
sentences and tables, in rows of a record's table, and in the comments of Rust
code: both sides added words, and took none out.

In Rust code: both sides added lines where the base has none, or names to one
import. Each addition stands there without the other, so one after the other
does too, and CI compiles and tests the result like any landing. Two imports
from one path that share a name become one. rustfmt puts it in order.

The automation protocol's number, in its crate and in its schema's snapshot:
both sides raised it, and the side that lands second gets one that is higher
than the landed one (D226). The schema's test judges the result.

Everything else stays a conflict: a number taken twice, code that either side
changed, words that either took out, any other file.
scripts/land.py uses the same function for a landing. Standard library and git
only, but for rustfmt, and for rumdl after a merged sentence; without them
those stay conflicts.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import tempfile
import textwrap
from collections import Counter
from functools import partial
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
LISTS = {"docs/implementation/verus.md", "docs/ui-and-keyboard.md"}
# Where the automation protocol's number stands, and the lines that hold it.
PROTOCOL = {
    "crates/kyubi-automation-proto/src/lib.rs",
    "crates/kyubi-automation-proto/tests/it/snapshots/it__the_protocol_schema_is_pinned_with_its_version.snap",
}
VERSION = re.compile(r'(pub const PROTOCOL_VERSION: u32 = |  "protocol_version": )(\d+)([;,])\n')
# This checkout, whose pins and settings the formatters use.
ROOT = Path(__file__).resolve().parent.parent

HUNK = re.compile(
    r"^<<<<<<< [^\n]*\n(.*?)^\|\|\|\|\|\|\| [^\n]*\n(.*?)^=======\n(.*?)^>>>>>>> [^\n]*\n", re.M | re.S
)
# An entry starts with a heading, or with a list item at the margin that is a
# task or a numbered question.
ENTRY = re.compile(r"#{2,6} |- \[[ x]\] |- \*\*Q\d+\.")
NUMBERED = re.compile(r"(#{2,6} )([A-Z]*)(\d+)\.")
BUGS = re.compile(r"\| (\d+): (B\d+(?:, B\d+)*) \|")


# One line that is an entry by itself: a table's row or a list's item, with its
# number if it has one.
LINE = re.compile(r"(\| |\s*- )(?:\[?(\d+)[. ])?")
# What starts each line of a comment in Rust, or of a paragraph in Markdown.
PROSE = {".rs": re.compile(r"\s*//[/!]? "), ".md": re.compile(r" *(?![ |#>]|[+*-] |```|\d+\. )")}
# A line that is nothing but an import, or a part of one.
IMPORT = re.compile(r"\s*(?:pub(?:\([a-z]+\))? )?use [\w:{}*, ]+;?|\s+\w[\w{}*, ]*(?:::\w[\w{}*, ]*)*(?:::)?,?|\};")
# Whole imports, and one of them: its path, and the one name or the names in
# braces, without braces in those.
USES = re.compile(r"(?:\s*(?:pub(?:\([a-z]+\))? )?use [^;#/]+;\n)+")
USE = re.compile(r"(\s*(?:pub(?:\([a-z]+\))? )?use (?:\w+::)+)(\w+(?: as \w+)?|\{[\w\s,]+\});\n")
NAMES = re.compile(r"\w+(?: as \w+)?")
WIDTH = {".rs": 80, ".md": 72}


class Unsettled(Exception):
    """The conflict is a person's or an agent's to settle; why."""


def diff3(ours: bytes, base: bytes, theirs: bytes) -> str:
    """git's merge of three texts, with the base shown in each conflict: git
    leaves such a conflict whole, and would otherwise split two entries at the
    lines they happen to share."""
    with tempfile.TemporaryDirectory() as tmp:
        names = ["ours", "base", "theirs"]
        for name, data in zip(names, (ours, base, theirs)):
            (Path(tmp) / name).write_bytes(data)
        done = subprocess.run(["git", "merge-file", "-p", "--diff3", *names], cwd=tmp, capture_output=True)
    if done.returncode < 0 or done.returncode >= 128:
        raise Unsettled(done.stderr.decode(errors="replace").strip() or "git merge-file failed")
    return done.stdout.decode("utf-8")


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


def sections(text: str) -> list[str]:
    """The text cut before each heading; a line of a code block is none."""
    parts, fenced = [""], False
    for line in text.splitlines(keepends=True):
        fenced ^= line.lstrip().startswith("```")
        if not fenced and re.match(r"#{1,6} ", line):
            parts.append("")
        parts[-1] += line
    return parts


def once(ours: str, theirs: str, merged: str) -> str:
    """The merged text, in which an entry that both sides brought stands once.
    Two features may carry one entry, such as that of a check that failed for
    both, and git keeps both copies where they are at different places."""

    def heads(text: str) -> Counter[str]:
        return Counter(part.partition("\n")[0] for part in sections(text)[1:])

    mine, other, both = heads(ours), heads(theirs), heads(merged)
    twice = {head for head, n in both.items() if n > max(mine[head], other[head])}
    if not twice:
        return merged
    kept: list[str] = []
    seen: dict[str, str] = {}
    for part in sections(merged):
        head, body = part.partition("\n")[0], part.strip()
        if head not in twice:
            kept.append(part)
        elif head not in seen:
            seen[head] = body
            kept.append(part)
        elif seen[head] != body:
            raise Unsettled("one heading over two texts")
    return "".join(kept).rstrip("\n") + "\n"


def lines(ours: str, theirs: str) -> str:
    """Rows of one table or items of one list that both sides added at one
    place, both kept."""
    sides = [text.splitlines(keepends=True) for text in (ours, theirs)]
    heads = [[LINE.match(line) for line in side] for side in sides]
    marks = {head and head[1] for side in heads for head in side}
    if len(marks) != 1 or None in marks:
        raise Unsettled("an addition that is no whole entry")
    numbers = [[int(head[2] or 0) for head in side if head] for side in heads]
    if set(numbers[0]) & set(numbers[1]) - {0}:
        raise Unsettled("a number both sides took")
    ordered = 0 not in numbers[0] + numbers[1] and all(side == sorted(side) for side in numbers)
    both = list(zip(numbers[0] + numbers[1], sides[0] + sides[1]))
    return "".join(line for _, line in (sorted(both, key=lambda entry: entry[0]) if ordered else both))


def removed(ours: str, base: str, theirs: str) -> str:
    """Neighbouring entries of which each side took out others, and changed
    none: those that both left."""
    sides = []
    for text in (ours, base, theirs):
        entries = re.split(rf"(?m)^(?={ENTRY.pattern})", text)
        # The conflict holds whole entries, the last with the empty line after it.
        if entries.pop(0) or not all(entry.endswith("\n\n") for entry in entries):
            raise Unsettled("lines both sides changed")
        sides.append(entries)
    mine, before, other = sides
    if len(set(before)) != len(before) or any(side != [e for e in before if e in side] for side in (mine, other)):
        raise Unsettled("lines both sides changed")
    if set(before) - set(mine) - set(other):
        raise Unsettled("an entry both sides took out")
    return "".join(entry for entry in before if entry in mine and entry in other)


def adds(base: str, *sides: str) -> None:
    """Refuse a side that took a word of the base out, or moved one. The "and"
    of a list moves when the list grows."""
    kept = [word for word in re.findall(r"\w+", base) if word != "and"]
    for side in sides:
        there = iter(re.findall(r"\w+", side))
        if not all(word in there for word in kept):
            raise Unsettled("words one side took out")


def listed(hunk: re.Match[str]) -> str:
    """Words both sides added to a sentence at one place. It may have ended
    there, or its list with "and"."""
    mine, before, other = (hunk[n].split() for n in (1, 2, 3))
    if len(before) == 2 and before[1] == "and" and mine and other:
        # "x and z" became "x, y and z" on one side. On the other, whose list
        # got a new end, it became "x, z".
        short, long = sorted((mine, other), key=len)
        if short != [f"{before[0]},"] or long[0] != short[0] or long[-1] != "and" or len(long) < 3:
            raise Unsettled("words both sides changed")
        mine, before, other = [*long[:-2], f"{long[-2]},"], [], []
    if before:
        # "x." became "x, y." or "x and y." on both sides.
        last = before[-1]
        stem = last[:-1]
        if len(before) != 1 or not (mine and other) or {last[-1], mine[-1][-1], other[-1][-1]} != {"."}:
            raise Unsettled("words both sides changed")
        mine[-1] = mine[-1][:-1]
        first = [side[0] == f"{stem}," or (side[:2] == [stem, "and"] and "and") for side in (mine, other)]
        if not all(first):
            raise Unsettled("words both sides changed")
        if first[1] == "and":
            # This side's list may end with an "and" of its own already.
            joints = [n for n in range(2, len(mine)) if mine[n] == "and" and mine[n - 1].endswith(")")]
            if first[0] == "and":
                mine[:2] = [f"{stem},"]
            elif joints:
                mine[joints[-1] - 1:joints[-1] + 1] = [f"{mine[joints[-1] - 1]},"]
        else:
            if first[0] == "and":
                mine[:2] = [f"{stem},"]
            mine[-1] += ","
        other = other[1:]
    return "".join(f"{word}\n" for word in mine + other)


def together(hunk: re.Match[str]) -> str:
    """What both sides added at one place, one after the other."""
    if hunk[2]:
        raise Unsettled("words both sides changed")
    return hunk[1] + hunk[3]


def words(ours: str, base: str, theirs: str, kind: str) -> str:
    """A stretch of prose, wrapped anew, to which both sides added words."""
    adds(base, ours, theirs)
    sides, starts = [], set()
    for text in (ours, base, theirs):
        found = [PROSE[kind].match(line) for line in text.splitlines()]
        if not all(found):
            raise Unsettled("lines both sides changed")
        starts |= {m[0] for m in found if m}
        sides.append("".join(f"{word}\n" for line, m in zip(text.splitlines(), found) if m
                             for word in line[m.end():].split()).encode())
    if len(starts) != 1:
        raise Unsettled("lines both sides changed")
    start = starts.pop()
    merged = HUNK.sub(listed, diff3(*sides)).split()
    return textwrap.fill(" ".join(merged), WIDTH[kind], initial_indent=start, subsequent_indent=start,
                         break_long_words=False, break_on_hyphens=False) + "\n"


def cells(ours: str, base: str, theirs: str) -> str:
    """Rows of a table of which each side changed others, or to which both
    added words, or rows beside them."""
    sides = [text.splitlines(keepends=True) for text in (ours, base, theirs)]
    if len(sides[1]) > 1 and all([row.split("|")[1] for row in side] == [row.split("|")[1] for row in sides[1]]
                                 for side in sides):
        return "".join(other if mine == before else mine if other == before else cells(mine, before, other)
                       for mine, before, other in zip(*sides))
    adds(base, ours, theirs)
    sides = ["".join(f"{json.dumps(part)}\n" for part in re.findall(r"\S+|\s+", text)).encode()
             for text in (ours, base, theirs)]
    return "".join(json.loads(part) for part in HUNK.sub(together, diff3(*sides)).splitlines())


def imports(ours: str, base: str, theirs: str) -> str:
    """Imports to which both sides added names."""
    adds(base, ours, theirs)
    sides = ["".join(f"{part}\n" for part in re.findall(r"\w+|::|[^\w\s]", text)).encode()
             for text in (ours, base, theirs)]
    return " ".join(HUNK.sub(together, diff3(*sides)).split()) + "\n"


def beside(ours: str, theirs: str) -> str:
    """Lines of Rust that both sides added at one place, one side's after the
    other's. Imports from one path that name the same thing become one, as
    naming it twice does not compile."""
    if not all(USES.fullmatch(side) for side in (ours, theirs)):
        return ours + theirs
    mine, other = ([USE.fullmatch(use) for use in re.findall(r"[^;]+;\n", side)] for side in (ours, theirs))
    out = [use[0] if use else "" for use in mine]
    if not all(mine) or not all(other):
        return ours + theirs
    for use in other:
        names = NAMES.findall(use[2])
        for n, there in enumerate(mine):
            if there[1] == use[1] and set(names) & set(NAMES.findall(there[2])):
                both = dict.fromkeys(NAMES.findall(there[2]) + names)
                out[n] = f"{use[1]}{{{', '.join(both)}}};\n"
                mine[n] = USE.fullmatch(out[n])
                break
        else:
            out.append(use[0])
    return "".join(out)


def tidy(data: bytes, kind: str) -> bytes:
    """A merged file as `just fmt` leaves it."""
    if kind == ".rs":
        call = ["rustfmt", "--config-path", str(ROOT), "--emit", "stdout"]
    else:
        pinned = re.search(r'^rumdl := "uvx (rumdl@[\d.]+)"$', (ROOT / "justfile").read_text(encoding="utf-8"), re.M)
        call = ["uvx", pinned[1] if pinned else "rumdl", "fmt", "--quiet", "--config", str(ROOT / ".rumdl.toml"), "-"]
    try:
        done = subprocess.run(call, cwd=ROOT, input=data, capture_output=True)
    except OSError as why:
        raise Unsettled(f"no {call[0]} here to put the merged text in order") from why
    if done.returncode != 0 or not done.stdout:
        raise Unsettled(f"{call[0]} does not take the merged text")
    return done.stdout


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


def raised(landed: re.Match[str], base: re.Match[str], new: re.Match[str]) -> str:
    """The line of a number that both sides raised, for the side that lands
    second: its own number if that is higher than the landed one, else the
    next."""
    if len({side.group(1, 3) for side in (landed, base, new)}) != 1:
        raise Unsettled("lines both sides changed")
    first, before, second = (int(side[2]) for side in (landed, base, new))
    if not (first > before and second > before):
        raise Unsettled("a number one side lowered")
    return f"{new[1]}{max(second, first + 1)}{new[3]}\n"


def merge(path: str, ours: bytes, base: bytes, theirs: bytes, landed: str = "ours") -> bytes:
    """The three versions of a file merged; Unsettled where that takes a
    decision. `landed` is the side that is on master or lands first."""
    kind = Path(path).suffix
    if path not in RECORDS | LISTS | PROTOCOL and kind != ".rs":
        raise Unsettled("no record")
    reworded = False

    def settle(hunk: re.Match[str]) -> str:
        nonlocal reworded
        mine, before, other = hunk.group(1, 2, 3)
        if path in PROTOCOL:
            numbers = [VERSION.fullmatch(side) for side in (mine, before, other)]
            if all(numbers):
                return raised(*(numbers if landed == "ours" else reversed(numbers)))
            if kind != ".rs":
                raise Unsettled("a schema both sides changed at one place")
        sides = [side.splitlines() for side in (mine, before, other)]

        def all_lines(shape: re.Pattern[str]) -> bool:
            return all(shape.fullmatch(line) for side in sides for line in side)

        if kind == ".rs":
            if not before.strip():
                return beside(mine, other)
            return (imports if all_lines(IMPORT) else partial(words, kind=kind))(mine, before, other)
        if path == "docs/bug-ledger.md" and before.strip():
            return rows(mine, before, other)
        if before.strip() and all_lines(re.compile(r"\|.*\|")):
            return cells(mine, before, other)
        if path in RECORDS:
            if before.strip():
                return removed(mine, before, other)
            whole = ENTRY.match(mine.lstrip("\n"))
            return added(mine, other) if whole or not LINE.match(mine) else lines(mine, other)
        reworded = True
        return words(mine, before, other, kind)

    joined = HUNK.sub(settle, diff3(ours, base, theirs))
    if path in RECORDS:
        joined = once(ours.decode(), theirs.decode(), joined)
    text = joined.encode("utf-8")
    return tidy(text, kind) if kind == ".rs" or reworded else text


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
            versions = [git("show", f":{stage}:{path}") for stage in (2, 1, 3)]
            # What is merged into a feature's branch is master, or lands first.
            merged = merge(path, *versions, landed="theirs")
        except (Unsettled, subprocess.CalledProcessError) as why:
            left.append(path)
            print(f"merge-records: {path} is yours to settle: {why}")
            continue
        (root / path).write_bytes(merged)
        git("add", "--", path)
        print(f"merge-records: {path} holds both sides' additions")
    return 1 if left else 0


if __name__ == "__main__":
    sys.exit(main())
