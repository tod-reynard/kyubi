# SPDX-FileCopyrightText: 2027 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check that no interface text names the user's own account "You" (D1230).

Where people are listed or named, an account of the user is there by its
display name, like anybody else. This scan reads the string literals of
kyubi's own Rust code and the text of the mockups, and reports the forms
that stand in a person's place: "You" alone, "You: " before a message,
"You, Mika and Ren", "Mika (you)", "You reacted". A sentence that speaks to
the user ("You are not in this room") has none of these forms and passes.
It is a lint, not a parser: it cannot find every wording.

Standard library only; run as
`uv run --no-project python scripts/own-name-check.py` (`just lint` does).
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

# The crates with text of kyubi's own; the others hold vendored code.
CRATES = "crates/kyubi*"
MOCKUPS = "docs/design"

# A text that has one of the forms and names nobody: the file, the text, and
# why it is right.
ALLOWED: dict[tuple[str, str], str] = {
    ("crates/kyubi-matrix/src/account/own_reads_tests.rs", "you"): "the body of a message",
}

FORMS = re.compile(
    r"""
      ^\s*[Yy]ou\s*:?\s*$                     # the name alone, or before a message
    | ^You:\s                                 # "You: see you there"
    | ^You(?:,|\sand)\s(?:\{|[A-Z])           # "You, Mika", "You and {name}"
    | \(you\)                                 # "Mika (you)"
    | ^You\s(?:reacted|said|wrote|replied)\b  # what a person did
    """,
    re.VERBOSE,
)

# Comments and raw strings first, so that a quote in one opens no string.
TOKENS = re.compile(
    r"""
      //[^\n]* | /\*.*?\*/
    | \br(?P<hashes>\#*)"(?P<raw>.*?)"(?P=hashes)
    | '(?:\\.|[^\\'\n])'
    | "(?P<text>(?:[^"\\]|\\.)*)"
    """,
    re.VERBOSE | re.DOTALL,
)

# In a mockup: the text between tags and the strings of its scripts.
# Each form on its own, since an apostrophe in a text would hide what follows.
MARKUP = [re.compile(form) for form in (r">([^<>]*)<", r"'([^'\n]*)'", r'"([^"\n]*)"', r"`([^`\n]*)`")]

WRONG = (
    "You", "you", "You: ", "You: {text}", "You, Mika", "You and {name}",
    "{name} (you)", "You reacted",
)
RIGHT = (
    "You are not in this room", "You can join it again at any time.", "you may not",
    "invited you", "You, too, can read this", "Your server", "Me", "me", "You left it",
)


def rust_texts(source: str):
    for token in TOKENS.finditer(source):
        text = token["text"] if token["text"] is not None else token["raw"]
        if text is not None:
            yield token.start(), text


def mockup_texts(source: str):
    for form in MARKUP:
        for found in form.finditer(source):
            yield found.start(1), found[1]


def findings(root: Path):
    files = [(path, rust_texts) for path in sorted(root.glob(f"{CRATES}/**/*.rs"))]
    files += [(path, mockup_texts) for path in sorted((root / MOCKUPS).rglob("*.html"))]
    if len(files) < 100:
        sys.exit(f"own-name-check: only {len(files)} files found: is this the repository?")
    for path, texts in files:
        name = path.relative_to(root).as_posix()
        source = path.read_text(encoding="utf-8")
        lines = set()
        for at, text in texts(source):
            if FORMS.search(text) and (name, text) not in ALLOWED:
                lines.add((source.count("\n", 0, at) + 1, text.strip()[:60]))
        for line, text in sorted(lines):
            yield f"{name}:{line}: {text!r}"


def main() -> int:
    for text, wrong in [(t, True) for t in WRONG] + [(t, False) for t in RIGHT]:
        if bool(FORMS.search(text)) != wrong:
            sys.exit(f"own-name-check: the check itself is wrong about {text!r}")
    found = list(findings(Path(__file__).resolve().parent.parent))
    for line in found:
        print(line, file=sys.stderr)
    if found:
        print(
            "own-name-check: name the account as anybody else is named (D1230). A text that "
            "names nobody goes in ALLOWED, with the reason.",
            file=sys.stderr,
        )
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
