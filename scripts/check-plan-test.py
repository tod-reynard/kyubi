# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Test that `just lint` and `just check` check what a change can affect (D83).

    uv run --no-project python scripts/check-plan-test.py   (`just check-plan-test`)

Three parts, over scripts/check-plan.py:

1. the cargo stages of `just check` for fixed lists of changed paths,
   against this repository's own manifests: a documentation change runs
   no stage and no cargo at all (cargo is pointed at a program that does
   not exist), a kyubi-ui change runs root clippy alone, a kyubi-core
   change root clippy, the Verus gates of kyubi-core and of the islands
   that depend on it, and kyubi-core's erasure build, a kyubi-socks
   change tor clippy, its gate and its erasure build, and a path nobody
   classified, or a crate change when cargo cannot be read, every stage;
2. the format check of `just lint` for such lists: cargo fmt on the
   changed packages formatted as Rust, verusfmt on the changed files of
   the packages verusfmt formats, and the whole `just fmt-check` when a
   formatting setting or the justfile changed;
3. in a throwaway git repository, which paths count as changed:
   committed, staged, unstaged and untracked files and both sides of a
   rename, never an ignored file; and that without a merge base with
   origin/master every stage runs and the whole format check is asked
   for.

The crates gated by Verus and built for erasure are read from the
justfile, as `just check` passes them. Standard library and git only.
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
# A cloud machine has git put the privacy guard in every new repository
# (scripts/cloud.sh); these are for a moment.
os.environ["GIT_TEMPLATE_DIR"] = ""
NO_CARGO = str(ROOT / "no-such-cargo")

spec = importlib.util.spec_from_file_location("check_plan", HERE / "check-plan.py")
assert spec is not None and spec.loader is not None
qp = importlib.util.module_from_spec(spec)
sys.modules["check_plan"] = qp
spec.loader.exec_module(qp)
qp.BASE_REF = "origin/master"  # whatever KYUBI_CHECK_BASE says

failures: list[str] = []


def justfile_list(name: str) -> list[str]:
    m = re.search(rf'^{name} := "([^"]*)"$', (ROOT / "justfile").read_text(encoding="utf-8"), re.M)
    if not m:
        sys.exit(f"check-plan-test: the justfile has no `{name} := \"...\"` line")
    return m.group(1).split()


VERIFIED = justfile_list("verified")
ERASED = justfile_list("erased")
ALL = {"clippy-root", "clippy-tor"} | {f"verus:{c}" for c in VERIFIED} | {f"erasure:{c}" for c in ERASED}
CORE = {"clippy-root", "verus:kyubi-core", "verus:kyubi-settings", "verus:kyubi-media", "erasure:kyubi-core"}
SOCKS = {"clippy-tor", "verus:kyubi-socks", "erasure:kyubi-socks"}


@contextlib.contextmanager
def cargo(program: str):
    old = os.environ.get("KYUBI_CHECK_PLAN_CARGO")
    os.environ["KYUBI_CHECK_PLAN_CARGO"] = program
    try:
        yield
    finally:
        if old is None:
            del os.environ["KYUBI_CHECK_PLAN_CARGO"]
        else:
            os.environ["KYUBI_CHECK_PLAN_CARGO"] = old


def main_of(root: Path, *args: str, stdin: str = "") -> tuple[int, str, str]:
    """Run check-plan.py's main() in-process at the given root: status, stdout, stderr."""
    out, err = io.StringIO(), io.StringIO()
    old_root, old_argv, old_stdin = qp.ROOT, sys.argv, sys.stdin
    qp.ROOT, sys.argv, sys.stdin = root, ["check-plan.py", *args], io.StringIO(stdin)
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            status = qp.main()
    finally:
        qp.ROOT, sys.argv, sys.stdin = old_root, old_argv, old_stdin
    return status, out.getvalue(), err.getvalue()


def stages(root: Path, paths: list[str] | None, *extra: str) -> tuple[set[str], str]:
    args = ["--verified", " ".join(VERIFIED), "--erased", " ".join(ERASED), *extra]
    if paths is not None:
        args += ["--paths", "-"]
    status, out, err = main_of(root, *args, stdin="\n".join(paths or []))
    if status != 0:
        failures.append(f"check-plan.py exited {status}:\n{err}")
    return set(out.split()), err


def expect(label: str, got: object, want: object, report: str) -> None:
    if got == want:
        print(f"check-plan-test: ok: {label}")
    else:
        failures.append(f"{label}: got {sorted(got) if isinstance(got, set) else got!r}, "
                        f"expected {sorted(want) if isinstance(want, set) else want!r}\n{report}")


