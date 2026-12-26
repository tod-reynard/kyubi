# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Refuse a Windows program that needs a DLL a clean Windows may lack (D801).

    windows_needs.py [--debug] PROGRAM...

A new call into Windows can bring a new DLL. ci.yml runs this on the debug
build of each landing, so that the change that brings one lists it here;
package.py runs it on the programs it packs. `--debug` lets pass the C
runtime, which only a release build holds in itself. Needs objdump.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

# Parts of every Windows 10 since version 1903, seen in the programs built on
# 2026-12-23 and 2026-12-26, gdiplus in a debug build alone. Before adding
# one, read in Microsoft's page of the function which Windows has it first.
# vcruntime140.dll is none, and a program that needs it does not start on a
# clean machine.
OF_WINDOWS = {
    f"{name}.dll"
    for name in (
        "advapi32 api-ms-win-shcore-scaling-l1-1-1 bcrypt bcryptprimitives combase comctl32 crypt32 "
        "d3d11 dcomp dwmapi dwrite dxgi gdi32 gdiplus icuuc imm32 iphlpapi kernel32 ntdll ole32 oleaut32 pdh "
        "powrprof psapi shell32 uiautomationcore user32 userenv wer winmm ws2_32 wtsapi32"
    ).split()
}
C_RUNTIME = ("api-ms-win-crt-", "vcruntime140")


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
    ap.add_argument("--debug", action="store_true", help="a debug build, with the C runtime outside")
    ap.add_argument("programs", nargs="+", type=Path)
    args = ap.parse_args()
    failed = False
    for program in args.programs:
        if found := strange(program, args.debug):
            failed = True
            print(f"{program.name} needs what a clean Windows may lack: {', '.join(sorted(found))}")
            print("If every Windows 10 has it, add it to OF_WINDOWS in scripts/windows_needs.py.")
        else:
            print(f"{program.name} needs only what every Windows 10 has")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
