# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Prove that a release build of kyubi lacks the automation endpoint
(`just release-check`; docs/testing-and-automation.md, Gating: dev builds
only, and the CI matrix row for the release artifact).

Release artifacts are built with `cargo build --release -p kyubi`. This
script checks such a build in two ways, and runs each check against an
automation build as a positive control, so a broken check cannot pass
vacuously (the same rule as the lint canary):

1. The dependency graph. `cargo tree -p kyubi -e normal` with each
   package's enabled features (`--format '{p}|{f}'`) must name none of the
   dev crates (kyubi-automation, kyubi-automation-proto, kyubi-ctl,
   kyubi-e2e, kyubi-e2e-peer) nor wiremock, kyubi must have none of its
   dev features (`automation`, `automation-tcp`), and no package may have
   a `test-support` or `testing` feature enabled (gpui-pre's,
   gpui-pre-platform's and matrix-sdk's among them). `cargo tree` exits the
   same way for an absent package as for any other error, so the check
   parses the output rather than trusting the exit code. Controls: the
   same matcher must find kyubi-automation, kyubi-automation-proto, kyubi's
   `automation` feature and gpui-pre-platform's `test-support` in
   `-p kyubi --features automation`, and kyubi-ctl, kyubi-e2e,
   kyubi-e2e-peer, wiremock and matrix-sdk's `testing` in the dev crates'
   own graph.
2. The binary. The built `kyubi` must not contain the endpoint's sentinel,
   which an automation build's `hello` carries in its build ID (so code
   that always runs reaches it). Control: the automation build copied to
   `<target>/kyubi-ctl/bin/dev/` must contain it; `just automation-build`
   makes it when it is missing.

Every line it prints starts with PASS, FAIL or a step name; it exits 0 only
when every check and every control passed. `--no-build` checks the release
binary already in `<target>/release/`.

Standard library only; run as `uv run --no-project python scripts/release-check.py`.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# The sentinel, as kyubi-automation-proto defines it (SENTINEL in
# crates/kyubi-automation-proto/src/lib.rs). The script reads it from the
# source, so the two cannot drift apart.
PROTO = ROOT / "crates" / "kyubi-automation-proto" / "src" / "lib.rs"

DEV_CRATES = (
    "kyubi-automation",
    "kyubi-automation-proto",
    "kyubi-ctl",
    "kyubi-e2e",
    "kyubi-e2e-peer",
    "wiremock",
)
DEV_FEATURES_OF_KYUBI = ("automation", "automation-tcp")
DEV_FEATURE_NAMES = ("test-support", "testing")

EXE = ".exe" if os.name == "nt" else ""


def sentinel() -> bytes:
    for line in PROTO.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line.startswith("pub const SENTINEL: &str = "):
            return line.split('"')[1].encode("ascii")
    sys.exit(f"FAIL no SENTINEL constant in {PROTO.relative_to(ROOT)}")


def target_dir() -> Path:
    env = os.environ.get("CARGO_TARGET_DIR")
    return Path(env) if env else ROOT / "target"


def tree(packages: list[str], edges: str, features: list[str]) -> dict[str, set[str]]:
    """Each package in the graph with the union of its enabled features."""
    cmd = ["cargo", "tree", "--locked", "-e", edges, "--prefix", "none"]
    cmd += ["--format", "{p}|{f}"]
    for p in packages:
        cmd += ["-p", p]
    for f in features:
        cmd += ["--features", f]
    out = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, check=False)
    if out.returncode != 0:
        sys.exit(f"FAIL `{' '.join(cmd)}` exited {out.returncode}:\n{out.stderr}")
    graph: dict[str, set[str]] = {}
    for line in out.stdout.splitlines():
        if "|" not in line:
            continue
        package, _, feats = line.partition("|")
        feats = feats.removesuffix(" (*)").strip()
        name = package.split(" ", 1)[0]
        graph.setdefault(name, set()).update(f for f in feats.split(",") if f)
    if "kyubi" not in graph and "kyubi" in packages:
        sys.exit(f"FAIL `{' '.join(cmd)}` printed no kyubi node; the output format changed")
    return graph


def dev_findings(graph: dict[str, set[str]]) -> list[str]:
    """Everything in `graph` that a release build must not have."""
    found = [f"crate {c}" for c in DEV_CRATES if c in graph]
    found += [
        f"kyubi feature {f}" for f in DEV_FEATURES_OF_KYUBI if f in graph.get("kyubi", set())
    ]
    for name, feats in sorted(graph.items()):
        found += [f"{name} feature {f}" for f in DEV_FEATURE_NAMES if f in feats]
    return found


def check(ok: bool, what: str, failures: list[str]) -> None:
    print(("PASS " if ok else "FAIL ") + what, flush=True)
    if not ok:
        failures.append(what)


def contains(path: Path, needle: bytes) -> bool:
    """Whether the file holds `needle`, read in overlapping chunks."""
    overlap = len(needle) - 1
    tail = b""
    with path.open("rb") as f:
        while chunk := f.read(1 << 22):
            if needle in tail + chunk:
                return True
            tail = chunk[-overlap:] if overlap else b""
    return False


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--no-build",
        action="store_true",
        help="check the release binary already built instead of building it",
    )
    args = parser.parse_args()
    failures: list[str] = []
    needle = sentinel()

    print("graph: cargo tree -p kyubi (the release feature set)", flush=True)
    release = dev_findings(tree(["kyubi"], "normal", []))
    check(not release, "release graph has no dev crate or dev feature", failures)
    for item in release:
        print(f"  found {item}")

    print("graph: positive controls", flush=True)
    auto = dev_findings(tree(["kyubi"], "normal", ["automation"]))
    for want in (
        "crate kyubi-automation",
        "crate kyubi-automation-proto",
        "kyubi feature automation",
        "gpui-pre-platform feature test-support",
    ):
        check(want in auto, f"control: automation graph has {want}", failures)
    dev = dev_findings(tree(["kyubi-ctl", "kyubi-e2e"], "normal,dev", []))
    for want in (
        "crate kyubi-ctl",
        "crate kyubi-e2e",
        "crate kyubi-e2e-peer",
        "crate wiremock",
        "matrix-sdk feature testing",
    ):
        check(want in dev, f"control: dev crates' graph has {want}", failures)

    target = target_dir()
    binary = target / "release" / f"kyubi{EXE}"
    if not args.no_build:
        print("build: cargo build --release -p kyubi", flush=True)
        built = subprocess.run(
            ["cargo", "build", "--release", "-p", "kyubi", "--locked"], cwd=ROOT, check=False
        )
        if built.returncode != 0:
            print(f"FAIL the release build exited {built.returncode}")
            return 1
    if not binary.is_file():
        print(f"FAIL no release binary at {binary}; build it or drop --no-build")
        return 1
    check(not contains(binary, needle), "release binary lacks the sentinel", failures)

    control = target / "kyubi-ctl" / "bin" / "dev" / f"kyubi{EXE}"
    if not control.is_file():
        print("build: just automation-build (the control binary)", flush=True)
        built = subprocess.run(
            ["sh", str(ROOT / "e2e" / "harness" / "automation-build.sh"), "dev"],
            cwd=ROOT,
            check=False,
        )
        if built.returncode != 0 or not control.is_file():
            print("FAIL could not build the automation control binary")
            return 1
    check(contains(control, needle), "control: automation binary has the sentinel", failures)

    if failures:
        print(f"FAILED release-check: {len(failures)} check(s) failed")
        return 1
    print("RAN release-check: the release build lacks the automation endpoint")
    return 0


if __name__ == "__main__":
    sys.exit(main())
