# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Make kyubi's packages from its built programs (D800; packages.yml).

    package.py linux   --app DIR --out DIR --runtime FILE   an AppImage
    package.py windows --app DIR --out DIR                  an installer

DIR holds what app.yml puts together: the programs `kyubi`, `kyubi-decoder`,
`kyubi-player` and `kyubi-tor`, `commit`, and on Linux `lib/`, the libraries
the AppImage brings along. FILE is the AppImage runtime
(https://github.com/AppImage/type2-runtime).

Both are made on Linux, from the distribution's own tools: patchelf, strip
and mksquashfs for the AppImage, makensis for the installer.

The version is the workspace's, and for a build between two releases the
commit's time and hash too, so that a later build has a higher version:
0.0.0+20261223141923.f95a3d63d. A build of the tag v<version> has the
version alone.

Before it packs anything, it refuses programs that hold a path of the
machine that built them (D801) or the automation endpoint, or need a
library that a clean machine may lack. Standard library only.
"""

from __future__ import annotations

import argparse
import datetime
import importlib
import os
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import build_paths  # noqa: E402

release_check = importlib.import_module("release-check")

ROOT = Path(__file__).resolve().parent.parent
PROGRAMS = ("kyubi", "kyubi-decoder", "kyubi-player", "kyubi-tor")
LINUX = ROOT / "packaging" / "linux"
WINDOWS = ROOT / "packaging" / "windows"

# What the programs may ask of a system. Every Linux desktop has these, and
# this glibc is Debian 12's (2023); the rest comes along in `lib/`.
OF_LINUX = {"ld-linux-x86-64.so.2", "libc.so.6", "libgcc_s.so.1", "libm.so.6", "libxcb.so.1"}
NEWEST_GLIBC = (2, 36)
# Parts of every Windows 10 since version 1903, seen in the programs built on
# 2026-12-23. vcruntime140.dll is none, and a program that needs it does not
# start on a clean machine.
OF_WINDOWS = {
    f"{name}.dll"
    for name in (
        "advapi32 api-ms-win-shcore-scaling-l1-1-1 bcrypt bcryptprimitives combase comctl32 crypt32 "
        "d3d11 dcomp dwmapi dwrite dxgi gdi32 icuuc imm32 iphlpapi kernel32 ntdll ole32 oleaut32 pdh "
        "powrprof psapi shell32 uiautomationcore user32 userenv winmm ws2_32"
    ).split()
}


def die(reason: str) -> None:
    sys.exit(f"package: {reason}")


def run(*command: str | Path, **kwargs: object) -> str:
    done = subprocess.run(
        [str(c) for c in command], capture_output=True, text=True, encoding="utf-8", check=False, **kwargs
    )
    if done.returncode != 0:
        die(f"{command[0]} exited {done.returncode}:\n{done.stdout}{done.stderr}")
    return done.stdout.strip()


def version(commit: str) -> str:
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    base = manifest["workspace"]["package"]["version"]
    if f"v{base}" in run("git", "tag", "--points-at", commit, cwd=ROOT).splitlines():
        return base
    seconds = int(run("git", "show", "-s", "--format=%ct", commit, cwd=ROOT))
    when = datetime.datetime.fromtimestamp(seconds, datetime.UTC)
    return f"{base}+{when:%Y%m%d%H%M%S}.{commit[:9]}"


def check_needs(system: str, app: Path, programs: list[Path]) -> None:
    """Refuse a program that needs what a clean machine may lack."""
    for program in programs:
        if system == "windows":
            lines = run("objdump", "-p", program).splitlines()
            needs = {line.split()[-1].lower() for line in lines if "DLL Name:" in line}
            strange = {n for n in needs if n not in OF_WINDOWS and not n.startswith("api-ms-win-core-")}
        else:
            lines = run("readelf", "-dW", program).splitlines()
            needs = {line.split("[")[1].rstrip("]") for line in lines if "(NEEDED)" in line}
            strange = needs - OF_LINUX - {p.name for p in (app / "lib").iterdir()}
            newest = max(
                tuple(int(n) for n in found.split("."))
                for found in re.findall(r"GLIBC_([0-9.]+)", run("readelf", "-VW", program))
            )
            if newest > NEWEST_GLIBC:
                strange.add("glibc " + ".".join(map(str, newest)))
        if not needs:
            die(f"found nothing that {program.name} needs, which cannot be")
        if strange:
            die(f"{program.name} needs what a clean machine may lack: {', '.join(sorted(strange))}")


def executable(path: Path) -> None:
    path.chmod(0o755)


def appimage(app: Path, work: Path, out: Path, name: str, runtime: Path, when: int) -> Path:
    tree = work / "AppDir"
    program = tree / "usr" / "lib" / "kyubi"
    program.mkdir(parents=True)
    for binary in PROGRAMS:
        to = program / binary
        shutil.copyfile(app / binary, to)
        executable(to)
        # The line tables go, three quarters of the file; the functions'
        # names stay, for a backtrace.
        run("strip", "--strip-debug", to)
        run("patchelf", "--set-rpath", "$ORIGIN/lib", to)
    shutil.copyfile(app / "commit", program / "commit")
    shutil.copyfile(ROOT / "LICENSE", program / "LICENSE.txt")
    shutil.copyfile(work / "THIRD-PARTY.txt", program / "THIRD-PARTY.txt")
    # The same again with the libraries that a system may lack: AppRun takes
    # it only there. An older libxkbcommon does not know every key of a newer
    # system's compose table, so the system's own comes first. mksquashfs
    # stores equal files once.
    whole = tree / "usr" / "lib" / "kyubi-with-libraries"
    shutil.copytree(program, whole)
    (whole / "lib").mkdir()
    for library in sorted((app / "lib").glob("*.so.*")):
        to = whole / "lib" / library.name
        shutil.copyfile(library, to)
        executable(to)
        run("patchelf", "--set-rpath", "$ORIGIN", to)
    for icon in (LINUX / "icons").glob("*.png"):
        to = tree / "usr/share/icons/hicolor" / f"{icon.stem}x{icon.stem}" / "apps/kyubi.png"
        to.parent.mkdir(parents=True)
        shutil.copyfile(icon, to)
    shutil.copyfile(LINUX / "AppRun", tree / "AppRun")
    executable(tree / "AppRun")
    # What a program that manages AppImages reads: one entry and its icon.
    shutil.copyfile(LINUX / "kyubi.desktop", tree / "kyubi.desktop")
    shutil.copyfile(LINUX / "icons" / "256.png", tree / "kyubi.png")
    (tree / ".DirIcon").symlink_to("kyubi.png")

    squashed = work / "kyubi.squashfs"
    # No name, number or time of the building machine enters it.
    run("mksquashfs", tree, squashed, "-root-owned", "-noappend", "-no-xattrs", "-quiet", "-no-progress",
        "-comp", "zstd", "-Xcompression-level", "19", "-b", "1M",
        "-mkfs-time", str(when), "-all-time", str(when),
        env={k: v for k, v in os.environ.items() if k != "SOURCE_DATE_EPOCH"})
    package = out / f"Kyubi-{name}-x86_64.AppImage"
    with package.open("wb") as to:
        to.write(runtime.read_bytes())
        with squashed.open("rb") as image:
            shutil.copyfileobj(image, to, 1 << 22)
    executable(package)
    return package


def installer(app: Path, work: Path, out: Path, name: str, when: int) -> Path:
    files = work / "app"
    files.mkdir()
    for file in (*(f"{program}.exe" for program in PROGRAMS), "commit"):
        shutil.copyfile(app / file, files / file)
    shutil.copyfile(LINUX / "icons" / "128.png", files / "kyubi.png")
    shutil.copyfile(ROOT / "LICENSE", files / "LICENSE.txt")
    shutil.copyfile(work / "THIRD-PARTY.txt", files / "THIRD-PARTY.txt")
    for file in files.iterdir():
        os.utime(file, (when, when))
    package = out / f"Kyubi-{name}-x86_64-setup.exe"
    defines = [
        f"-DAPP={files}",
        f"-DICO={ROOT / 'crates/kyubi/resources/kyubi.ico'}",
        f"-DVERSION={name}",
        f"-DOUT={package}",
    ]
    # A fork's packages name the fork.
    if repository := os.environ.get("GITHUB_REPOSITORY"):
        defines.append(f"-DURL=https://github.com/{repository}")
    run("makensis", "-V2", "-WX", "-INPUTCHARSET", "UTF8", *defines, WINDOWS / "kyubi.nsi",
        env={**os.environ, "SOURCE_DATE_EPOCH": str(when)})
    return package


def main() -> int:
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    ap.add_argument("system", choices=["linux", "windows"])
    ap.add_argument("--app", type=Path, required=True, metavar="DIR")
    ap.add_argument("--out", type=Path, required=True, metavar="DIR")
    ap.add_argument("--work", type=Path, required=True, metavar="DIR", help="an empty or new directory")
    ap.add_argument("--runtime", type=Path, metavar="FILE")
    ap.add_argument("--version", help="for tests: this version instead of the commit's")
    args = ap.parse_args()
    # makensis works in its script's directory.
    args.app, args.out, args.work = args.app.resolve(), args.out.resolve(), args.work.resolve()
    if args.system == "linux" and args.runtime is None:
        die("an AppImage needs --runtime")
    exe = ".exe" if args.system == "windows" else ""
    programs = [args.app / f"{program}{exe}" for program in PROGRAMS]
    if found := build_paths.of_files(programs):
        die("a program holds paths of the machine that built it:\n  " + "\n  ".join(found))
    if any(release_check.contains(p, release_check.sentinel()) for p in programs):
        die("a program holds the automation endpoint, which only a dev build has")
    check_needs(args.system, args.app, programs)
    commit = (args.app / "commit").read_text(encoding="utf-8").strip()
    name = args.version or version(commit)
    when = int(run("git", "show", "-s", "--format=%ct", commit, cwd=ROOT))
    args.work.mkdir(parents=True, exist_ok=True)
    if any(args.work.iterdir()):
        die(f"{args.work} is not empty")
    args.out.mkdir(parents=True, exist_ok=True)
    notices = args.work / "THIRD-PARTY.txt"
    print(run(sys.executable, ROOT / "scripts/third_party.py", args.system, notices))
    with notices.open("a", encoding="utf-8", newline="\n") as to:
        for path in sorted((args.app / "lib").glob("*.copyright")):
            to.write(f"{'=' * 72}\nThe library {path.stem}, from Debian\n{'=' * 72}\n\n")
            to.write(path.read_text(encoding="utf-8") + "\n")
    if args.system == "linux":
        package = appimage(args.app, args.work, args.out, name, args.runtime, when)
    else:
        package = installer(args.app, args.work, args.out, name, when)
    print(f"package: {package.name}, {package.stat().st_size / 1e6:.0f} MB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
