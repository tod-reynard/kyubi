# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Refuse a Windows program that needs a DLL a clean Windows may lack (D801).

    windows_needs.py [PROGRAM...]

A new call into Windows can bring a new DLL. ci-windows.yml runs this
without a name, on the debug builds of all programs, every few hours, so that
a change that brings a DLL is found the same day and lists it here; package.py
runs it on the release builds it packs. A debug build may ask for the C runtime, which a release
build holds in itself. Needs objdump.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))

import release_build  # noqa: E402

# Parts of every Windows 10 since version 1903. The first ones are those seen
# in kyubi's programs by 2026-12-26, the others may come next. Before adding
# one, read in Microsoft's page of the function which Windows has it first.
# vcruntime140.dll is none, and a program that needs it does not start on a
# clean machine. The Media Foundation (mf*.dll) is none either: the N editions
# of Windows lack it.
OF_WINDOWS = {
    f"{name}.dll"
    for name in (
        "advapi32 api-ms-win-shcore-scaling-l1-1-1 bcrypt bcryptprimitives combase comctl32 crypt32 "
        "d3d11 dcomp dwmapi dwrite dxgi gdi32 gdiplus icuuc imm32 iphlpapi kernel32 mmdevapi ntdll ole32 oleaut32 "
        "pdh powrprof psapi shell32 shlwapi uiautomationcore user32 userenv wer winmm ws2_32 wtsapi32 "
        "cfgmgr32 comdlg32 credui cryptui d2d1 dbghelp dnsapi mpr msimg32 ncrypt netapi32 opengl32 propsys "
        "rpcrt4 secur32 setupapi shcore urlmon uxtheme version windowscodecs winhttp wininet wintrust"
    ).split()
}
# Where a build is not `crt-static`: that of C, and that of C++, which the font
# sanitizer is written in. A release build has both linked in.
C_RUNTIME = ("api-ms-win-crt-", "vcruntime140", "msvcp140")


def strange(program: Path, debug: bool = False) -> set[str]:
    """The DLLs `program` needs that a clean Windows may lack."""
    done = subprocess.run(["objdump", "-p", str(program)], capture_output=True, text=True, check=True)
    needs = {line.split()[-1].lower() for line in done.stdout.splitlines() if "DLL Name:" in line}
    if not needs:
        raise ValueError(f"found no DLL that {program.name} needs, which cannot be")
    fine = ("api-ms-win-core-", *(C_RUNTIME if debug else ()))
    return {name for name in needs - OF_WINDOWS if not name.startswith(fine)}


def main() -> int:
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    ap.add_argument("programs", nargs="*", type=Path, help="release builds; without any, all debug builds")
    named = ap.parse_args().programs
    programs = named or [at / "target" / "debug" / f"{name}.exe" for name, at in release_build.PROGRAMS.items()]
    failed = False
    for program in programs:
        if found := strange(program, debug=not named):
            failed = True
            print(f"{program.name} needs what a clean Windows may lack: {', '.join(sorted(found))}")
            print("If every Windows 10 has it, add it to OF_WINDOWS in scripts/windows_needs.py.")
        else:
            print(f"{program.name} needs only what every Windows 10 has")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
