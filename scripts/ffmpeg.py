# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the FFmpeg that `kyubi-player` holds (D851).

    python3 scripts/ffmpeg.py DIR
    python3 scripts/ffmpeg.py --recipe

Builds FFmpeg's libraries with dav1d (AV1) and zlib from source into DIR,
static, for this system, and does nothing if DIR holds them already. Then
`KYUBI_FFMPEG=DIR` in the environment of a build of `kyubi-player` links them
in; without it that program plays nothing. `--recipe` prints a hash of all
that decides what is built, which CI's cache is named by.

What is built can only read: it has no network, no protocol, no device, no
filter, no encoder, no muxer and nothing that uses a graphics card's
decoder. It takes nothing from the system: what a library is looked for with
is answered here.

Needs a C compiler, make, nasm, meson and ninja. On Windows it runs in a shell
of MSYS2 with the compiler's environment (vcvars64.bat) and without MSYS2's own
`link` (docs/testing-and-automation.md, The player's FFmpeg). There it is built
for the C runtime that a package links in (D801); a development build takes the
system's instead, which `crates/kyubi-player/build.rs` sees to. Standard library
only.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tarfile
import urllib.request
from pathlib import Path

WINDOWS = os.name == "nt" or sys.platform in {"cygwin", "msys"}
MACOS = sys.platform == "darwin"

# Each with the SHA-256 of its archive. FFmpeg's and zlib's were checked
# against the projects' own signatures or sites on 2026-12-25, dav1d's against
# the sum beside it. Licences: LGPL 2.1 or later as configured here, BSD
# 2-clause, zlib. A new version is one commit with docs/dependencies.md.
SOURCES = {
    "ffmpeg-9.1": (
        "https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz",
        "1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433",
    ),
    "dav1d-1.5.5": (
        "https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz",
        "ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e",
    ),
    "zlib-1.4": (
        "https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.xz",
        "4f11c512053d7bab8d9e9b89bde3575add3e4c50a383b42ef6cb837035fc5a7c",
    ),
}

# Formats that name other files or addresses, or that make a picture out of a
# text. Without protocols they could open nothing, but their code would still
# read the file.
NO_DEMUXERS = (
    "concat dash ffmetadata hls image2 imf rtsp sap sdp tedcaptions vobsub webm_dash_manifest"
).split()

CONFIGURE = [
    "--enable-static",
    "--disable-shared",
    "--enable-pic",
    "--disable-debug",
    "--disable-programs",
    "--disable-doc",
    "--disable-autodetect",
    "--disable-network",
    "--disable-protocols",
    "--disable-avdevice",
    "--disable-avfilter",
    "--disable-encoders",
    "--disable-muxers",
    "--disable-hwaccels",
    "--disable-iconv",
    "--enable-libdav1d",
    "--enable-zlib",
    *(f"--disable-demuxer={name}" for name in NO_DEMUXERS),
]
LIBRARIES = "libavformat libavcodec libswscale libswresample libavutil".split()
HARDENED = "-fstack-protector-strong -D_FORTIFY_SOURCE=2"
DAV1D = ["--buildtype=release", "--default-library=static", "-Denable_tools=false", "-Denable_tests=false"]
ZLIB = "adler32 crc32 deflate infback inffast inflate inftrees trees zutil compress uncompr".split()

# What FFmpeg's configure asks for a library's flags. It knows dav1d alone, so
# no library of the system is ever found.
PKG_CONFIG = """#!/bin/sh
[ "$1" = --version ] && echo 1 && exit
for a in "$@"; do case "$a" in *dav1d*) known=1;; esac; done
[ -n "$known" ] || exit 1
case " $* " in
  *" --cflags "*) echo "{include}";;
  *" --libs "*) echo "{libs}";;
  *" --modversion "*) echo {version};;
esac
"""


def recipe() -> str:
    """A hash of this file: whatever is changed here is built anew."""
    return hashlib.sha256(Path(__file__).read_bytes()).hexdigest()[:16]


def is_built(to: Path) -> bool:
    """Whether `to` holds what this file builds now."""
    stamp = to / "recipe"
    return stamp.exists() and stamp.read_text().strip() == recipe()


def run(command: list[str], cwd: Path, log: Path, env: dict[str, str] | None = None) -> None:
    print(f"ffmpeg: {' '.join(command)[:150]}", flush=True)
    with log.open("ab") as out:
        done = subprocess.run(command, cwd=cwd, stdout=out, stderr=out, env=env, check=False)
    if done.returncode:
        print("\n".join(log.read_text(errors="replace").splitlines()[-40:]))
        sys.exit(f"ffmpeg: {command[0]} failed ({done.returncode}); the whole log is {log}")


def unpacked(name: str, into: Path) -> Path:
    """The source of `name`, from an archive with the hash above."""
    address, wanted = SOURCES[name]
    archive = into / address.rsplit("/", 1)[1]
    if not archive.exists():
        print(f"ffmpeg: {address}", flush=True)
        with urllib.request.urlopen(address, timeout=120) as answer:  # noqa: S310
            archive.write_bytes(answer.read())
    found = hashlib.sha256(archive.read_bytes()).hexdigest()
    if found != wanted:
        archive.unlink()
        sys.exit(f"ffmpeg: {address} has the SHA-256 {found}, not {wanted}")
    source = into / name
    shutil.rmtree(source, ignore_errors=True)
    with tarfile.open(archive) as tar:
        # Debian 12's Python has no filters yet; the hash says what it is.
        safely = {"filter": "data"} if hasattr(tarfile, "data_filter") else {}
        tar.extractall(into, **safely)
    return source


def zlib(source: Path, to: Path, log: Path) -> None:
    files = [f"{name}.c" for name in ZLIB]
    # Every name it exports gets a "z_" in front, by the line that its own
    # `configure --zprefix` changes: Kyubi has a second zlib, in Rust, which
    # reads fonts and exports the plain names, and a program that takes
    # something of both doesn't link (B1129).
    names = source / "zconf.h"
    plain = names.read_text(encoding="utf-8")
    ours = plain.replace("#ifdef Z_PREFIX ", "#if 1 /* was Z_PREFIX */ ", 1)
    if ours == plain:
        sys.exit("ffmpeg: zconf.h has no Z_PREFIX to set")
    names.write_text(ours, encoding="utf-8", newline="\n")
    if WINDOWS:
        run(["cl", "-nologo", "-c", "-O2", "-MT", "-GS", *files], source, log)
        objects = [f"{name}.obj" for name in ZLIB]
        run(["lib", "-nologo", "-out:zlib.lib", *objects], source, log)
        shutil.copy2(source / "zlib.lib", to / "lib" / "zlib.lib")
    else:
        cc = os.environ.get("CC", "cc")
        run([cc, "-c", "-O2", "-fPIC", *HARDENED.split(), *files], source, log)
        run(["ar", "rcs", "libz.a", *(f"{name}.o" for name in ZLIB)], source, log)
        shutil.copy2(source / "libz.a", to / "lib" / "libz.a")
    for header in ("zlib.h", "zconf.h"):
        shutil.copy2(source / header, to / "include" / header)


def dav1d(source: Path, to: Path, log: Path) -> None:
    extra = ["-Db_vscrt=mt"] if WINDOWS else [f"-Dc_args={HARDENED}"]
    build = source / "build"
    run(
        ["meson", "setup", *DAV1D, *extra, f"--prefix={to.as_posix()}", "--libdir=lib", "build"],
        source,
        log,
    )
    run(["ninja", "-C", str(build), "install"], source, log)


def ffmpeg(source: Path, to: Path, log: Path) -> None:
    include, lib = (to / "include").as_posix(), (to / "lib").as_posix()
    answers = source / "kyubi-pkg-config"
    env = dict(os.environ)
    if WINDOWS:
        # The compiler names the sources by their whole path in FFmpeg's
        # assertions. This cuts the directory, as scripts/release_build.py does
        # for Rust's C code (D801).
        env["CL"] = f"-d1trimfile:{source.parent}\\"
        own = ["--toolchain=msvc", f"--extra-cflags=-MT -GS -I{include}", f"--extra-ldflags=-libpath:{lib}"]
        libs = f"{lib}/libdav1d.a"
    else:
        own = [f"--extra-cflags={HARDENED} -I{include}", f"--extra-ldflags=-L{lib}"]
        libs = f"-L{lib} -ldav1d"
    answers.write_text(
        PKG_CONFIG.format(include=f"-I{include}", libs=libs, version="1.5.5"), newline="\n"
    )
    answers.chmod(0o755)
    configure = ["sh", "./configure", f"--prefix={to.as_posix()}", f"--pkg-config={answers.as_posix()}"]
    run([*configure, *CONFIGURE, *own], source, log, env)
    run(["make", f"-j{os.cpu_count() or 2}"], source, log, env)
    # `make install` names every header in one command, which is longer than
    # Windows lets a command be.
    for name in LIBRARIES:
        shutil.copy2(source / name / (f"{name[3:]}.lib" if WINDOWS else f"{name}.a"), to / "lib")
        (to / "include" / name).mkdir()
        for header in (source / name).glob("*.h"):
            shutil.copy2(header, to / "include" / name)


def main() -> int:
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    ap.add_argument("to", type=Path, nargs="?", metavar="DIR")
    ap.add_argument("--recipe", action="store_true")
    args = ap.parse_args()
    if args.recipe:
        print(recipe())
        return 0
    if args.to is None:
        ap.error("where to?")
    to = args.to.resolve()
    if is_built(to):
        print(f"ffmpeg: {to} is up to date")
        return 0
    missing = [tool for tool in ("make", "nasm", "meson", "ninja") if shutil.which(tool) is None]
    if missing:
        sys.exit(f"ffmpeg: not installed: {', '.join(missing)}")
    shutil.rmtree(to, ignore_errors=True)
    work = to / "work"
    for directory in (work, to / "include", to / "lib", to / "licences"):
        directory.mkdir(parents=True)
    log = work / "log"
    for name, build in (("zlib-1.4", zlib), ("dav1d-1.5.5", dav1d), ("ffmpeg-9.1", ffmpeg)):
        source = unpacked(name, work)
        build(source, to, log)
        for text in ("LICENSE", "COPYING", "COPYING.LGPLv2.1", "LICENSE.md"):
            if (source / text).exists():
                shutil.copy2(source / text, to / "licences" / f"{name}-{text}")
    shutil.rmtree(work)
    (to / "recipe").write_text(f"{recipe()}\n")
    print(f"ffmpeg: built into {to}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
