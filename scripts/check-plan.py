# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Choose the checks of `just lint` and `just check` that a branch's changes can affect (D83).

    check-plan.py --verified "<crates>" --erased "<crates>" [--all]
                  [--paths FILE] [--print-paths]
    check-plan.py --fmt-check [--islands "<files>"] [--all] [--paths FILE]
                  [--dry-run]
    check-plan.py --docs-only [--paths FILE]

`just check` runs `just lint` (Markdown, the skill mirror, REUSE, the Rust
format check and the Verus API scan, none of which builds) and then the
stages this script prints on stdout, one per line:

- `clippy-root` and `clippy-tor`: clippy on the root workspace and on tor/;
- `verus:<crate>`: `cargo verus verify` on one crate of `--verified`;
- `erasure:<crate>`: the plain build of one crate of `--erased`.

The changes are every path that differs from the merge base of HEAD with
`origin/master`, whose every tree passed CI (D76): committed, staged,
unstaged and untracked (not ignored) files, a rename counted as both its
old and its new path. `origin/master` is read as it is, never fetched;
an older one only adds paths. Without a merge base every stage runs, as
with `--all`. KYUBI_CHECK_BASE names another ref than origin/master,
to measure or show the checks of one change on top of one's own commit;
the gate before a commit is the default. `--paths` reads the paths from
a file (`-`: stdin) instead, for the tests (scripts/check-plan-test.py).

A path selects stages by these rules, first match wins; the report on
stderr names, for every stage, whether it runs and why:

1. the files that decide how `just check` builds (the justfile, these
   scripts, rust-toolchain.toml, .cargo/): every stage;
2. the root workspace's Cargo.toml, Cargo.lock and clippy.toml: root
   clippy and every root crate's stages; clippy.toml also tor clippy,
   to be safe (tor/clippy.toml shadows it today);
3. tor/Cargo.toml, tor/Cargo.lock and tor/clippy.toml: tor clippy and
   every tor crate's stages;
4. a file inside a package of either workspace (`cargo metadata
   --no-deps`), or one that a package's Rust source names in
   `include_str!`, `include_bytes!` or `#[path]`: the clippy of that
   package's workspace, and the Verus and erasure stages of every listed
   crate that is the package or depends on it by path, directly or not,
   as any kind of dependency;
5. any other file under crates/ or tor/: that workspace's clippy;
6. documentation, CI, the workspaces `just check` does not build
   (fuzz/, lint-canary/), e2e/ and the other scripts: no stage;
7. anything else: every stage, so a path nobody classified never skips
   a check.

cargo runs (for `cargo metadata`) only when a path falls under rule 4 or
5, so a change to documentation alone runs no cargo at all. If git or
cargo fails, every stage runs.

`--fmt-check` runs the format check of `just lint` instead: what `cargo
verus fmt --check` runs for `just fmt-check`, narrowed to the same
changed paths. cargo-verus formats a package with verusfmt, given every
.rs file under it, when its manifest has a [package.metadata.verus]
table without `fmt-as-rust`, and with `cargo fmt` otherwise
(source/cargo-verus/src/subcommands.rs at Verus 1ce6a59). So this runs
`cargo fmt --check` on each package of the second kind with a changed
file, verusfmt on each changed .rs file of the first kind, and the
canary's and the fuzz targets' `cargo fmt --check` when a file of theirs
changed. It exits 3, asking the recipe for the whole `just fmt-check`,
when a formatter setting or pin, the toolchain or a workspace manifest
changed (rule 1, rustfmt.toml, Cargo.toml, tor/Cargo.toml), a changed
.rs file under crates/ or tor/ is in no package, there is no merge base,
or with `--all`.

`--docs-only` prints `true` when every changed path is documentation that
no Rust source includes, and `false` otherwise, with nothing changed or
without a merge base too. ci.yml's `plan` job asks it whether the jobs that
compile are needed (D93). Documentation is docs/, the skills and agent
briefs, the licence texts and the Markdown at the root. A test that reads a
document when it runs is not seen here: kyubi-e2e's inventory test is the
one there is, and ci.yml's `fmt` job runs it for such a change.

