# SPDX-FileCopyrightText: 2027 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Find settings called by a key they no longer have, and rename them (D1191).

    uv run --no-project python scripts/setting_keys.py          (`just setting-keys-check`, part of `just lint`)
    uv run --no-project python scripts/setting_keys.py --fix    (`just setting-keys`)

`kyubi_settings::RENAMED` (crates/kyubi-settings/src/renamed.rs) lists
each former key with the setting's own. A settings file may go on using a
former one; code, tests and the living documents may not, since a lookup
of a former key finds no setting. This prints each place that does, and
with `--fix` writes the setting's own key there. Run it after merging a
master that renamed settings.

In Rust only strings and comments are read: `network.require_tor` in code
is a field. A group's name alone, a table in a TOML or JSON text and a key
put together from parts are not found. Snapshots are not read: a test
makes them anew.

Records of what was are left alone: the ledgers, the audits, the research,
the decision records and the done items of TODO.md. A line with the words
`former key` is too. Standard library and git only.
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST = "crates/kyubi-settings/src/renamed.rs"

# What is a record, or has former keys on purpose.
LEFT_ALONE = (
    LIST,
    "scripts/setting_keys.py",
    "crates/kyubi-feature-api/tests/it/renamed.rs",
    "crates/kyubi-settings/tests/former_keys.rs",
    # `key_pool.enabled` is a log event there.
    "crates/kyubi-matrix/src/log_events.rs",
    "docs/audits/",
    "docs/research/",
    "docs/bug-ledger.md",
    "docs/check-ledger.md",
    "docs/verification-ledger.md",
)
# Where the records begin in a file that also has living text.
RECORDS_FROM = {
    "TODO.md": "\n## Done",
    "docs/architecture.md": "\n## Decision records",
}
KINDS = {".rs", ".md", ".toml", ".json", ".jsonc", ".yaml", ".yml", ".sh", ".ps1", ".html", ""}

# A comment, a string, a raw string or a character, whichever comes first.
RUST = re.compile(
    r"""//[^\n]*|/\*.*?\*/|b?r(?P<h>\#*)".*?"(?P=h)|b?"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'""",
    re.DOTALL,
)


def renames() -> dict[str, str]:
    """Each former key with the setting's own."""
    text = (ROOT / LIST).read_text(encoding="utf-8")
    table = text[text.index("pub const RENAMED") :]
    table = table[: table.index("];")]
    return dict(re.findall(r'\(\s*"([^"]+)",\s*"([^"]+)",?\s*\)', table))


def rename(text: str, pattern: re.Pattern[str], keys: dict[str, str]) -> str:
    """`text` with each former key in it replaced."""

    def one(match: re.Match[str]) -> str:
        start = text.rfind("\n", 0, match.start()) + 1
        end = text.find("\n", match.end())
        line = text[start : len(text) if end < 0 else end]
        return match[0] if "former key" in line else keys[match[0]]

    return pattern.sub(one, text)


def renamed(path: str, text: str, pattern: re.Pattern[str], keys: dict[str, str]) -> str:
    """The file at `path` with each former key it may not have replaced."""
    if path.endswith(".rs"):
        return RUST.sub(lambda m: rename(m[0], pattern, keys), text)
    end = text.find(RECORDS_FROM[path]) if path in RECORDS_FROM else -1
    head, tail = (text, "") if end < 0 else (text[:end], text[end:])
    return rename(head, pattern, keys) + tail


def main() -> int:
    fix = sys.argv[1:] == ["--fix"]
    if sys.argv[1:] and not fix:
        print(__doc__, file=sys.stderr)
        return 2
    keys = renames()
    longest_first = sorted(map(re.escape, keys), key=len, reverse=True)
    # A key may follow a `\n` written out in a string, and stands in the IDs
    # that the settings editor gives the parts of a row.
    pattern = re.compile(
        rf"(?:(?<![\w.-])|(?<=\\[nrt])|(?<=\.setting\.))(?:{'|'.join(longest_first)})"
        r"(?![\w-]|\.(?!(?:value|link|edit|reset)\b)\w)"
    )
    listed = subprocess.run(
        ["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True
    ).stdout.decode()
    found = 0
    for path in filter(None, listed.split("\0")):
        file = ROOT / path
        if path.startswith(LEFT_ALONE) or file.suffix not in KINDS or not file.is_file():
            continue
        try:
            text = file.read_bytes().decode("utf-8")
        except UnicodeDecodeError:
            continue
        if not pattern.search(text):
            continue
        new = renamed(path, text, pattern, keys)
        if new == text:
            continue
        if fix:
            file.write_bytes(new.encode("utf-8"))
        for number, (was, now) in enumerate(zip(text.split("\n"), new.split("\n")), 1):
            if was != now:
                found += 1
                if not fix:
                    print(f"{path}:{number}: {was.strip()[:120]}")
    if fix:
        print(f"setting keys: {found} lines changed")
        return 0
    if found:
        print(
            f"setting keys: {found} lines call a setting by a key it no longer has; "
            "run `just setting-keys`",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
