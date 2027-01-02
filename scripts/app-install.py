# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Install the app CI built from master, as a normal app for this user (D93).

    just app-install              the newest finished build
    just app-install --wait       the build of origin/master as it is now, or
                                  a newer one, waiting for it if need be
    just app-install --rollback   the version installed before this one
    just app-install --from DIR   a directory holding the artifact's files

app.yml builds the artifact app-<os>-<commit> for each landing on master of
this clone's `origin` (a fork's own, in a fork). The files go to

    Windows   %LOCALAPPDATA%\\Programs\\Kyubi, with a Start menu entry
    Linux     $XDG_DATA_HOME/kyubi-app, with a link in ~/.local/bin, an
              entry for the desktop's menu and its icon

and need no administrator. The version replaced is kept in `previous`
beside them. Nothing here touches kyubi's settings, accounts or messages,
which live elsewhere. An older build never replaces a newer one, unless
--rollback asks for it. A kyubi that is running keeps running the old
version until it is closed and started again.

Standard library, git and gh only.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import origin_repo  # noqa: E402

ROOT = origin_repo.ROOT
PACKAGING = ROOT / "packaging/linux"
POLL_SECONDS = 30
WINDOWS = os.name == "nt"
OS_NAME = "windows" if WINDOWS else "linux"
EXE = ".exe" if WINDOWS else ""
PROGRAMS = tuple(f"{name}{EXE}" for name in ("kyubi", "kyubi-decoder", "kyubi-player", "kyubi-tor"))
# app.yml's `paths-ignore`, as git pathspecs: commits that touch nothing
# else get no build.
NO_BUILD = (":(exclude)docs", ":(exclude,glob)*.md", ":(exclude).agents", ":(exclude).claude")


def die(reason: str) -> None:
    print(f"app-install: {reason}", file=sys.stderr)
    sys.exit(1)


def say(text: str) -> None:
    print(f"app-install: {text}", flush=True)


def git(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, encoding="utf-8")


def contains(newer: str, older: str) -> bool:
    """Whether `newer` is `older` or descends from it."""
    return git("merge-base", "--is-ancestor", older, newer).returncode == 0


def install_dir() -> Path:
    if WINDOWS:
        return Path(os.environ["LOCALAPPDATA"]) / "Programs" / "Kyubi"
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "kyubi-app"


def installed_commit(where: Path) -> str | None:
    try:
        return (where / "commit").read_text(encoding="utf-8").strip() or None
    except OSError:
        return None


def fetch_master() -> str:
    done = git("fetch", "--quiet", "origin", "+refs/heads/master:refs/remotes/origin/master")
    if done.returncode != 0:
        die(f"could not fetch origin/master: {done.stderr.strip()}")
    # The newest commit that app.yml builds for.
    return git("log", "-1", "--format=%H", "refs/remotes/origin/master", "--", ".", *NO_BUILD).stdout.strip()


def find_run(env: dict[str, str], wanted: str, wait: bool) -> tuple[int, str]:
    """The newest successful app run on master, and its commit."""
    told = False
    while True:
        done = subprocess.run(
            ["gh", "run", "list", "--workflow", "app.yml", "--branch", "master", "--limit", "30",
             "--json", "databaseId,headSha,status,conclusion"],
            cwd=ROOT, capture_output=True, text=True, encoding="utf-8", env=env,
        )
        if done.returncode != 0 and not wait:
            die(f"gh could not list the app's builds: {done.stderr.strip()}")
        runs = json.loads(done.stdout) if done.returncode == 0 else []
        good = [r for r in runs if r["conclusion"] == "success"]
        if good and (not wait or contains(good[0]["headSha"], wanted)):
            return good[0]["databaseId"], good[0]["headSha"]
        if not wait:
            die("no finished build of the app; `--wait` waits for one")
        newer = [r for r in runs if contains(r["headSha"], wanted)]
        if newer and all(r["status"] == "completed" for r in newer):
            die(f"the build of {wanted[:9]} ended {newer[0]['conclusion']}; read it with "
                f"`just gh run view {newer[0]['databaseId']} --log-failed`")
        if not told:
            say(f"waiting for CI to build {wanted[:9]}")
            told = True
        time.sleep(POLL_SECONDS)