Standard library only; run as
`uv run --no-project python scripts/check-plan.py`.
"""

from __future__ import annotations

import argparse
import io
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

# No __pycache__ beside the scripts in the worktree (REUSE would flag it).
sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parent.parent

# The ref whose merge base with HEAD the changes are counted from.
BASE_REF = os.environ.get("KYUBI_CHECK_BASE") or "origin/master"

# Rule 1: what decides how `just check` builds.
RUN_ALL_FILES = {
    "justfile",
    "rust-toolchain.toml",
    "scripts/check-plan.py",
    "scripts/check-target.sh",
    "scripts/check-seed.py",
}
RUN_ALL_DIRS = (".cargo/",)

# Rules 2 and 3.
ROOT_BUILD_FILES = {"Cargo.toml", "Cargo.lock", "clippy.toml"}
TOR_BUILD_FILES = {"tor/Cargo.toml", "tor/Cargo.lock", "tor/clippy.toml"}

# Rule 6: read by no cargo stage of `just check`. rustfmt.toml and
# .rumdl.toml are read by `just lint`, which always runs.
NO_CARGO_DIRS = (
    "docs/",
    ".agents/",
    ".claude/",
    ".codex/",
    ".github/",
    "LICENSES/",
    "e2e/",
    "fuzz/",
    "lint-canary/",
    "scripts/",
)
NO_CARGO_FILES = {
    "AGENTS.md",
    "CLAUDE.md",
    "README.md",
    "TODO.md",
    "LICENSE",
    "REUSE.toml",
    ".rumdl.toml",
    "rustfmt.toml",
    "deny.toml",
    # nextest reads it, and `just check` runs no test.
    ".config/nextest.toml",
    ".gitignore",
    ".gitattributes",
}

# --docs-only: what no compiler, test or workflow reads, but for the
# inventory test (see the docstring).
DOC_DIRS = ("docs/", ".agents/", ".claude/", ".codex/", "LICENSES/")
DOC_FILES = {"AGENTS.md", "CLAUDE.md", "README.md", "TODO.md", "LICENSE", "REUSE.toml", ".rumdl.toml"}

# The workspaces, by the directory of their manifest, and where their
# packages live.
WORKSPACES = {"root": "", "tor": "tor/"}
WORKSPACE_DIRS = ("crates/", "tor/")

# The format check of `just lint` checks every file when one of these
# changed: the formatters' settings or pins, or the workspaces' layout.
FMT_ALL_FILES = RUN_ALL_FILES | {"rustfmt.toml", "Cargo.toml", "tor/Cargo.toml"}
FMT_EVERYTHING = 3  # --fmt-check's exit status asking for the whole `just fmt-check`

# The workspaces `just fmt-check` formats but `just check` does not build.
OTHER_WORKSPACES = ("lint-canary/", "fuzz/")

INCLUDE = re.compile(r'(?:include_str|include_bytes)!\(\s*"([^"]+)"|#\[path\s*=\s*"([^"]+)"\]')


@dataclass
class Stage:
    name: str
    reasons: list[str] = field(default_factory=list)


@dataclass(frozen=True)
class Package:
    name: str
    workspace: str
    dir: str  # repository-relative, with a trailing slash
    deps: frozenset[str]  # names of its path dependencies, any kind
    verusfmt: bool  # formatted by verusfmt, not cargo fmt, under `cargo verus fmt`


def run(*args: str) -> str:
    return subprocess.run(
        list(args), cwd=ROOT, capture_output=True, text=True, check=True, stdin=subprocess.DEVNULL
    ).stdout


def changed_paths() -> tuple[str, list[str]]:
    """The merge base's short hash and every path changed since it."""
    base = run("git", "merge-base", "HEAD", BASE_REF).strip()
    paths: set[str] = set()
    for args in (
        ("diff", "--no-renames", "--name-only", "-z", base),
        ("diff", "--cached", "--no-renames", "--name-only", "-z", base),
        ("ls-files", "--others", "--exclude-standard", "-z"),
    ):
        paths.update(p for p in run("git", *args).split("\0") if p)
    return base[:7], sorted(paths)


def relative(path: Path) -> str:
    return path.resolve().relative_to(ROOT).as_posix()


