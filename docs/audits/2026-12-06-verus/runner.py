# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Mutation runner for the Verus audit.

Applies seeded bugs (mutants) to a private copy of the repository and runs
either `cargo verus verify` or the test suite. Never touches the real tree.

Modes:
  validate                      check every mutant's edits apply; write index
  verify-batch --ids a,b,c      apply several mutants at once, one full verify
  verify-one --ids a            apply one mutant, one full verify
  test-loop --order file        one mutant at a time through the test suite
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

FN_RE = re.compile(
    r"^(\s*)(pub(\([^)]*\))?\s+)?(const\s+)?(open\s+|closed\s+|uninterp\s+)?"
    r"(broadcast\s+)?(proof\s+|spec\s+|exec\s+)?fn\s+(\w+)"
)
ERR_RE = re.compile(r"^(error(\[E\d+\])?): (.*)$")
LOC_RE = re.compile(r"^\s*(-->|:::)\s+(.+?):(\d+):(\d+)\s*$")
RESULT_RE = re.compile(r"verification results:: (\d+) verified, (\d+) errors")
NEXTEST_FAIL_RE = re.compile(
    r"^\s*(FAIL|TIMEOUT|ABORT|SIGSEGV|SIGABRT|LEAK-FAIL|TRY \d+ FAIL)\s+\[[^\]]*\]\s+(\S+)\s+(.+?)\s*$"
)
NEXTEST_SUMMARY_RE = re.compile(
    r"Summary \[[^\]]*\]\s+(\d+) tests? run: (\d+) passed(?: \([^)]*\))?(?:, (\d+) failed)?"
)


def norm(p: str) -> str:
    return p.replace("\\", "/")


def load_mutants(mdir: Path) -> list[dict]:
    out = []
    for f in sorted(mdir.glob("*.json")):
        try:
            data = json.loads(f.read_text(encoding="utf-8"))
        except Exception as e:  # noqa: BLE001
            print(f"BAD JSON {f.name}: {e}")
            continue
        for m in data:
            m["_group"] = f.stem
            out.append(m)
    return out


def flex_regex(old: str) -> re.Pattern:
    parts = [re.escape(tok) for tok in old.split()]
    return re.compile(r"\s+".join(parts))


def apply_edit(text: str, old: str, new: str):
    """Returns (new_text, offset, how) or (None, None, reason)."""
    n = text.count(old)
    if n == 1:
        i = text.index(old)
        return text[:i] + new + text[i + len(old):], i, "exact"
    if n > 1:
        return None, None, f"old occurs {n} times"
    rx = flex_regex(old)
    hits = list(rx.finditer(text))
    if len(hits) == 1:
        h = hits[0]
        return text[: h.start()] + new + text[h.end():], h.start(), "fuzzy"
    return None, None, f"old not found (fuzzy hits {len(hits)})"


def fn_range(text: str, offset: int):
    """Line range (1-based, inclusive) and name of the fn enclosing offset."""
    lines = text.split("\n")
    line = text.count("\n", 0, offset)  # 0-based index of the edit's line
    start = None
    indent = ""
    name = ""
    kind = ""
    for i in range(line, -1, -1):
        m = FN_RE.match(lines[i])
        if m:
            start, indent, name = i, m.group(1), m.group(8)
            kind = (m.group(7) or "exec").strip()
            break
    if start is None:
        return None
    end = len(lines) - 1
    closer = indent + "}"
    for j in range(max(line, start + 1), len(lines)):
        if lines[j].rstrip() == closer:
            end = j
            break
    return {"start": start + 1, "end": end + 1, "name": name, "kind": kind}


def prepare(m: dict, pristine: Path):
    """Compute mutated file contents from pristine. Returns (files, info)."""
    files: dict[str, str] = {}
    info = {"how": [], "ranges": [], "problems": []}
    for e in m.get("edits", []):
        rel = norm(e["file"])
        src = pristine / rel
        if rel not in files:
            if not src.exists():
                info["problems"].append(f"no such file {rel}")
                continue
            files[rel] = src.read_text(encoding="utf-8", newline="")
        text = files[rel]
        old, new = e["old"], e["new"]
        if "\r\n" in text and "\r\n" not in old:
            old, new = old.replace("\n", "\r\n"), new.replace("\n", "\r\n")
        new_text, off, how = apply_edit(text, old, new)
        if new_text is None:
            info["problems"].append(f"{rel}: {how}")
            continue
        if new_text == text:
            info["problems"].append(f"{rel}: edit changes nothing")
            continue
        r = fn_range(text, off)
        info["how"].append(how)
        info["ranges"].append({"file": rel, **(r or {"start": 0, "end": 0, "name": "?", "kind": "?"})})
        files[rel] = new_text
    return files, info


