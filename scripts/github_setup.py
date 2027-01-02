# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""The settings of origin's GitHub repository, as `.github/repository.json`
says them, so that a new repository needs no clicking.

    just github-setup            say what differs; exit 1 if anything does
    just github-setup --apply    set it

It takes a login that administers the repository. Run it with --apply once the
repository exists and again once master is there and CodeQL has run on it:
Pages may want a branch, and an alert can be dismissed only when it is found.
What has no value in the file is left alone. An alert is known by its rule, its
file and the text of its line, since its number and place change.
Standard library, git and gh only.
"""

from __future__ import annotations

import json
import subprocess
import sys

import origin_repo

FILE = origin_repo.ROOT / ".github" / "repository.json"
APPLY = "--apply" in sys.argv[1:]
ENV: dict[str, str] = {}
wrong: list[str] = []


class Refused(Exception):
    """GitHub's answer to a request that it did not carry out."""


def api(path: str, method: str = "GET", body: object = None, *, missing: object = None) -> object:
    """GitHub's answer about `path` of the repository; `missing` for a 404 to a read."""
    call = ["gh", "api", f"repos/{ENV['GH_REPO']}/{path}".rstrip("/"), "-X", method]
    data = None if body is None else json.dumps(body).encode()
    done = subprocess.run([*call, *(["--input", "-"] if data else [])], input=data, capture_output=True, env=ENV)
    if done.returncode != 0:
        error = done.stderr.decode(errors="replace").strip()
        if method == "GET" and "HTTP 404" in error:
            return missing
        raise Refused(error)
    return json.loads(done.stdout) if done.stdout.strip() else {}


def every(path: str) -> list[dict]:
    """All pages of a list."""
    found: list[dict] = []
    for page in range(1, 100):
        some = api(f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}", missing=[])
        found += some
        if len(some) < 100:
            break
    return found


def settle(what: str, now: object, wanted: object, *change: object) -> None:
    """Says that `what` is not as wanted, and with --apply sends each `change`:
    the arguments of [`api`]."""
    if now == wanted:
        return
    print(f"{what}: {json.dumps(now)}, not {json.dumps(wanted)}", flush=True)
    if APPLY:
        try:
            for request in change:
                api(*request)
            print("  set")
            return
        except Refused as error:
            print(f"  GitHub refused: {error}")
    wrong.append(what)


def fields(what: str, now: dict | None, wanted: dict, *change: object) -> None:
    """The same for the fields that `wanted` names."""
    settle(what, now and {key: now.get(key) for key in wanted}, wanted, *change)


def dismissals(wanted: list[dict]) -> None:
    left = list(wanted)
    alerts = every("code-scanning/alerts?state=open")
    for alert in alerts:
        place = alert["most_recent_instance"]
        path, line = place["location"]["path"], place["location"]["start_line"]
        for entry in left:
            if (entry["rule"], entry["path"]) != (alert["rule"]["id"], path):
                continue
            shown = subprocess.run(["git", "show", f"{place['commit_sha']}:{path}"], cwd=origin_repo.ROOT,
                                   capture_output=True).stdout.decode(errors="replace").splitlines()
            if line <= len(shown) and shown[line - 1].strip() == entry["line"]:
                left.remove(entry)
                settle(f"alert {alert['number']}, {entry['rule']} in {path}", "open", "dismissed",
                       (f"code-scanning/alerts/{alert['number']}", "PATCH",
                        {"state": "dismissed", "dismissed_reason": entry["reason"], "dismissed_comment": entry["comment"]}))
                break
    before = [(a["rule"]["id"], a["most_recent_instance"]["location"]["path"])
              for a in every("code-scanning/alerts?state=dismissed")]
    for entry in left:
        if (entry["rule"], entry["path"]) in before:
            before.remove((entry["rule"], entry["path"]))
        else:
            print(f"no alert yet for {entry['rule']} in {entry['path']}: run this again once CodeQL has")