def packages() -> dict[str, Package]:
    """Both workspaces' members, from `cargo metadata --no-deps`."""
    cargo = os.environ.get("KYUBI_CHECK_PLAN_CARGO", "cargo")
    found: dict[str, Package] = {}
    members = {
        workspace: json.loads(
            run(cargo, "metadata", "--no-deps", "--format-version", "1", "--offline",
                "--manifest-path", str(ROOT / prefix / "Cargo.toml"))
        )["packages"]
        for workspace, prefix in WORKSPACES.items()
    }
    # Over both: a package may use one of the other workspace.
    by_dir = {relative(Path(p["manifest_path"]).parent) + "/": p["name"] for ps in members.values() for p in ps}
    for workspace, ps in members.items():
        for p in ps:
            deps = frozenset(
                by_dir[relative(Path(d["path"])) + "/"]
                for d in p["dependencies"]
                if d.get("path") and relative(Path(d["path"])) + "/" in by_dir
            )
            # cargo-verus formats a package with verusfmt when it has a
            # [package.metadata.verus] table without `fmt-as-rust`
            # (source/cargo-verus/src/subcommands.rs, plan_formatting).
            verus = (p.get("metadata") or {}).get("verus")
            verusfmt = isinstance(verus, dict) and not verus.get("fmt-as-rust", False)
            pdir = relative(Path(p["manifest_path"]).parent) + "/"
            found[p["name"]] = Package(p["name"], workspace, pdir, deps, verusfmt)
    return found


def included_files() -> dict[str, set[str]]:
    """Each file that Rust source under crates/ or tor/ includes or names by
    #[path], mapped to the files that do. Reads no target directory."""
    out: dict[str, set[str]] = {}
    for top in WORKSPACE_DIRS:
        for dirpath, dirnames, filenames in os.walk(ROOT / top):
            dirnames[:] = [d for d in dirnames if d != "target" and not d.startswith(".")]
            for name in filenames:
                if not name.endswith(".rs"):
                    continue
                rs = Path(dirpath) / name
                try:
                    text = rs.read_text(encoding="utf-8")
                except (OSError, UnicodeDecodeError):
                    continue
                for m in INCLUDE.finditer(text):
                    try:
                        key = relative(rs.parent / (m.group(1) or m.group(2)))
                    except ValueError:
                        continue
                    out.setdefault(key, set()).add(relative(rs))
    return out


def owner(path: str, pkgs: dict[str, Package]) -> Package | None:
    """The innermost package whose directory holds the path."""
    best = None
    for pkg in pkgs.values():
        if path.startswith(pkg.dir) and (best is None or len(pkg.dir) > len(best.dir)):
            best = pkg
    return best


def closure(name: str, pkgs: dict[str, Package]) -> set[str]:
    """The package and every package it depends on by path."""
    seen = {name}
    todo = [name]
    while todo:
        for dep in pkgs[todo.pop()].deps:
            if dep not in seen:
                seen.add(dep)
                todo.append(dep)
    return seen


def workspace_of(crate: str) -> str:
    return "tor" if (ROOT / "tor" / crate).is_dir() else "root"


def stages_for(verified: list[str], erased: list[str]) -> list[Stage]:
    return (
        [Stage("clippy-root"), Stage("clippy-tor")]
        + [Stage(f"verus:{c}") for c in verified]
        + [Stage(f"erasure:{c}") for c in erased]
    )