def check(files: Path) -> str:
    """Check the artifact's files against its checksums; its commit."""
    sums = files / "SHA256SUMS"
    if not sums.is_file():
        die("the build has no SHA256SUMS")
    listed = set()
    for line in sums.read_text(encoding="utf-8").splitlines():
        digest, _, name = line.partition("  ")
        if Path(name).name != name:
            die("SHA256SUMS names a file outside the build")
        if hashlib.sha256((files / name).read_bytes()).hexdigest() != digest:
            die(f"{name} does not match its checksum")
        listed.add(name)
    missing = {*PROGRAMS, "commit"} - listed
    if missing:
        die(f"the build lacks {', '.join(sorted(missing))}")
    return (files / "commit").read_text(encoding="utf-8").strip()


def files_of(where: Path) -> list[Path]:
    return [p for p in where.iterdir() if p.is_file()] if where.is_dir() else []


def running(program: Path) -> bool:
    """Whether a process runs this file: Windows then refuses to write it."""
    if not WINDOWS or not program.is_file():
        return False
    try:
        with program.open("r+b"):
            return False
    except OSError:
        return True


def clear(where: Path) -> None:
    """Remove a version. Windows does not delete a program still running, so
    it is moved aside and deleted by a later install."""
    aside = where.parent / "old"
    if aside.is_dir():
        shutil.rmtree(aside, ignore_errors=True)
    for path in files_of(where):
        try:
            path.unlink()
        except OSError:
            aside.mkdir(exist_ok=True)
            path.replace(aside / f"{time.time_ns()}-{path.name}")


def put(staged: Path, where: Path) -> None:
    """Make `staged`'s files the installed version and keep the one before
    in `previous`. Windows lets a running program's file be renamed within
    its volume, so the app may be open. If a step fails, the version that
    was installed is put back."""
    previous = where / "previous"
    previous.mkdir(parents=True, exist_ok=True)
    clear(previous)
    moved: list[Path] = []
    added: list[Path] = []
    try:
        for path in files_of(where):
            path.replace(previous / path.name)
            moved.append(path)
        for path in files_of(staged):
            path.replace(where / path.name)
            added.append(where / path.name)
    except OSError:
        for path in added:
            path.unlink(missing_ok=True)
        for path in moved:
            (previous / path.name).replace(path)
        raise


def desktop_line(line: str, argument: str, value: str) -> str:
    """A line of the desktop file with the installed program in it. What
    follows the program's name in Exec stays: the icon's menu has it."""
    if line.startswith("Exec=kyubi"):
        return f'Exec="{argument}"{line.removeprefix("Exec=kyubi")}'
    return f"TryExec={value}" if line.startswith("TryExec=") else line


# Names the application in a shortcut, as the installer does (kyubi.nsi): the
# taskbar and the Start menu find the icon's own menu by that (D1341), and a
# pinned entry and the running window are one button. PowerShell has no command
# for it, so this calls shell32's own.
NAME_SHORTCUT = r"""
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
[StructLayout(LayoutKind.Sequential, Pack = 4)]
public struct Key { public Guid Format; public int Id; }
[StructLayout(LayoutKind.Explicit, Size = 24)]
public struct Variant { [FieldOffset(0)] public short Type; [FieldOffset(8)] public IntPtr Text; }
[ComImport, Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IPropertyStore {
    void GetCount(out int count);
    void GetAt(int at, out Key key);
    void GetValue(ref Key key, out Variant value);
    void SetValue(ref Key key, ref Variant value);
    void Commit();
}
public static class Shortcut {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHGetPropertyStoreFromParsingName(
        string path, IntPtr context, int flags, ref Guid which, out IPropertyStore store);
    public static void Name(string path, string application) {
        Guid which = typeof(IPropertyStore).GUID;
        IPropertyStore store;
        SHGetPropertyStoreFromParsingName(path, IntPtr.Zero, 2, ref which, out store);
        Key key = new Key { Format = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Id = 5 };
        Variant value = new Variant { Type = 31, Text = Marshal.StringToCoTaskMemUni(application) };
        try { store.SetValue(ref key, ref value); store.Commit(); }
        finally { Marshal.FreeCoTaskMem(value.Text); Marshal.ReleaseComObject(store); }
    }
}
'@
[Shortcut]::Name($env:KYUBI_LINK, 'Kyubi')
"""


