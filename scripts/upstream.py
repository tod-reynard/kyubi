# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check what kyubi waits for in other projects (D760; `just upstream`).

    just upstream                  check every wait in docs/upstream.toml now
    just upstream <name>...        check these alone
    just upstream-lint             check the list itself, offline (`just lint`)
    upstream.py --issue            what upstream.yml runs each week: also keep
                                   one issue of this repository up to date

docs/upstream.toml says what each entry holds. A wait has arrived when all of
its checks hold. It is reported until its entry is changed or taken out, so
the list is the only state there is.

It reads crates.io, GitHub, GitLab and plain pages, and writes nothing there.
The issue is in this repository, and names other projects' issues in code
alone: GitHub would tell those projects of a link. Without a token GitHub
answers 60 requests an hour; GH_TOKEN is sent to api.github.com alone.
Standard library only, and gh for --issue. Exit status: 0, whatever it found;
1 if the list is wrong.
"""

from __future__ import annotations

import datetime
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import time
import tomllib
import urllib.error
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST = "docs/upstream.toml"
# A release younger than this is not taken (.cargo/config.toml).
COOLDOWN = datetime.timedelta(days=7)
TITLE = "Waits on other projects that need a look"
LABEL = "upstream"

ARRIVED, NEVER, UNREAD, WAITING = "arrived", "will not come this way", "could not be read", "waiting"

TEXT = {"file", "within", "has", "lacks"}
KINDS = {
    "crate": TEXT | {"crate", "after", "dependency", "allows"},
    "page": (TEXT | {"page"}) - {"file"},
    "issue": {"issue"},
    "date": {"date"},
}
ISSUE = re.compile(r"https://(github\.com|gitlab\.[\w.-]+)/([\w./-]+?)/(?:-/)?(issues|pull|merge_requests)/(\d+)")
# How a document names an entry of the list.
CITED = re.compile(r"[Uu]pstream\s+wait\s+`([a-z0-9-]+)`")
# Words that say that something waits on another project.
SAYS = re.compile(
    r"\bwait(?:s|ing)?\s+(?:on|for)\s+(?:upstream|(?:its|the|a|an)\s+(?:next\s+|\w+\s+)?release)\b"
    r"|\b[Uu]ntil\s+upstream\b|\bupstream\s+(?:request|fix)\b|\b(?:[Aa]n|the|on|for)\s+upstream\s+change\b"
    r"|https://(?!github\.com/tod-reynard/)" + ISSUE.pattern[len("https://"):]
)
# Entries of the questions that wait on upstream which wait no more.
SETTLED = re.compile(r"\*(?:Answered|No\s+longer|Does\s+not\s+arise)")


class Unreadable(Exception):
    """A source gave no answer, or not the one the entry expects."""


@lru_cache(maxsize=None)
def fetch(url: str) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": "upstream-check"})
    token = os.environ.get("GH_TOKEN")
    if token and url.startswith("https://api.github.com/"):
        # Unredirected: a redirect to another host must not carry it.
        request.add_unredirected_header("Authorization", f"Bearer {token}")
    for attempt in range(4):
        try:
            with urllib.request.urlopen(request, timeout=60) as answer:
                return answer.read()
        except urllib.error.HTTPError as err:
            if err.code < 500 and err.code != 429 or attempt == 3:
                raise Unreadable(f"{url}: HTTP {err.code}") from err
        except (OSError, TimeoutError) as err:
            if attempt == 3:
                raise Unreadable(f"{url}: {err}") from err
        time.sleep(2 * 4**attempt)
    raise AssertionError


def number(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in version.partition("+")[0].split("."))


def allows(requirement: str, version: str) -> bool:
    """Whether a requirement, as the index writes it, takes the version."""
    want = number(version)
    for part in requirement.split(","):
        found = re.fullmatch(r"\s*(\^|~|=|>=|<=|>|<)\s*(\d+(?:\.\d+){0,2})\s*", part)
        if not found:
            raise Unreadable(f"the requirement {requirement!r} is of a form this script does not know")
        sign, given = found[1], number(found[2])
        base = given + (0,) * (3 - len(given))
        if sign in "^~":
            # The part that may not change: up to the first that is not 0.
            keep = next((i for i, n in enumerate(given) if n), len(given) - 1) if sign == "^" else min(1, len(given) - 1)
            holds = want >= base and want[: keep + 1] == base[: keep + 1]
        else:
            holds = {"=": want[: len(given)] == given, ">=": want >= base, "<=": want <= base,
                     ">": want > base, "<": want < base}[sign]
        if not holds:
            return False
    return True


def release(name: str, after: str, today: datetime.date) -> tuple[dict | None, str]:
    """The newest release after a version that is old enough, and what else there is to say."""
    low = name.lower()
    place = {1: "1", 2: "2", 3: f"3/{low[0]}"}.get(len(low), f"{low[:2]}/{low[2:4]}")
    lines = fetch(f"https://index.crates.io/{place}/{low}").decode().splitlines()
    released = [line for line in map(json.loads, lines) if not line["yanked"] and "-" not in line["vers"].partition("+")[0]]
    newer = sorted((line for line in released if number(line["vers"]) > number(after)), key=lambda line: number(line["vers"]))
    day = {line["vers"]: datetime.date.fromisoformat(line["pubtime"][:10]) + COOLDOWN for line in newer}
    ready = [line for line in newer if day[line["vers"]] <= today]
    young = ""
    if newer and newer[-1] not in ready:
        last = newer[-1]["vers"]
        young = f"{name} {last} is out and old enough on {day[last]}"
    return (ready[-1] if ready else None), young or f"no release of {name} after {after}"


def source(name: str, version: str, file: str) -> str:
    crate = f"{name}-{version}"
    packed = fetch(f"https://static.crates.io/crates/{name}/{urllib.parse.quote(crate)}.crate")
    with tarfile.open(fileobj=io.BytesIO(packed), mode="r:gz") as tar:
        try:
            held = tar.extractfile(f"{crate}/{file}")
        except KeyError:
            held = None
        if held is None:
            raise Unreadable(f"{name} {version} has no {file} any more")
        return held.read().decode(errors="replace")


def text_holds(check: dict, text: str, where: str) -> bool:
    if "within" in check:
        part = re.search(check["within"], text)
        if not part:
            raise Unreadable(f"{where} no longer holds what the entry looks within")
        text = part[0]
    return ("has" not in check or bool(re.search(check["has"], text))) and (
        "lacks" not in check or not re.search(check["lacks"], text)
    )


def crate_check(check: dict, today: datetime.date) -> tuple[str, str]:
    name = check["crate"]
    found, other = release(name, check["after"], today)
    if not found:
        return WAITING, other
    version = found["vers"]
    if "dependency" in check:
        wanted = check["dependency"]
        needs = [d["req"] for d in found["deps"] if (d.get("package") or d["name"]) == wanted and d.get("kind") != "dev"]
        if "allows" in check and all(allows(need, check["allows"]) for need in needs):
            return ARRIVED, f"{name} {version} takes {wanted} {check['allows']}"
        if "allows" not in check and not needs:
            return ARRIVED, f"{name} {version} no longer needs {wanted}"
        return WAITING, f"{name} {version} needs {wanted} {', '.join(sorted(set(needs)))}"
    if "file" in check and not text_holds(check, source(name, version, check["file"]), f"{check['file']} of {name} {version}"):
        return WAITING, f"{name} {version} does not have it"
    return ARRIVED, f"{name} {version} is out"


def issue_check(url: str) -> tuple[str, str]:
    host, project, kind, serial = ISSUE.fullmatch(url).groups()  # type: ignore[union-attr]
    if host == "github.com":
        part = "pulls" if kind == "pull" else "issues"
        answer = json.loads(fetch(f"https://api.github.com/repos/{project}/{part}/{serial}"))
        state = "merged" if answer.get("merged") else answer["state"]
        dropped = state == "closed" and (kind == "pull" or answer.get("state_reason") not in (None, "completed"))
        reason = f" ({answer['state_reason']})" if answer.get("state_reason") else ""
    else:
        part = "merge_requests" if kind == "merge_requests" else "issues"
        path = urllib.parse.quote(project, safe="")
        state = json.loads(fetch(f"https://{host}/api/v4/projects/{path}/{part}/{serial}"))["state"]
        dropped, reason = state == "closed" and part == "merge_requests", ""
    said = f"{url} is {state}{reason}"
    return (NEVER if dropped else ARRIVED if state in ("closed", "merged") else WAITING), said


def judge(check: dict, today: datetime.date) -> tuple[str, str]:
    """Whether one check holds, and what was seen."""
    try:
        if "crate" in check:
            return crate_check(check, today)
        if "issue" in check:
            return issue_check(check["issue"])
        if "page" in check:
            holds = text_holds(check, fetch(check["page"]).decode(errors="replace"), check["page"])
            return (ARRIVED, f"{check['page']} has changed") if holds else (WAITING, f"{check['page']} is as before")
        return (ARRIVED if check["date"] <= today else WAITING), f"due on {check['date']}"
    except Unreadable as err:
        return UNREAD, str(err)


def look(wait: dict, today: datetime.date) -> tuple[str, list[str]]:
    """The state of a wait, and what each check saw."""
    seen = [judge(check, today) for check in wait["check"]]
    states = {state for state, _ in seen}
    state = next((s for s in (NEVER, UNREAD, WAITING) if s in states), ARRIVED)
    return state, [said for _, said in seen]


def read_list() -> dict[str, dict]:
    return tomllib.loads((ROOT / LIST).read_text(encoding="utf-8"))


def wrong_entry(name: str, wait: dict) -> list[str]:
    """What is wrong with one entry's form."""
    wrong = [f"has no `{key}`" for key in ("for", "holds_up", "then") if not isinstance(wait.get(key), str)]
    wrong += [f"has an unknown `{key}`" for key in wait.keys() - {"for", "holds_up", "then", "check", "report", "nice"}]
    if wait.get("report", "not sent") != "not sent" or wait.get("nice", True) is not True:
        wrong.append("may only have `report = \"not sent\"` and `nice = true`")
    if not re.fullmatch(r"[a-z0-9-]+", name):
        wrong.append("has a name that is not of small letters, digits and hyphens")
    if not wait.get("check"):
        wrong.append("has no `check`: give it a `date` to look again if nothing better can be read")
    for check in wait.get("check", []):
        kind = next((kind for kind in KINDS if kind in check), None)
        if kind is None or check.keys() - KINDS[kind]:
            wrong.append(f"has a check this script does not know: {check}")
            continue
        words = {key for key in ("has", "lacks") if key in check}
        if kind == "crate" and "after" not in check:
            wrong.append("checks a crate without `after`")
        if (kind == "page" or "file" in check) != bool(words) or ("within" in check and not words):
            wrong.append("needs `has` or `lacks` with a `file` or a `page`, and only there")
        if "allows" in check and "dependency" not in check:
            wrong.append("has `allows` without `dependency`")
        if kind == "issue" and not ISSUE.fullmatch(check["issue"]):
            wrong.append(f"names no issue or pull request: {check['issue']}")
        if kind == "date" and type(check["date"]) is not datetime.date:
            wrong.append("has a `date` that is no date")
        for key in ("within", "has", "lacks"):
            try:
                re.compile(check.get(key, ""))
            except re.error as err:
                wrong.append(f"has a wrong pattern in `{key}`: {err}")
    return [f"{LIST}: {name} {what}" for what in wrong]