def write_files(copy: Path, files: dict[str, str]):
    for rel, text in files.items():
        (copy / rel).write_text(text, encoding="utf-8", newline="")


def restore(copy: Path, pristine: Path, rels):
    for rel in rels:
        (copy / rel).write_text(
            (pristine / rel).read_text(encoding="utf-8", newline=""), encoding="utf-8", newline=""
        )


def run(cmd, cwd: Path, log: Path, timeout: int, env_extra=None):
    env = dict(os.environ)
    env.update(env_extra or {})
    t0 = time.time()
    with open(log, "w", encoding="utf-8", errors="replace") as fh:
        flags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        p = subprocess.Popen(cmd, cwd=str(cwd), stdout=fh, stderr=subprocess.STDOUT,
                             stdin=subprocess.DEVNULL, env=env, creationflags=flags)
        try:
            code = p.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(p.pid)], capture_output=True)
            code = -999
    return code, round(time.time() - t0)


def parse_diagnostics(log: Path):
    """Returns list of {msg, code, locs:[(file,line)]} for error blocks."""
    errs = []
    cur = None
    for raw in log.read_text(encoding="utf-8", errors="replace").splitlines():
        m = ERR_RE.match(raw)
        if m:
            cur = {"msg": m.group(3), "rustc": bool(m.group(2)), "locs": []}
            errs.append(cur)
            continue
        # A blank line ends a diagnostic. Without this, the locations of later
        # notes (trigger choices, function body checks) were added to the last
        # error and credited to whichever mutant owned that file.
        if raw.startswith("warning") or not raw.strip():
            cur = None
            continue
        if cur is not None:
            lm = LOC_RE.match(raw)
            if lm:
                cur["locs"].append((norm(lm.group(2)), int(lm.group(3))))
    return errs


def verify_cmd(socks: bool):
    base = ["cargo", "verus", "verify"]
    if socks:
        base += ["--manifest-path", "tor/Cargo.toml", "-p", "kyubi-socks"]
    else:
        base += ["-p", "kyubi-core"]
    return base + ["--fwd-verus-args-to", "roots", "--", "--no-cheating", "-V", "check-api-safety"]


def same_file(reported: str, rel: str) -> bool:
    # The tor workspace reports paths relative to tor/, without that prefix.
    short = rel[4:] if rel.startswith("tor/") else rel
    return reported.endswith(rel) or reported.endswith(short)


def in_ranges(loc, ranges):
    f, line = loc
    for r in ranges:
        if same_file(f, r["file"]) and r["start"] <= line <= r["end"]:
            return True
    return False


def in_files(loc, rels):
    return any(same_file(loc[0], rel) for rel in rels)


