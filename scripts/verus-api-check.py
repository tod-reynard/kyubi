# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check the public surface of verified code (`just verify`, D75).

The Verus gate ran with `-V check-api-safety` until 2026-12-12. Of what
that experimental flag refused, kyubi relies on three rules about the
functions and traits a shell can reach (docs/verification.md, How the
shell uses the core):

1. no public exec function has a `requires` clause, since nothing checks
   a precondition at a call from unverified code;
2. no public function returns `impl Trait`;
3. no public trait is declared inside `verus!`, since a spec on a public
   safe trait's method would bind implementations nothing verifies.

This scan reads every `verus!` block under `crates/` and `tor/` and
reports each public item that breaks one. "Public" is a bare `pub`;
`pub(crate)` and narrower are inside the crate, where Verus proves each
call's precondition. Specification, proof and broadcast functions are
not exec code and are skipped. It reads source text as verusfmt lays it
out (a function's clauses on their own lines, its body's `{` on a line
of its own when it has clauses); it is a lint, not a parser.

Standard library only; run as
`uv run --no-project python scripts/verus-api-check.py`.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOTS = ("crates", "tor")
SKIP_DIRS = {"target", "tests", "benches", "examples"}

FN = re.compile(r"^\s*pub\s+(?:const\s+)?(?:exec\s+)?fn\s+(\w+)")
GHOST = re.compile(r"^\s*pub\s+(?:open\s+|closed\s+|uninterp\s+)?(?:spec|proof)\b|^\s*pub\s+broadcast\b")
TRAIT = re.compile(r"^\s*pub\s+(?:unsafe\s+)?trait\s+(\w+)")
CLAUSE = re.compile(r"^\s*(requires|ensures|returns|recommends|decreases|opens_invariants|no_unwind)\b")


def verus_blocks(lines: list[str]):
    """Yield (start, end) line ranges of `verus! { ... }` blocks."""
    i = 0
    while i < len(lines):
        if re.match(r"^\s*(?:\w+::)?verus!\s*\{", lines[i]):
            depth = 0
            for j in range(i, len(lines)):
                depth += lines[j].count("{") - lines[j].count("}")
                if depth <= 0 and j > i:
                    yield i, j
                    i = j
                    break
            else:
                yield i, len(lines) - 1
                return
        i += 1


def signature(lines: list[str], start: int, end: int) -> list[str]:
    """The lines of a function's signature and clauses, up to its body."""
    out = []
    for k in range(start, end + 1):
        line = lines[k]
        out.append(line)
        stripped = line.strip()
        if k > start and stripped == "{":
            break
        if stripped.endswith(";"):
            break
        if k == start and stripped.endswith("{"):
            break
        if k > start and stripped.endswith("{") and not CLAUSE.match(line):
            break
    return out


def check(path: Path, shown: str) -> list[str]:
    text = path.read_text(encoding="utf-8")
    if "verus!" not in text:
        return []
    lines = text.split("\n")
    found = []
    for start, end in verus_blocks(lines):
        for k in range(start, end + 1):
            line = lines[k]
            if line.lstrip().startswith("//"):
                continue
            if m := TRAIT.match(line):
                found.append(f"{shown}:{k + 1}: public trait `{m[1]}` inside verus! (rule 3)")
                continue
            if GHOST.match(line):
                continue
            m = FN.match(line)
            if not m:
                continue
            sig = signature(lines, k, end)
            if any(re.match(r"^\s*requires\b", s) for s in sig):
                found.append(f"{shown}:{k + 1}: public exec fn `{m[1]}` has a `requires` (rule 1)")
            if any("-> impl " in s for s in sig):
                found.append(f"{shown}:{k + 1}: public fn `{m[1]}` returns `impl Trait` (rule 2)")
    return found


def main() -> int:
    repo = Path(__file__).resolve().parent.parent
    found = []
    files = 0
    for root in ROOTS:
        for path in sorted((repo / root).rglob("*.rs")):
            if SKIP_DIRS & set(path.relative_to(repo).parts):
                continue
            files += 1
            found += check(path, path.relative_to(repo).as_posix())
    for line in found:
        print(line)
    print(f"verus-api-check: {files} files, {len(found)} findings")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