def menu_entry(where: Path) -> None:
    program = where / PROGRAMS[0]
    if WINDOWS:
        link = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Kyubi.lnk"
        script = (
            "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:KYUBI_LINK);"
            "$s.TargetPath = $env:KYUBI_PROGRAM; $s.WorkingDirectory = $env:USERPROFILE;"
            "$s.Description = 'Kyubi, a Matrix client'; $s.Save()\n" + NAME_SHORTCUT
        )
        # Not through standard input: PowerShell reads that line by line, and
        # leaves out what follows a text of several lines without an error.
        whole = base64.b64encode(f"$ErrorActionPreference = 'Stop'\n{script}".encode("utf-16-le"))
        subprocess.run(
            ["powershell", "-NoProfile", "-NonInteractive", "-EncodedCommand", whole.decode()], check=True,
            env={**os.environ, "KYUBI_LINK": str(link), "KYUBI_PROGRAM": str(program)},
        )
        return
    link = Path.home() / ".local/bin/kyubi"
    link.parent.mkdir(parents=True, exist_ok=True)
    if link.is_symlink() or not link.exists():
        link.unlink(missing_ok=True)
        link.symlink_to(program)
    else:
        say(f"{link} is not a link, so it was left alone")
    # The entry and icons of the package (packaging/linux/AppRun writes the
    # same ones); a path in Exec is escaped once as an argument and once as
    # a value.
    entry = where.parent / "applications/kyubi.desktop"
    entry.parent.mkdir(parents=True, exist_ok=True)
    value = str(program).replace("\\", "\\\\")
    argument = re.sub(r'([\\"`$])', r"\\\1", str(program)).replace("%", "%%").replace("\\", "\\\\")
    lines = (PACKAGING / "kyubi.desktop").read_text(encoding="utf-8").splitlines()
    entry.write_text(
        "".join(f"{desktop_line(line, argument, value)}\n" for line in lines if not line.startswith("#")),
        encoding="utf-8",
    )
    for icon in sorted((PACKAGING / "icons").glob("*.png")):
        to = where.parent / f"icons/hicolor/{icon.stem}x{icon.stem}/apps/kyubi.png"
        to.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(icon, to)


def install(source: Path, where: Path, commit: str) -> None:
    was_running = running(where / PROGRAMS[0])
    where.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=where, prefix="new-") as tmp:
        # A copy on the same volume first, so the swap is renames alone.
        for path in files_of(source):
            shutil.copy2(path, tmp)
        if not WINDOWS:
            for name in PROGRAMS:
                (Path(tmp) / name).chmod(0o755)
        put(Path(tmp), where)
    menu_entry(where)
    say(f"installed {commit[:9]} in {where}")
    if was_running:
        say("kyubi is running the version before; close it and start it again")


def main() -> int:
    ap = argparse.ArgumentParser(prog="just app-install", description=(__doc__ or "").splitlines()[0])
    which = ap.add_mutually_exclusive_group()
    which.add_argument("--wait", action="store_true", help="wait for the build of origin/master")
    which.add_argument("--rollback", action="store_true", help="return to the version before")
    which.add_argument("--from", dest="source", type=Path, metavar="DIR", help="install the files in DIR")
    ap.add_argument("--to", type=Path, metavar="DIR", help=argparse.SUPPRESS)  # for tests
    args = ap.parse_args()
    if sys.platform not in ("win32", "linux"):
        die("CI builds the app for Windows and Linux; build it with `cargo build --release -p kyubi`")
    where = args.to or install_dir()

    if args.rollback:
        previous = where / "previous"
        commit = installed_commit(previous)
        if commit is None:
            die("no version before this one is kept")
        with tempfile.TemporaryDirectory() as tmp:
            for path in files_of(previous):
                shutil.copy2(path, tmp)
            install(Path(tmp), where, check(Path(tmp)))
        return 0
    if args.source is not None:
        install(args.source, where, check(args.source))
        return 0

    env = origin_repo.environment()
    wanted = fetch_master()
    run, commit = find_run(env, wanted, args.wait)
    current = installed_commit(where)
    if current is not None and contains(current, commit):
        say(f"{current[:9]} is installed, which is as new as the newest build")
        return 0
    with tempfile.TemporaryDirectory() as tmp:
        done = subprocess.run(
            ["gh", "run", "download", str(run), "--name", f"app-{OS_NAME}-{commit}", "--dir", tmp],
            cwd=ROOT, capture_output=True, text=True, encoding="utf-8", env=env,
        )
        if done.returncode != 0:
            die(f"could not download the build of {commit[:9]}: {done.stderr.strip()}")
        if check(Path(tmp)) != commit:
            die("the build was made from another commit than its name says")
        install(Path(tmp), where, commit)
    return 0


if __name__ == "__main__":
    sys.exit(main())