def do_verify(args, ms: list[dict], batch: bool):
    copy, pristine, out = Path(args.copy), Path(args.pristine), Path(args.out)
    logdir = out.parent / "logs"
    logdir.mkdir(parents=True, exist_ok=True)
    live = []
    for m in ms:
        files, info = prepare(m, pristine)
        if info["problems"]:
            emit(out, {"id": m["id"], "mode": "verify", "status": "invalid-edit", "detail": info["problems"]})
            continue
        live.append({"m": m, "files": files, "info": info})
    rounds = 0
    while live and rounds < 6:
        rounds += 1
        socks = all(norm(e["file"]).startswith("tor/") for x in live for e in x["m"]["edits"])
        merged: dict[str, str] = {}
        clash = False
        if batch:
            # Several mutants may touch one file: apply their edits in sequence.
            merged, clash_ids = {}, []
            for x in live:
                for e in x["m"]["edits"]:
                    rel = norm(e["file"])
                    text = merged.get(rel) or (pristine / rel).read_text(encoding="utf-8", newline="")
                    old, new = e["old"], e["new"]
                    nt, _, _how = apply_edit(text, old, new)
                    if nt is None:
                        clash_ids.append(x["m"]["id"])
                        continue
                    merged[rel] = nt
            if clash_ids:
                print("clash, dropping from batch:", clash_ids)
                for cid in set(clash_ids):
                    emit(out, {"id": cid, "mode": "verify", "status": "batch-clash"})
                live = [x for x in live if x["m"]["id"] not in clash_ids]
                continue
        else:
            merged = dict(live[0]["files"])
        tag = ("batch-" + str(int(time.time()))) if batch else live[0]["m"]["id"]
        log = logdir / f"verify-{tag}.log"
        write_files(copy, merged)
        try:
            code, secs = run(verify_cmd(socks), copy, log, args.timeout,
                             {"CARGO_BUILD_WARNINGS": "warn"})
        finally:
            restore(copy, pristine, merged.keys())
        text = log.read_text(encoding="utf-8", errors="replace")
        res = RESULT_RE.search(text)
        errs = parse_diagnostics(log)
        if not res:
            # Compile failure: blame the mutants whose files hold rustc errors.
            blamed = []
            for x in live:
                rels = {norm(e["file"]) for e in x["m"]["edits"]}
                hit = [e for e in errs if any(in_ranges(l, x["info"]["ranges"]) for l in e["locs"])]
                if not batch or hit:
                    blamed.append(x)
                    emit(out, {"id": x["m"]["id"], "mode": "verify", "status": "compile-error",
                               "secs": secs, "log": str(log),
                               "errors": [{"msg": e["msg"], "locs": e["locs"][:2]} for e in (hit or errs)[:5]]})
            if not blamed:
                print("compile failure, nobody to blame; see", log)
                for x in live:
                    emit(out, {"id": x["m"]["id"], "mode": "verify", "status": "unattributed-compile-error",
                               "log": str(log)})
                return
            live = [x for x in live if x not in blamed]
            if not batch:
                return
            continue
        verified, nerr = int(res.group(1)), int(res.group(2))
        claimed = set()
        for x in live:
            m = x["m"]
            rels = {norm(e["file"]) for e in m["edits"]}
            mine_fn = [i for i, e in enumerate(errs) if any(in_ranges(l, x["info"]["ranges"]) for l in e["locs"])]
            mine_file = [i for i, e in enumerate(errs) if any(in_files(l, rels) for l in e["locs"])]
            claimed.update(mine_fn)
            use = mine_fn if (batch and m["kind"] == "exec") else (mine_fn or mine_file if batch else list(range(len(errs))))
            if not batch:
                claimed.update(range(len(errs)))
            else:
                claimed.update(use)
            emit(out, {
                "id": m["id"], "mode": "verify", "kind": m["kind"], "batch": batch,
                "status": "caught" if use else "missed",
                "secs": secs, "verified": verified, "total_errors": nerr, "log": str(log),
                "ranges": x["info"]["ranges"], "how": x["info"]["how"],
                "errors": [{"msg": errs[i]["msg"], "locs": errs[i]["locs"][:3],
                            "in_mutated_fn": i in mine_fn} for i in use[:8]],
            })
        loose = [errs[i] for i in range(len(errs)) if i not in claimed and errs[i]["locs"]]
        if loose:
            emit(out, {"id": "_unattributed", "mode": "verify", "log": str(log),
                       "errors": [{"msg": e["msg"], "locs": e["locs"][:2]} for e in loose[:40]]})
        return


def emit(out: Path, rec: dict):
    rec["at"] = time.strftime("%H:%M:%S")
    with open(out, "a", encoding="utf-8") as fh:
        fh.write(json.dumps(rec) + "\n")
    brief = {k: rec[k] for k in ("id", "mode", "status", "secs") if k in rec}
    print(json.dumps(brief), flush=True)


def nextest_failures(log: Path):
    fails, summary = set(), None
    for raw in log.read_text(encoding="utf-8", errors="replace").splitlines():
        m = NEXTEST_FAIL_RE.match(raw)
        if m:
            fails.add(f"{m.group(2)} {m.group(3)}")
        s = NEXTEST_SUMMARY_RE.search(raw)
        if s:
            summary = raw.strip()
    return sorted(fails), summary