STAGE_CASES: list[tuple[str, list[str], set[str], str]] = [
    ("documentation, CI and the other workspaces run no stage and no cargo",
     ["docs/architecture.md", "AGENTS.md", "TODO.md", "README.md", ".github/workflows/ci.yml",
      ".agents/skills/rust/SKILL.md", ".agents/agents/a.md", ".codex/agents/a.toml",
      "fuzz/fuzz_targets/socks_feed.rs", "lint-canary/src/main.rs",
      "e2e/harness/e2e.sh", "scripts/sweep.py", "scripts/check-plan-test.py", "rustfmt.toml",
      ".config/nextest.toml"],
     set(), NO_CARGO),
    ("no change runs no stage", [], set(), NO_CARGO),
    ("kyubi-ui runs root clippy alone", ["crates/kyubi-ui/src/lib.rs"], {"clippy-root"}, "cargo"),
    ("kyubi-core runs root clippy, its gate and its dependents', and its erasure",
     ["crates/kyubi-core/src/lib.rs"], CORE, "cargo"),
    ("kyubi-settings-macros runs root clippy and kyubi-settings' gate",
     ["crates/kyubi-settings-macros/src/lib.rs"], {"clippy-root", "verus:kyubi-settings"}, "cargo"),
    ("kyubi-media runs root clippy and its own gate",
     ["crates/kyubi-media/src/lib.rs"], {"clippy-root", "verus:kyubi-media"}, "cargo"),
    ("kyubi-socks runs tor clippy, its gate and its erasure", ["tor/kyubi-socks/src/lib.rs"], SOCKS, "cargo"),
    ("kyubi-platform runs both clippies, since kyubi-tor uses it (D632)",
     ["crates/kyubi-platform/src/harden.rs"], {"clippy-root", "clippy-tor"}, "cargo"),
    ("kyubi-tor runs tor clippy alone (kyubi-socks does not depend on it)",
     ["tor/kyubi-tor/src/main.rs"], {"clippy-tor"}, "cargo"),
    ("a tor/ file that kyubi-net includes runs both clippies",
     ["tor/kyubi-tor/tests/protocol-v1.jsonl"], {"clippy-root", "clippy-tor"}, "cargo"),
    ("the root lockfile runs every root stage, with no cargo to read", ["Cargo.lock"], CORE, NO_CARGO),
    ("tor's lockfile runs every tor stage, with no cargo to read", ["tor/Cargo.lock"], SOCKS, NO_CARGO),
    ("the root clippy.toml runs both clippies and every root stage", ["clippy.toml"], CORE | {"clippy-tor"}, NO_CARGO),
    ("the justfile runs everything", ["justfile"], ALL, NO_CARGO),
    ("the toolchain pin runs everything", ["rust-toolchain.toml"], ALL, NO_CARGO),
    ("the cargo configuration runs everything", [".cargo/config.toml"], ALL, NO_CARGO),
    ("the plan itself runs everything", ["scripts/check-plan.py"], ALL, NO_CARGO),
    ("an unclassified path runs everything", ["somewhere-new/file.txt"], ALL, NO_CARGO),
    ("a crate change with no cargo to read it runs everything", ["crates/kyubi-ui/src/lib.rs"], ALL, NO_CARGO),
]


def part_one() -> None:
    for label, paths, want, program in STAGE_CASES:
        with cargo(program):
            got, report = stages(ROOT, paths)
        expect(label, got, want, report)
    with cargo(NO_CARGO):
        got, report = stages(ROOT, None, "--all")
    expect("--all runs everything", got, ALL, report)
    # As the recipe runs it: one stage name a line, without a \r on Windows.
    out = subprocess.run(
        [sys.executable, str(HERE / "check-plan.py"), "--verified", " ".join(VERIFIED), "--erased", " ".join(ERASED),
         "--paths", "-"],
        input=b"justfile\n", capture_output=True, check=True,
    ).stdout
    for label, paths, want in [
        ("documentation alone is documentation alone",
         ["docs/architecture.md", "AGENTS.md", ".agents/agents/a.md", ".claude/agents/a.md", ".codex/agents/a.toml"],
         "true"),
        ("a workflow is not", ["docs/architecture.md", ".github/workflows/ci.yml"], "false"),
        ("a script is not", ["scripts/land.py"], "false"),
        ("a Markdown file inside a crate is not", ["crates/kyubi-ui/README.md"], "false"),
        ("no change is not", [], "false"),
    ]:
        with cargo(NO_CARGO):
            status, text, err = main_of(ROOT, "--docs-only", "--paths", "-", stdin="\n".join(paths))
        expect(f"docs-only: {label}", (status, text.strip()), (0, want), err)
    expect("the stages print one a line, with no carriage return",
           (b"\r" in out, set(out.decode().split("\n")) - {""}), (False, ALL), out.decode(errors="replace"))


def fmt(paths: list[str], program: str = "cargo") -> tuple[int, list[str], str]:
    with cargo(program):
        status, out, err = main_of(ROOT, "--fmt-check", "--dry-run", "--paths", "-", stdin="\n".join(paths))
    return status, out.splitlines(), err