def open_items(todo: str) -> list[str]:
    """The open items of TODO.md, each as a whole."""
    parts = re.split(r"^(?=- \[[ x]\] |#)", todo, flags=re.M)
    return [part for part in parts if part.startswith("- [ ] ")]


def lint(waits: dict[str, dict], texts: dict[str, str]) -> list[str]:
    """What is wrong with the list, and what waits without being on it.

    `texts` holds the documents that may name an entry, by their paths."""
    wrong = [line for name, wait in waits.items() for line in wrong_entry(name, wait)]
    if list(waits) != sorted(waits):
        wrong.append(f"{LIST}: the entries are not in the order of their names")
    items = open_items(texts.get("TODO.md", ""))
    questions = texts.get("docs/open-questions.md", "").partition("\n## Waiting on upstream\n")[2]
    asked = [part for part in re.split(r"^(?=- \*\*Q\d+\.)", questions, flags=re.M) if part.startswith("- **Q")]
    ignored = re.findall(r"^\s*\{ id = .*$", texts.get("deny.toml", ""), re.M)
    # A finished item keeps its words; only open ones hold an entry.
    named = {"TODO.md": "\n".join(items)}
    cited: dict[str, str] = {}
    for path, text in texts.items():
        for name in CITED.findall(named.get(path, text)):
            cited.setdefault(name, path)
    wrong += [f"{path}: names the upstream wait `{name}`, which {LIST} does not have"
              for name, path in cited.items() if name not in waits]
    wrong += [f"{LIST}: no open item, question or comment names {name} as \"upstream wait `{name}`\" any more:"
              " take the entry out, or name it where the work is"
              for name, wait in waits.items() if name not in cited and not wait.get("nice")]
    # A link to an issue that an entry checks is as good as the entry's name.
    checked = {check["issue"] for wait in waits.values() for check in wait.get("check", []) if "issue" in check}
    unlisted = [("TODO.md", item) for item in items
                if SAYS.search(ISSUE.sub(lambda link: "" if link[0] in checked else link[0], item))]
    unlisted += [("docs/open-questions.md", part) for part in asked if not SETTLED.search(part)]
    unlisted += [("deny.toml", line) for line in ignored]
    for path, part in unlisted:
        if not CITED.search(part):
            start = " ".join(part.split())[:70]
            wrong.append(f"{path}: \"{start}...\" waits on another project, but names no entry of {LIST}:"
                         " add one, and write \"upstream wait `<name>`\" there")
    return wrong


