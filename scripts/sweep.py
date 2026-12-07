# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Delete build output that cargo no longer uses (`just sweep`).

Cargo never removes the output of a unit it has stopped building: a crate
built with another feature set, under another profile, or before a lockfile
change keeps its directory under `<target>/<profile>/build/<crate>/<hash>/`
for good, and its incremental caches stay under
`<target>/<profile>/incremental/`. Over a few days of work that grew the
root workspace's target directory past 40 GB (TODO.md, "Keep the build
directory from growing without bound").

A unit directory names its unit in `fingerprint/` (`lib-tokio`,
`test-integration-test-wire`, `build-script-build-script-build`, ...), and
its `out/` holds either linked output (`.rlib`, `.exe`, ...) or metadata
alone (`.rmeta`, from `cargo check`, clippy and rustdoc). Directories of the
same profile, crate, unit and kind are copies of one another for different
feature sets or dependency versions. The sweep keeps, of each such group,
the most recently built directory and every directory built within the last
`--hours` hours (default 72), and deletes the rest. It deletes incremental
caches not written within that time. A directory without a fingerprint is a
leftover and goes once it is that old, and a profile none of whose units
was built within the window goes whole. `just check` runs the sweep first,
and `just quick` sweeps its own worktree's `target/quick` before it builds,
at most once a day.

What it deletes may be rebuilt: a copy last built before the window is
built again if a command needs it after all.

The sweep takes cargo's own locks on each profile directory before it
touches it, and skips a profile whose lock a running build holds, so it
never deletes under a build.

Standard library only; run as `uv run --no-project python scripts/sweep.py`.
"""

from __future__ import annotations

import argparse
import contextlib
import os
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path

# The files cargo locks in a profile directory (the build directory layout
# of cargo 1.100: `.cargo-lock`, `.cargo-build-lock`, `.cargo-artifact-lock`).
LOCK_NAMES = (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock")

# Extensions of linked output, as opposed to `.rmeta` alone.
LINKED = {".rlib", ".exe", ".dll", ".so", ".dylib"}


@dataclass
class Unit:
    path: Path
    crate: str
    key: str | None  # the unit's fingerprint name, or None for a leftover
    linked: bool
    used: float  # when any file inside was last written
    size: int


def walk_stats(path: Path) -> tuple[float, int]:
    """When the files under `path` were last written, and their total size.

    Access times are not counted. They would tell a unit that is still linked
    from one nothing uses, but on the development machine (Windows, NTFS
    last-access updates on) something outside cargo, not identified, reads
    every file under `target/` again within the hour: on 2026-12-04 all 486 of
    the units in `target/debug` unwritten for over 72 hours had an access time
    under an hour old, so a sweep that counted them deleted nothing while the
    drive filled. By modification time an old copy still in use may go and be
    rebuilt; the newest copy of each unit is always kept.
    """
    newest = 0.0
    total = 0
    for root, _dirs, files in os.walk(path):
        for name in files:
            try:
                st = os.stat(os.path.join(root, name), follow_symlinks=False)
            except OSError:
                continue
            newest = max(newest, st.st_mtime)
            total += st.st_size
    if newest == 0.0:
        with contextlib.suppress(OSError):
            newest = path.stat().st_mtime
    return newest, total


def unit_key(unit_dir: Path) -> str | None:
    fingerprint = unit_dir / "fingerprint"
    if not fingerprint.is_dir():
        return None
    for entry in sorted(fingerprint.iterdir()):
        name = entry.name
        if name == "invoked.timestamp" or name.endswith(".json"):
            continue
        if name.startswith(("dep-", "output-")):
            continue
        return name
    return None


def is_linked(unit_dir: Path) -> bool:
    """Whether `out/` holds linked output, not `.rmeta` metadata alone."""
    out = unit_dir / "out"
    if not out.is_dir():
        return False
    for entry in out.iterdir():
        if not entry.is_file():
            continue
        if entry.suffix in LINKED:
            return True
        # An executable has no extension on Unix.
        if os.name != "nt" and entry.suffix == "" and os.access(entry, os.X_OK):
            return True
    return False


def units(profile: Path) -> list[Unit]:
    found = []
    build = profile / "build"
    if not build.is_dir():
        return found
    for crate_dir in sorted(build.iterdir()):
        if not crate_dir.is_dir():
            continue
        for unit_dir in sorted(crate_dir.iterdir()):
            if not unit_dir.is_dir():
                continue
            used, size = walk_stats(unit_dir)
            found.append(
                Unit(
                    path=unit_dir,
                    crate=crate_dir.name,
                    key=unit_key(unit_dir),
                    linked=is_linked(unit_dir),
                    used=used,
                    size=size,
                )
            )
    return found


def stale_units(found: list[Unit], cutoff: float) -> list[Unit]:
    # A profile no command has built within the window (one that was
    # removed, or `automation-opt` left alone) goes whole: keeping the newest
    # copy of each unit would keep its entire tree for good.
    if found and max(u.used for u in found) < cutoff:
        return list(found)
    groups: dict[tuple[str, str | None, bool], list[Unit]] = {}
    for unit in found:
        groups.setdefault((unit.crate, unit.key, unit.linked), []).append(unit)
    stale = []
    for (_crate, key, _linked), members in groups.items():
        members.sort(key=lambda u: u.used, reverse=True)
        # A leftover without a fingerprint has no newest copy worth keeping.
        keep_newest = 0 if key is None else 1
        for unit in members[keep_newest:]:
            if unit.used < cutoff:
                stale.append(unit)
    return stale


def stale_incremental(profile: Path, cutoff: float) -> list[tuple[Path, int]]:
    incremental = profile / "incremental"
    stale = []
    if not incremental.is_dir():
        return stale
    for entry in sorted(incremental.iterdir()):
        if not entry.is_dir():
            continue
        used, size = walk_stats(entry)
        if used < cutoff:
            stale.append((entry, size))
    return stale


@contextlib.contextmanager
def profile_locks(profile: Path):
    """Holds cargo's locks on `profile`, or yields False if a build holds one."""
    handles = []
    try:
        for name in LOCK_NAMES:
            path = profile / name
            if not path.exists():
                continue
            handle = open(path, "r+b")  # noqa: SIM115 - held until the sweep ends
            handles.append(handle)
            if not try_lock(handle):
                yield False
                return
        yield True
    finally:
        for handle in handles:
            unlock(handle)
            handle.close()


