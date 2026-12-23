# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Test scripts/upstream.py without the network (D760).

    uv run --no-project python scripts/upstream-test.py   (`just upstream-test`)

The sources' answers and gh's are made up here. Standard library only.
"""

from __future__ import annotations

import datetime
import io
import json
import sys
import tarfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import upstream  # noqa: E402

TODAY = datetime.date(2026, 1, 31)
failures: list[str] = []


def expect(label: str, got: object, want: object) -> None:
    if got != want:
        failures.append(label)
        print(f"FAIL {label}\n  got  {got!r}\n  want {want!r}")


def crate(version: str, day: str, needs: tuple = (), yanked: bool = False) -> dict:
    deps = [{"name": name, "req": req, "kind": kind} for name, req, kind in needs]
    return {"vers": version, "pubtime": f"{day}T00:00:00Z", "yanked": yanked, "deps": deps}


def packed(name: str, version: str, files: dict[str, str]) -> bytes:
    held = io.BytesIO()
    with tarfile.open(fileobj=held, mode="w:gz") as tar:
        for path, text in files.items():
            info = tarfile.TarInfo(f"{name}-{version}/{path}")
            info.size = len(text.encode())
            tar.addfile(info, io.BytesIO(text.encode()))
    return held.getvalue()


GITHUB = "https://api.github.com/repos/o/r"
ANSWERS: dict[str, bytes] = {
    "https://index.crates.io/li/bx/libx": "\n".join(json.dumps(line) for line in (
        crate("0.9.0", "2025-01-01"),
        crate("0.10.0", "2026-01-10", (("dep", "^0.41.1", "normal"), ("dep", "^9", "dev"))),
        crate("0.11.0", "2026-01-11", yanked=True),
        crate("0.12.0-rc.1", "2026-01-12"),
        crate("0.13.0", "2026-01-30"),
    )).encode(),
    "https://index.crates.io/3/a/abc": json.dumps(crate("1.0.0", "2025-01-01")).encode(),
    "https://static.crates.io/crates/libx/libx-0.10.0.crate": packed("libx", "0.10.0", {
        "src/a.rs": "fn one() {\n    Slider\n}\nfn two() {\n    Splitter\n}\n",
    }),
    "https://page.example/x": b"version 1.20",
    f"{GITHUB}/issues/1": b'{"state": "open"}',
    f"{GITHUB}/issues/2": b'{"state": "closed", "state_reason": "completed"}',
    f"{GITHUB}/issues/3": b'{"state": "closed", "state_reason": "not_planned"}',
    f"{GITHUB}/pulls/4": b'{"state": "closed", "merged": true}',
    f"{GITHUB}/pulls/5": b'{"state": "closed", "merged": false}',
    "https://gitlab.example.org/api/v4/projects/a%2Fb%2Fc/issues/6": b'{"state": "opened"}',
    "https://gitlab.example.org/api/v4/projects/a%2Fb%2Fc/merge_requests/7": b'{"state": "merged"}',
}


def fetch(url: str) -> bytes:
    if url not in ANSWERS:
        raise upstream.Unreadable(f"{url}: HTTP 404")
    return ANSWERS[url]


def test_requirements() -> None:
    for requirement, version, want in (
        ("^0.41.1", "0.41.2", True), ("^0.41.1", "0.42.0", False), ("^0.41.1", "0.41.0", False),
        ("^1.2", "1.9.0", True), ("^1.2", "2.0.0", False), ("^0.0.3", "0.0.4", False), ("^0", "0.9.0", True),
        ("=0.1.3", "0.1.5", False), ("=0.1.3", "0.1.3", True), ("~1.2.3", "1.2.9", True), ("~1.2.3", "1.3.0", False),
        (">=0.36.0, <0.43.0", "0.41.1", True), (">=0.36.0, <0.41.0", "0.41.1", False), (">1, <=2.1", "2.1.0", True),
    ):
        expect(f"{requirement} and {version}", upstream.allows(requirement, version), want)


def test_checks() -> None:
    lib = {"crate": "libx", "after": "0.9.0"}
    for label, check, want in (
        ("a release old enough", lib, upstream.ARRIVED),
        ("only one too young after it", lib | {"after": "0.10.0"}, upstream.WAITING),
        ("no release after it", {"crate": "abc", "after": "1.0.0"}, upstream.WAITING),
        ("a crate that is gone", {"crate": "nope", "after": "1.0.0"}, upstream.UNREAD),
        ("source with it", lib | {"file": "src/a.rs", "has": "Splitter"}, upstream.ARRIVED),
        ("source with it elsewhere", lib | {"file": "src/a.rs", "within": r"(?s)fn one.*?\n\}", "has": "Splitter"}, upstream.WAITING),
        ("source without it", lib | {"file": "src/a.rs", "lacks": "Splitter"}, upstream.WAITING),
        ("source that has changed", lib | {"file": "src/a.rs", "within": "fn three", "has": "x"}, upstream.UNREAD),
        ("a file that is gone", lib | {"file": "src/b.rs", "has": "x"}, upstream.UNREAD),
        ("a dependency's version", lib | {"dependency": "dep", "allows": "0.41.5"}, upstream.ARRIVED),
        ("another version", lib | {"dependency": "dep", "allows": "0.42.0"}, upstream.WAITING),
        ("a dependency still there", lib | {"dependency": "dep"}, upstream.WAITING),
        ("a dependency gone", lib | {"dependency": "other"}, upstream.ARRIVED),
        ("a page", {"page": "https://page.example/x", "has": r"1\.21"}, upstream.WAITING),
        ("a page that has it", {"page": "https://page.example/x", "has": r"1\.20"}, upstream.ARRIVED),
        ("an open issue", {"issue": "https://github.com/o/r/issues/1"}, upstream.WAITING),
        ("a closed issue", {"issue": "https://github.com/o/r/issues/2"}, upstream.ARRIVED),
        ("an issue closed as not planned", {"issue": "https://github.com/o/r/issues/3"}, upstream.NEVER),
        ("a merged pull request", {"issue": "https://github.com/o/r/pull/4"}, upstream.ARRIVED),
        ("a pull request closed unmerged", {"issue": "https://github.com/o/r/pull/5"}, upstream.NEVER),
        ("an issue nobody finds", {"issue": "https://github.com/o/r/issues/9"}, upstream.UNREAD),
        ("GitLab's open issue", {"issue": "https://gitlab.example.org/a/b/c/-/issues/6"}, upstream.WAITING),
        ("GitLab's merge request", {"issue": "https://gitlab.example.org/a/b/c/-/merge_requests/7"}, upstream.ARRIVED),
        ("a day that has come", {"date": TODAY}, upstream.ARRIVED),
        ("a day to come", {"date": datetime.date(2026, 2, 1)}, upstream.WAITING),
    ):
        expect(label, upstream.judge(check, TODAY)[0], want)
    expect("the day a young release is old enough", upstream.judge(lib | {"after": "0.10.0"}, TODAY)[1],
           "libx 0.13.0 is out and old enough on 2026-02-06")
    both = [{"date": TODAY}, {"date": datetime.date(2026, 2, 1)}]
    expect("one of two checks is not enough", upstream.look({"check": both}, TODAY)[0], upstream.WAITING)
    dropped = [*both, {"issue": "https://github.com/o/r/issues/3"}]
    expect("what will not come is said at once", upstream.look({"check": dropped}, TODAY)[0], upstream.NEVER)


def entry(**more: object) -> dict:
    return {"for": "a", "holds_up": "b", "then": "c", "check": [{"date": TODAY}]} | more


def test_lint() -> None:
    texts = {
        "TODO.md": "# T\n\n- [ ] One waits: upstream wait\n  `one`.\n\n## Done\n\n- [x] Two, upstream wait `two`.\n",
        "docs/open-questions.md": "- **Q1.** x\n\n## Waiting on upstream\n\n- **Q2.** Theirs.\n\n- **Q3.** *Answered 2026-01-01:* no.\n",
        "deny.toml": '  { id = "RUSTSEC-1", reason = "upstream wait `one`" },\n  { id = "RUSTSEC-2", reason = "x" },\n',
        "crates/a.rs": "// Waits, upstream wait `three`.\n",
    }
    wrong = upstream.lint({"one": entry(), "two": entry(), "nice": entry(nice=True)}, texts)
    for line, part in zip(wrong, ("the entries are not in the order", "crates/a.rs: names the upstream wait `three`",
                                  "names two as", "docs/open-questions.md: \"- **Q2.**", "RUSTSEC-2"), strict=True):
        expect(f"what is wrong names {part}", part in line, True)
    for words, waits in (
        ("This waits for its next release.", True), ("It is to be reported upstream.", False),
        ("See https://github.com/o/r/issues/1.", True), ("An upstream\n  change would do.", True),
        ("The task waits for the owner.", False), ("Read upstream's source.", False),
        ("Each replacement or upstream change is an item of its own.", False),
    ):
        found = upstream.lint({}, {"TODO.md": f"- [ ] {words}\n"})
        expect(f"an item that says: {words}", bool(found), waits)
    link = "https://github.com/o/r/issues/1"
    checked = {"one": entry(nice=True, check=[{"issue": link}])}
    for words, lacks in ((f"See {link}.", 0), (f"See {link}0.", 1)):
        found = upstream.lint(checked, {"TODO.md": f"- [ ] {words}\n"})
        expect(f"an item that links an issue, with one checked: {words}", len(found), lacks)
    for label, more in (
        ("no check", {"check": []}), ("a crate without a version", {"check": [{"crate": "x"}]}),
        ("a pattern without a place", {"check": [{"crate": "x", "after": "1.0.0", "has": "x"}]}),
        ("a wrong pattern", {"check": [{"page": "https://x", "has": "("}]}),
        ("a link that is no issue", {"check": [{"issue": "https://github.com/o/r"}]}),
        ("an unknown key", {"why": "x"}), ("a report that is sent", {"report": "sent"}),
    ):
        expect(f"an entry with {label} is refused", len(upstream.wrong_entry("x", entry(**more))) >= 1, True)
    expect("a right entry", upstream.wrong_entry("x", entry(report="not sent")), [])


def test_issue() -> None:
    found = [("one", upstream.ARRIVED, entry(), ["https://github.com/o/r/issues/2 is closed"])]
    body = upstream.issue_body(found)
    outside = "".join(body.split("```")[::2])
    expect("the issue links no other project", "github.com" in outside, False)
    expect("but names what was seen", "seen:       https://github.com/o/r/issues/2 is closed" in body, True)
    calls: list[tuple[str, ...]] = []
    held: list[dict] = []

    def gh(*args: str, given: str | None = None) -> str:
        calls.append(args[:2])
        return json.dumps(held) if args[:2] == ("issue", "list") else ""

    real, upstream.gh = upstream.gh, gh
    try:
        for label, before, now, want in (
            ("nothing found, none open", [], [], []),
            ("the first find opens one", [], found, [("label", "create"), ("issue", "create")]),
            ("the same again says nothing", [{"number": 1, "body": body.replace("\n", "\r\n")}], found, []),
            ("a new one is told", [{"number": 1, "body": "old"}], found, [("issue", "edit"), ("issue", "comment")]),
            ("one fewer is not", [{"number": 1, "body": body + "### `two`"}], found, [("issue", "edit")]),
            ("and none closes it", [{"number": 1, "body": body}], [], [("issue", "close")]),
        ):
            calls.clear()
            held[:] = before
            upstream.keep_issue(now)
            expect(label, calls[1:], want)
    finally:
        upstream.gh = real


if __name__ == "__main__":
    upstream.fetch = fetch
    for test in (test_requirements, test_checks, test_lint, test_issue):
        test()
    print(f"upstream-test: {len(failures)} failed" if failures else "upstream-test: passed")
    sys.exit(bool(failures))