def documents() -> dict[str, str]:
    """The texts that may name an entry: all but frozen research and the ledgers."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.md", "*.toml", "*.rs", "*.yml", "*.sh", "justfile"],
        cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=True,
    ).stdout.split("\0")
    skipped = ("docs/research/", ".claude/", "docs/verification-ledger.md", "docs/check-ledger.md", LIST)
    return {path: (ROOT / path).read_text(encoding="utf-8", errors="replace")
            for path in listed if path and not path.startswith(skipped) and (ROOT / path).is_file()}


def issue_body(found: list[tuple[str, str, dict, list[str]]]) -> str:
    """The issue's text. Addresses stand in code, where GitHub links none."""
    lines = [f"Found by `just upstream`. What to do is in `docs/testing-and-automation.md`, \"What kyubi waits for"
             f" in other projects\". An entry stays here until `{LIST}` changes.", ""]
    held = [entry for entry in found if not entry[2].get("nice")]
    parts = [(f"{state[0].upper()}{state[1:]}", [entry for entry in held if entry[1] == state])
             for state in (ARRIVED, NEVER, UNREAD)]
    parts.append(("Holds nothing up here", [entry for entry in found if entry[2].get("nice")]))
    for title, entries in parts:
        if entries:
            lines += [f"## {title}", ""]
        for name, state, wait, seen in entries:
            lines += [f"### `{name}`", "", "```text", f"state:      {state}", f"waited for: {wait['for']}",
                      f"holds up:   {wait['holds_up']}", f"now:        {wait['then']}",
                      *(f"seen:       {said}" for said in seen), "```", ""]
    return "\n".join(lines).rstrip() + "\n"