def try_lock(handle) -> bool:
    if os.name == "nt":
        import msvcrt

        try:
            handle.seek(0)
            msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            return False
        return True
    import fcntl

    try:
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        return False
    return True


def unlock(handle) -> None:
    with contextlib.suppress(OSError):
        if os.name == "nt":
            import msvcrt

            handle.seek(0)
            msvcrt.locking(handle.fileno(), msvcrt.LK_UNLCK, 1)
        else:
            import fcntl

            fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


def human(size: float) -> str:
    for unit in ("B", "KB", "MB", "GB"):
        if size < 1024 or unit == "GB":
            return f"{size:.1f} {unit}"
        size /= 1024
    return f"{size:.1f} GB"


def quick_targets(repo: Path) -> list[Path]:
    """`just quick`'s check-only target directories (scripts/quick-target.sh).

    Each git worktree of the checkout builds into its own `target/quick`, so
    the sweep visits every worktree's, also one whose agent has finished and
    will run nothing more, and the directory KYUBI_QUICK_TARGET names.
    """
    found = [repo / "target" / "quick"]
    try:
        listing = subprocess.run(
            ["git", "worktree", "list", "--porcelain"],
            cwd=repo,
            capture_output=True,
            text=True,
            check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        listing = ""
    for line in listing.splitlines():
        if line.startswith("worktree "):
            found.append(Path(line.removeprefix("worktree ")) / "target" / "quick")
    if os.environ.get("KYUBI_QUICK_TARGET"):
        found.append(Path(os.environ["KYUBI_QUICK_TARGET"]))
    unique: dict[Path, Path] = {}
    for path in found:
        unique.setdefault(path.resolve(), path)
    return list(unique.values())


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--hours",
        type=float,
        default=72.0,
        help="keep anything built this recently (default 72)",
    )
    parser.add_argument(
        "--dry-run", action="store_true", help="print what would go, delete nothing"
    )
    parser.add_argument(
        "targets",
        nargs="*",
        help=(
            "target directories (default: $CARGO_TARGET_DIR, else target,"
            " tor/target, target/quick of every worktree of this checkout and"
            " $KYUBI_QUICK_TARGET)"
        ),
    )
    args = parser.parse_args()

    repo = Path(__file__).resolve().parent.parent
    if os.environ.get("CARGO_TARGET_DIR"):
        default = [Path(os.environ["CARGO_TARGET_DIR"])]
    else:
        default = [repo / "target", repo / "tor" / "target"] + quick_targets(repo)
    targets = [Path(t) for t in args.targets] or default
    cutoff = time.time() - args.hours * 3600
    verb = "would free" if args.dry_run else "freed"
    grand = 0
    for target in targets:
        if not target.is_dir():
            continue
        for profile in sorted(p for p in target.iterdir() if (p / "build").is_dir()):
            with profile_locks(profile) as held:
                if not held:
                    print(f"sweep: {profile}: a build holds its lock, skipped")
                    continue
                stale = [(u.path, u.size) for u in stale_units(units(profile), cutoff)]
                stale += stale_incremental(profile, cutoff)
                freed = 0
                for path, size in stale:
                    if not args.dry_run:
                        shutil.rmtree(path, ignore_errors=True)
                        if path.exists():
                            continue
                    freed += size
                grand += freed
                print(
                    f"sweep: {profile}: {len(stale)} directories, {verb} {human(freed)}"
                )
    print(f"sweep: {verb} {human(grand)} in all")
    return 0


if __name__ == "__main__":
    sys.exit(main())