def plan(paths: list[str], verified: list[str], erased: list[str]) -> list[Stage]:
    """The stages, each with the reasons it runs (none: it is skipped)."""
    stages = stages_for(verified, erased)
    by_name = {s.name: s for s in stages}

    def everything(why: str) -> None:
        for s in stages:
            s.reasons.append(why)

    def workspace_stages(workspace: str, why: str) -> None:
        by_name[f"clippy-{workspace}"].reasons.append(why)
        for s in stages:
            crate = s.name.partition(":")[2]
            if crate and workspace_of(crate) == workspace:
                s.reasons.append(why)

    includes = included_files()
    pkgs: dict[str, Package] = {}
    # Rules 1 to 3 need no package; a lockfile that a test includes is one.
    by_rule = RUN_ALL_FILES | ROOT_BUILD_FILES | TOR_BUILD_FILES
    if any(
        p not in by_rule and not p.startswith(RUN_ALL_DIRS) and (p.startswith(WORKSPACE_DIRS) or p in includes)
        for p in paths
    ):
        pkgs = packages()
    changed: dict[str, str] = {}  # package -> the first path that changed it

    for path in paths:
        if path in RUN_ALL_FILES or path.startswith(RUN_ALL_DIRS):
            everything(f"{path} decides how `just check` builds")
            continue
        if path in ROOT_BUILD_FILES:
            workspace_stages("root", path)
            if path == "clippy.toml":
                by_name["clippy-tor"].reasons.append(path)
            continue
        if path in TOR_BUILD_FILES:
            workspace_stages("tor", path)
            continue
        in_tree = path.startswith(WORKSPACE_DIRS)
        own = owner(path, pkgs) if in_tree else None
        if own is not None:
            changed.setdefault(own.name, path)
        elif in_tree:
            by_name["clippy-tor" if path.startswith("tor/") else "clippy-root"].reasons.append(path)
        including = {owner(f, pkgs) for f in includes.get(path, ())} - {None, own}
        for pkg in sorted(including, key=lambda p: p.name):
            changed.setdefault(pkg.name, f"{path} (included by {pkg.name})")
        if in_tree or including or path in NO_CARGO_FILES or path.startswith(NO_CARGO_DIRS):
            continue
        everything(f"{path} is not classified")

    for name, path in changed.items():
        # The other workspace too, where one of its packages uses this one:
        # kyubi-tor uses kyubi-platform (D632).
        workspaces = {pkgs[name].workspace} | {p.workspace for p in pkgs.values() if name in closure(p.name, pkgs)}
        for workspace in sorted(workspaces):
            by_name[f"clippy-{workspace}"].reasons.append(path)
    for s in stages:
        crate = s.name.partition(":")[2]
        if not crate or not pkgs:
            continue
        if crate not in pkgs:
            raise KeyError(crate)
        for hit in sorted(closure(crate, pkgs) & changed.keys()):
            s.reasons.append(changed[hit] if hit == crate else f"{changed[hit]} (via {hit})")
    return stages


def docs_only(paths: list[str]) -> bool:
    """Whether the paths are documentation alone, and at least one."""
    included = included_files()
    return bool(paths) and all(
        (p in DOC_FILES or p.startswith(DOC_DIRS)) and p not in included for p in paths
    )


def fmt_plan(paths: list[str], islands: list[str]) -> list[list[str]] | str:
    """The commands of the format check over the changed paths, or why the
    whole `just fmt-check` runs instead. They are what `cargo verus fmt
    --check` runs, narrowed: cargo fmt on each changed package formatted as
    Rust, verusfmt on each changed .rs file of a package verusfmt formats."""
    for path in paths:
        if path in FMT_ALL_FILES or path.startswith(RUN_ALL_DIRS):
            return f"{path} changed"
    pkgs: dict[str, Package] = {}
    if any(p.startswith(WORKSPACE_DIRS) for p in paths):
        pkgs = packages()
    cargo_fmt: dict[str, set[str]] = {ws: set() for ws in WORKSPACES}
    verus_files: list[str] = []
    others: set[str] = set()
    for path in paths:
        if path.startswith(OTHER_WORKSPACES):
            others.add(path.split("/", 1)[0])
            continue
        if not path.startswith(WORKSPACE_DIRS) or path in TOR_BUILD_FILES:
            continue
        pkg = owner(path, pkgs)
        if pkg is None:
            if path.endswith(".rs"):
                return f"{path} is in no package"
            continue
        if not pkg.verusfmt:
            cargo_fmt[pkg.workspace].add(pkg.name)
        elif path.endswith(".rs") and (ROOT / path).is_file():
            verus_files.append(path)
    commands: list[list[str]] = []
    for ws, names in cargo_fmt.items():
        if names:
            manifest = ["--manifest-path", f"{WORKSPACES[ws]}Cargo.toml"] if WORKSPACES[ws] else []
            commands.append(["cargo", "fmt", "--check", *manifest, *[a for n in sorted(names) for a in ("-p", n)]])
    for other in sorted(others):
        commands.append(["cargo", "fmt", "--check", "--manifest-path", f"{other}/Cargo.toml"])
    if verus_files:
        commands.append(["verusfmt", "--check", "--edition", "2024", *sorted(verus_files)])
    changed_islands = sorted(set(islands) & set(paths))
    if changed_islands:
        commands.append(["verusfmt", "--check", "--verus-only", "--edition", "2024", *changed_islands])
    return commands