def do_test_loop(args, ms: list[dict]):
    copy, pristine, out = Path(args.copy), Path(args.pristine), Path(args.out)
    logdir = out.parent / "logs"
    logdir.mkdir(parents=True, exist_ok=True)
    stop = out.parent / "STOP"
    base_fails = set()
    if args.baseline:
        base_fails = set(nextest_failures(Path(args.baseline))[0])
    done = set()
    if out.exists():
        for line in out.read_text(encoding="utf-8").splitlines():
            try:
                done.add(json.loads(line)["id"])
            except Exception:  # noqa: BLE001
                pass
    by_id = {m["id"]: m for m in ms}
    order = [l.strip() for l in Path(args.order).read_text().splitlines() if l.strip()]
    for mid in order:
        if stop.exists():
            print("STOP file present; ending loop")
            return
        if mid in done or mid not in by_id:
            continue
        m = by_id[mid]
        if any(norm(e["file"]).startswith("tor/") for e in m["edits"]):
            emit(out, {"id": mid, "mode": "test", "status": "not-run", "detail": "tor workspace"})
            continue
        files, info = prepare(m, pristine)
        if info["problems"]:
            emit(out, {"id": mid, "mode": "test", "status": "invalid-edit", "detail": info["problems"]})
            continue
        log = logdir / f"test-{mid}.log"
        write_files(copy, files)
        try:
            code, secs = run(["cargo", "nextest", "run", "--workspace", "--exclude", "kyubi-e2e",
                              "--locked", "--no-fail-fast"], copy, log, args.timeout)
        finally:
            restore(copy, pristine, files.keys())
        fails, summary = nextest_failures(log)
        new_fails = [f for f in fails if f not in base_fails]
        if summary is None:
            text = log.read_text(encoding="utf-8", errors="replace")
            status = "compile-error" if "could not compile" in text else "no-summary"
        else:
            status = "caught" if new_fails else "missed"
        emit(out, {"id": mid, "mode": "test", "kind": m["kind"], "status": status, "secs": secs,
                   "exit": code, "summary": summary, "failing_tests": new_fails[:25],
                   "n_failing": len(new_fails), "log": str(log)})


def do_validate(args, ms: list[dict]):
    pristine = Path(args.pristine)
    index, bad = [], 0
    for m in ms:
        files, info = prepare(m, pristine)
        ok = not info["problems"]
        bad += 0 if ok else 1
        index.append({"id": m["id"], "kind": m.get("kind"), "group": m["_group"], "ok": ok,
                      "problems": info["problems"], "how": info["how"], "ranges": info["ranges"],
                      "property": m.get("property"), "predict_verus": m.get("predict_verus"),
                      "predict_tests": m.get("predict_tests")})
        if not ok:
            print("INVALID", m["id"], info["problems"])
        elif m.get("kind") == "exec" and any(r["kind"] != "exec" for r in info["ranges"]):
            print("NOTE exec mutant edits a non-exec fn:", m["id"], [(r["name"], r["kind"]) for r in info["ranges"]])
    Path(args.out).write_text(json.dumps(index, indent=1), encoding="utf-8")
    print(f"{len(ms)} mutants, {bad} invalid")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["validate", "verify-batch", "verify-one", "test-loop"])
    ap.add_argument("--copy")
    ap.add_argument("--pristine", required=True)
    ap.add_argument("--mutants", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--ids", default="")
    ap.add_argument("--order")
    ap.add_argument("--baseline")
    ap.add_argument("--timeout", type=int, default=2400)
    args = ap.parse_args()
    ms = load_mutants(Path(args.mutants))
    if args.mode == "validate":
        return do_validate(args, ms)
    if args.mode == "test-loop":
        return do_test_loop(args, ms)
    ids = [i for i in args.ids.split(",") if i]
    chosen = [m for m in ms if m["id"] in ids]
    missing = set(ids) - {m["id"] for m in chosen}
    if missing:
        print("unknown ids:", sorted(missing))
    if args.mode == "verify-batch":
        do_verify(args, chosen, batch=True)
    else:
        for m in chosen:
            do_verify(args, [m], batch=False)


if __name__ == "__main__":
    sys.exit(main())