def part_two() -> None:
    core_file = "crates/kyubi-core/src/lib.rs"
    socks_file = "tor/kyubi-socks/src/lib.rs"
    status, commands, err = fmt(["docs/architecture.md", "AGENTS.md", ".github/workflows/ci.yml"], NO_CARGO)
    expect("fmt: documentation checks nothing and runs no cargo", (status, commands), (0, []), err)
    status, commands, err = fmt(["crates/kyubi-ui/src/lib.rs", "crates/kyubi-net/Cargo.toml"])
    expect("fmt: cargo fmt on the changed root packages formatted as Rust",
           (status, commands), (0, ["cargo fmt --check -p kyubi-net -p kyubi-ui"]), err)
    status, commands, err = fmt([core_file, "crates/kyubi-core/Cargo.toml", socks_file,
                                 "tor/kyubi-tor/src/main.rs", "crates/kyubi-core/src/gone.rs"])
    expect("fmt: verusfmt on the changed files of kyubi-core and kyubi-socks, cargo fmt on kyubi-tor",
           (status, commands),
           (0, ["cargo fmt --check --manifest-path tor/Cargo.toml -p kyubi-tor",
                f"verusfmt --check --edition 2024 {core_file} {socks_file}"]), err)
    status, commands, err = fmt(["fuzz/fuzz_targets/socks_feed.rs", "lint-canary/src/main.rs"], NO_CARGO)
    expect("fmt: the fuzz targets and the canary each get their own cargo fmt",
           (status, commands),
           (0, ["cargo fmt --check --manifest-path fuzz/Cargo.toml",
                "cargo fmt --check --manifest-path lint-canary/Cargo.toml"]), err)
    for path in ("rustfmt.toml", "justfile", "rust-toolchain.toml", "Cargo.toml", "tor/Cargo.toml"):
        status, commands, err = fmt([path], NO_CARGO)
        expect(f"fmt: {path} asks for the whole fmt-check", status, qp.FMT_EVERYTHING, err)
    status, commands, err = fmt(["crates/kyubi-ui/src/lib.rs"], NO_CARGO)
    expect("fmt: a crate change with no cargo to read it asks for the whole fmt-check",
           status, qp.FMT_EVERYTHING, err)
    with cargo(NO_CARGO):
        status, _, err = main_of(ROOT, "--fmt-check", "--all")
    expect("fmt: --all asks for the whole fmt-check", status, qp.FMT_EVERYTHING, err)


def git(cwd: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "init.defaultBranch=main",
         "-c", "core.autocrlf=false", *args],
        cwd=cwd, capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL,
    ).stdout


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def part_three() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp) / "repo"
        (repo / "scripts").mkdir(parents=True)
        shutil.copy2(HERE / "check-plan.py", repo / "scripts" / "check-plan.py")
        write(repo / ".gitignore", "ignored.md\n")
        for name in ("README.md", "docs/a.md", "docs/b.md"):
            write(repo / name, "one\n")
        git(repo, "init", "-q")
        git(repo, "add", "-A")
        git(repo, "commit", "-q", "-m", "base")
        git(repo, "update-ref", "refs/remotes/origin/master", "HEAD")

        write(repo / "docs/b.md", "two\n")
        git(repo, "commit", "-q", "-am", "committed")
        git(repo, "mv", "README.md", "docs/readme.md")
        write(repo / "docs/c.md", "staged\n")
        git(repo, "add", "docs/c.md")
        write(repo / "docs/a.md", "unstaged\n")
        write(repo / "docs/d.md", "untracked\n")
        write(repo / "ignored.md", "ignored\n")

        with cargo(NO_CARGO):
            status, out, err = main_of(repo, "--print-paths")
            expect("git: committed, staged, unstaged, untracked and both sides of a rename; no ignored file",
                   set(out.split()), {"README.md", "docs/readme.md", "docs/a.md", "docs/b.md", "docs/c.md",
                                      "docs/d.md"}, err)
            got, report = stages(repo, None)
            expect("git: those documentation changes run no stage and no cargo", got, set(), report)
            status, out, err = main_of(repo, "--fmt-check", "--dry-run")
            expect("git: and no format check", (status, out), (0, ""), err)

            git(repo, "update-ref", "-d", "refs/remotes/origin/master")
            got, report = stages(repo, None)
            expect("git: without origin/master every stage runs", got, ALL, report)
            if "no merge base" not in report:
                failures.append(f"git: the report does not say there is no merge base:\n{report}")
            status, out, err = main_of(repo, "--docs-only")
            expect("git: and the change is not documentation alone", (status, out.strip()), (0, "false"), err)
            status, out, err = main_of(repo, "--fmt-check", "--dry-run")
            expect("git: and the whole format check is asked for", status, qp.FMT_EVERYTHING, err)


def main() -> int:
    part_one()
    part_two()
    part_three()
    if failures:
        for f in failures:
            print(f"check-plan-test: FAILED: {f}", file=sys.stderr)
        return 1
    print("check-plan-test: passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