def fmt_check(paths: list[str] | None, islands: list[str], dry_run: bool) -> int:
    """Run the format check over the changed paths. Exit 3: run the whole
    `just fmt-check` instead."""
    if paths is None:
        print(f"fmt: every file: no merge base with {BASE_REF}", file=sys.stderr)
        return FMT_EVERYTHING
    try:
        commands = fmt_plan(paths, islands)
    except (subprocess.CalledProcessError, OSError, ValueError) as err:
        commands = f"choosing the files failed ({type(err).__name__}: {err})"
    if isinstance(commands, str):
        print(f"fmt: every file: {commands}", file=sys.stderr)
        return FMT_EVERYTHING
    if not commands:
        print(f"fmt: no Rust changed in {len(paths)} changed path(s)", file=sys.stderr)
    for command in commands:
        if dry_run:
            print(" ".join(command))
            continue
        print("+ " + " ".join(command), file=sys.stderr, flush=True)
        status = subprocess.run(command, cwd=ROOT, stdin=subprocess.DEVNULL).returncode
        if status != 0:
            return 1 if status == FMT_EVERYTHING else status
    return 0


def main() -> int:
    # The recipe splits stdout into stage names: no \r from Windows' newline.
    if isinstance(sys.stdout, io.TextIOWrapper):
        sys.stdout.reconfigure(newline="\n")
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    ap.add_argument("--verified", default="", help="the crates `just verify` gates, space-separated")
    ap.add_argument("--erased", default="", help="the crates `just erasure` builds, space-separated")
    ap.add_argument("--all", action="store_true", help="every stage, whatever changed")
    ap.add_argument("--paths", help="read the changed paths from this file (-: stdin), not from git")
    ap.add_argument("--print-paths", action="store_true", help="print the changed paths and stop")
    ap.add_argument("--fmt-check", action="store_true",
                    help="run the format check of `just lint` instead; exit 3 asks for the whole `just fmt-check`")
    ap.add_argument("--docs-only", action="store_true",
                    help="print whether the changes are documentation alone, and stop")
    ap.add_argument("--islands", default="", help="with --fmt-check: the justfile's `islands`, space-separated")
    ap.add_argument("--dry-run", action="store_true", help="with --fmt-check: print the commands, run none")
    args = ap.parse_args()
    verified = args.verified.split()
    erased = args.erased.split()

    base = None
    paths: list[str] = []
    forced = None
    if args.all:
        forced = "`just check all` runs every stage"
    elif args.paths is not None:
        text = sys.stdin.read() if args.paths == "-" else Path(args.paths).read_text(encoding="utf-8")
        paths = sorted({line.strip() for line in text.splitlines() if line.strip()})
    else:
        try:
            base, paths = changed_paths()
        except (subprocess.CalledProcessError, OSError):
            forced = f"no merge base with {BASE_REF}"
    if args.print_paths:
        for p in paths:
            print(p)
        return 0 if forced is None else 1
    if args.docs_only:
        print("true" if forced is None and docs_only(paths) else "false")
        return 0
    if args.fmt_check:
        if args.all:
            print("fmt: every file: `just check all`", file=sys.stderr)
            return FMT_EVERYTHING
        return fmt_check(None if forced else paths, args.islands.split(), args.dry_run)

    stages = stages_for(verified, erased)
    if forced is None:
        try:
            stages = plan(paths, verified, erased)
        except (subprocess.CalledProcessError, OSError, ValueError, KeyError) as err:
            forced = f"choosing the stages failed ({type(err).__name__}: {err})"
    if forced is not None:
        for s in stages:
            s.reasons = [forced]
    else:
        where = f"the merge base with {BASE_REF}, {base}" if base else "the paths given"
        print(f"check: {len(paths)} path(s) changed since {where}", file=sys.stderr)
    for s in stages:
        if s.reasons:
            more = f" (+{len(s.reasons) - 1} more)" if len(s.reasons) > 1 else ""
            print(f"check: run  {s.name:<22} {s.reasons[0]}{more}", file=sys.stderr)
            print(s.name)
        else:
            print(f"check: skip {s.name:<22} nothing it reads changed", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
