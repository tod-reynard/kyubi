# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build kyubi's programs as people get them (D801).

    uv run --no-project python scripts/release_build.py PROGRAM... [--to DIR]

This is `cargo build --release` with three additions:

- A path of the building machine never enters a program. Rust and C both
  write the paths of their sources into it, for panics, assertions and line
  tables, and such a path holds the user's name. Here the cargo home, the
  toolchain and the checkout are written as /cargo, /rust and /kyubi.
- On Windows the C runtime is linked in. A clean Windows has no
  vcruntime140.dll, and without it no program starts.
- On Linux the C++ library is linked in (D1007): a clean machine may lack
  libstdc++.so.6 or have one that is too old, and the decoding process
  cleans fonts with C++.

`--to DIR` copies the programs there, on Windows with their .pdb files.
app.yml and scripts/release-check.py build through this file. Standard
library only.
"""

from __future__ import annotations

import argparse
import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WINDOWS = os.name == "nt"
LINUX = sys.platform == "linux"
EXE = ".exe" if WINDOWS else ""
# The workspace of each program (D5).
PROGRAMS = {"kyubi": ROOT, "kyubi-decoder": ROOT, "kyubi-tor": ROOT / "tor"}


def cargo_home() -> Path:
    return Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo").resolve()


def renamed() -> list[tuple[Path, str]]:
    """The directories whose paths the compilers see, and what they write
    instead. A later entry wins, so the home directory is the fallback."""
    sysroot = subprocess.run(
        ["rustc", "--print", "sysroot"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout.strip()
    # Outside the checkout only where the environment says so.
    target = os.environ.get("CARGO_TARGET_DIR")
    return [
        (Path.home().resolve(), "/builder"),
        (cargo_home(), "/cargo"),
        (Path(sysroot).resolve(), "/rust"),
        (ROOT, "/kyubi"),
        *([(Path(target).resolve(), "/kyubi/target")] if target else []),
    ]


def cxx_library() -> Path | None:
    """The directory of the C++ compiler's static library, if it has one.
    Fedora keeps it in a package of its own. scripts/package.py refuses a
    program that was linked without."""
    compiler = shutil.which(os.environ.get("CXX", "c++"))
    if compiler is None:
        return None
    found = Path(
        subprocess.run(
            [compiler, "-print-file-name=libstdc++.a"], capture_output=True, text=True, check=True
        ).stdout.strip()
    )
    # Without one the answer is the bare name.
    return found.resolve().parent if found.is_absolute() else None


def environment() -> dict[str, str]:
    """The environment a release build runs in."""
    env = dict(os.environ)
    names = renamed()
    # Encoded, since a path may hold a space.
    flags = [f"--remap-path-prefix={path}={name}" for path, name in names]
    if WINDOWS:
        flags.append("-Ctarget-feature=+crt-static")
    if LINUX and (library := cxx_library()):
        # cc-rs names it to rustc, which looks for it in this directory.
        env["CXXSTDLIB"] = "static=stdc++"
        flags.append(f"-Lnative={library}")
    given = env.pop("RUSTFLAGS", "").split()
    if "CARGO_ENCODED_RUSTFLAGS" in env:
        given = [f for f in env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f") if f]
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join([*given, *flags])
    if WINDOWS:
        # Microsoft's compiler reads CL before its command line. The switch
        # cuts the directory from __FILE__, which C asserts keep; it is
        # undocumented and has no counterpart for a new name. A quote is
        # allowed around a path that holds a space.
        cut = " ".join(f'"/d1trimfile:{path}\\\\"' for path, _ in reversed(names))
        env["CL"] = f"{cut} {env.get('CL', '')}".strip()
    else:
        c = [f"-ffile-prefix-map={path}={name}" for path, name in names]
        for var in ("CFLAGS", "CXXFLAGS"):
            env[var] = " ".join([env.get(var, ""), *(shlex.quote(f) for f in c)]).strip()
        # cc-rs then reads the quotes.
        env["CC_SHELL_ESCAPED_FLAGS"] = "1"
    return env


def build(program: str) -> int:
    where = PROGRAMS[program]
    command = ["cargo", "build", "--release", "-p", program, "--locked"]
    print(f"build: {' '.join(command)}", flush=True)
    return subprocess.run(command, cwd=where, env=environment(), check=False).returncode


def built(program: str) -> Path:
    given = os.environ.get("CARGO_TARGET_DIR")
    return (Path(given) if given else PROGRAMS[program] / "target") / "release" / f"{program}{EXE}"


def main() -> int:
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    ap.add_argument("programs", nargs="+", choices=sorted(PROGRAMS), metavar="PROGRAM")
    ap.add_argument("--to", type=Path, metavar="DIR")
    args = ap.parse_args()
    for program in args.programs:
        if code := build(program):
            return code
        if args.to is None:
            continue
        args.to.mkdir(parents=True, exist_ok=True)
        done = built(program)
        shutil.copy2(done, args.to)
        if WINDOWS:
            # The .pdb names the functions in a backtrace.
            shutil.copy2(done.with_name(f"{program.replace('-', '_')}.pdb"), args.to)
    return 0


if __name__ == "__main__":
    sys.exit(main())