def gh(*args: str, given: str | None = None) -> str:
    return subprocess.run(["gh", *args], check=True, capture_output=True, text=True, encoding="utf-8", input=given).stdout


def keep_issue(found: list[tuple[str, str, dict, list[str]]]) -> None:
    """Open, change or close the one issue, and comment only on what is new."""
    held = json.loads(gh("issue", "list", "--label", LABEL, "--state", "open", "--limit", "1", "--json", "number,body"))
    if not found:
        if held:
            gh("issue", "close", str(held[0]["number"]), "--comment", "Nothing on the list needs a look now.")
        return
    body = issue_body(found)
    if not held:
        gh("label", "create", LABEL, "--color", "0E8A16", "--description", "Something kyubi waits for has moved", "--force")
        gh("issue", "create", "--title", TITLE, "--label", LABEL, "--body-file", "-", given=body)
        return
    before, serial = held[0]["body"].replace("\r\n", "\n"), str(held[0]["number"])
    if before.strip() == body.strip():
        return
    gh("issue", "edit", serial, "--body-file", "-", given=body)
    new = [f"- `{name}`: {state}" for name, state, _, _ in found if f"### `{name}`" not in before]
    if new:
        gh("issue", "comment", serial, "--body-file", "-", given="New since the last look:\n\n" + "\n".join(new) + "\n")


def main(args: list[str]) -> int:
    waits = read_list()
    if args == ["--lint"]:
        wrong = lint(waits, documents())
        print("\n".join(f"upstream: {line}" for line in wrong) or f"upstream: {len(waits)} waits, all in order")
        return bool(wrong)
    names = [arg for arg in args if arg != "--issue"] or list(waits)
    unknown = [name for name in names if name not in waits]
    if unknown:
        print(f"upstream: {LIST} has no {', '.join(unknown)}", file=sys.stderr)
        return 1
    today = datetime.datetime.now(datetime.UTC).date()
    with ThreadPoolExecutor(8) as pool:
        looked = list(pool.map(lambda name: look(waits[name], today), names))
    found = [(name, state, waits[name], seen) for name, (state, seen) in zip(names, looked, strict=True)]
    for state in (WAITING, UNREAD, NEVER, ARRIVED):
        for name, _, wait, seen in (entry for entry in found if entry[1] == state):
            print(f"{state}: {name}: {wait['for']}")
            print("".join(f"    {said}\n" for said in seen), end="")
            if state != WAITING:
                print(f"    now: {wait['then']}")
    unsent = [name for name in names if waits[name].get("report") == "not sent"]
    if unsent:
        print(f"nobody has reported these to their projects, which is the owner's to do: {', '.join(unsent)}")
    if "--issue" in args:
        keep_issue([entry for entry in found if entry[1] != WAITING])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