def workflows() -> None:
    """GitHub knows a workflow once a push has changed its file on the default
    branch or started it. The first push to a new repository does neither for
    those that run at night, by hand or for some paths, and nothing says so."""
    known = {w["path"] for w in (api("actions/workflows?per_page=100") or {}).get("workflows", [])}
    for file in sorted((origin_repo.ROOT / ".github" / "workflows").glob("*.yml")):
        path = f".github/workflows/{file.name}"
        if path not in known:
            print(f"{path}: GitHub does not know it, so not even its schedule runs; change it in a push to master")
            wrong.append(path)


def main() -> int:
    if set(sys.argv[1:]) - {"--apply"}:
        print(__doc__)
        return 2
    ENV.update(origin_repo.environment())
    file = json.loads(FILE.read_text(encoding="utf-8"))
    now = api("")
    if now is None:
        print(f"github-setup: {ENV['GH_REPO']} is not there, or this login cannot see it")
        return 2
    if not now.get("permissions", {}).get("admin"):
        print("github-setup: this login does not administer the repository")
        return 2
    fields("the repository", now, file["repository"], ("", "PATCH", file["repository"]))
    for name, value in file["security_and_analysis"].items():
        settle(name, now["security_and_analysis"].get(name, {}).get("status"), value,
               ("", "PATCH", {"security_and_analysis": {name: {"status": value}}}))
    for name, on in file["switches"].items():
        # Alerts answer with nothing where they are on and 404 where not.
        answer = api(name)
        settle(name, answer is not None and answer.get("enabled", True), on, (name, "PUT" if on else "DELETE"))
    for path, wanted in file["actions"].items():
        fields(f"actions/{path}", api(f"actions/{path}"), wanted, (f"actions/{path}", "PUT", wanted))
    # codeql.yml scans, and GitHub takes no results from it while its own setup is on.
    setup = "code-scanning/default-setup"
    wanted = file["code_scanning_default_setup"]
    settle(setup, (api(setup) or {}).get("state"), wanted, (setup, "PATCH", {"state": wanted}))
    pages = api("pages")
    fields("pages", pages, file["pages"], ("pages", "PUT" if pages else "POST", file["pages"]))
    for name, branches in file["environments"].items():
        path = f"environments/{name}"
        policy = {"protected_branches": False, "custom_branch_policies": True}
        there = api(path) or {}
        settle(f"{path}, that branches are named", there.get("deployment_branch_policy"), policy,
               (path, "PUT", {"deployment_branch_policy": policy}))
        policies = f"{path}/deployment-branch-policies"
        named = {p["name"]: p["id"] for p in (api(policies) or {}).get("branch_policies", [])}
        settle(f"{path}, its branches", sorted(named), sorted(branches),
               *((policies, "POST", {"name": b}) for b in branches if b not in named),
               *((f"{policies}/{number}", "DELETE") for b, number in named.items() if b not in branches))
    rulesets = {ruleset["name"]: ruleset["id"] for ruleset in every("rulesets?includes_parents=false")}
    for name, wanted in file["rulesets"].items():
        number = rulesets.get(name)
        fields(f"ruleset {name}", api(f"rulesets/{number}") if number else None, wanted,
               (f"rulesets/{number}", "PUT", {"name": name, **wanted}) if number
               else ("rulesets", "POST", {"name": name, **wanted}))
    labels = {label["name"]: label for label in every("labels")}
    for name, wanted in file["labels"].items():
        there = labels.get(name)
        fields(f"label {name}", there, wanted,
               (f"labels/{name}", "PATCH", wanted) if there else ("labels", "POST", {"name": name, **wanted}))
    dismissals(file["dismissed_alerts"])
    workflows()
    print(f"github-setup: {len(wrong)} not as {FILE.name} says" if wrong else f"github-setup: all as {FILE.name} says")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
