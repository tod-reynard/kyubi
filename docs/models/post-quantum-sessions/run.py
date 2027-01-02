# SPDX-FileCopyrightText: 2027 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Run every scenario of the model, and the protocol with parts taken out.

    python docs/models/post-quantum-sessions/run.py [path of proverif]

Each scenario names the results it has to have, in the order of its queries.
Each cut removes one part of the transcript, and a named query has to fail
then: a model that stays content without the part wouldn't show that it is
needed. About two minutes with four cores.
"""

import concurrent.futures
import pathlib
import re
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
PROVERIF = sys.argv[1] if len(sys.argv) > 1 else "proverif"

# What is cut out of the two transcripts: the offerer's text and the
# answerer's, each with what stays.
CUTS = {
    "the devices' names": (
        "02-no-break",
        [("(V1, a, b, exp(g, xa)", "(V1, exp(g, xa)"), ("(V1, a, b, pa", "(V1, pa")],
    ),
    "the encapsulation key and the ciphertext": (
        "09-shared-curve-broken-already",
        [
            ("pb, attempt, kpub(d), na, has, ct,", "pb, attempt, na, has,"),
            ("xb), attempt, ek, na, theirs, ct,", "xb), attempt, na, theirs,"),
        ],
    ),
    "the ratchet key": (
        "09-shared-curve-broken-already",
        [
            ("has, ct, nb, r, theirs)) in", "has, ct, nb, theirs)) in"),
            ("theirs, ct, nb, r, has)) in", "theirs, ct, nb, has)) in"),
        ],
    ),
}


def results(scenario, protocol):
    """The result of each query of a scenario, in order."""
    curve = re.search(r"\(\* curve: (\w+) \*\)", scenario.read_text()).group(1)
    run = subprocess.run(
        [
            PROVERIF,
            "-lib", str(HERE / f"curve-{curve}.pvl"),
            "-lib", str(protocol),
            str(scenario),
        ],
        capture_output=True, text=True, timeout=600, check=False,
    )
    if run.returncode != 0:
        raise SystemExit(f"{scenario.name}: {run.stdout[-2000:]}{run.stderr}")
    return re.findall(r"^RESULT (?!\(even).* (?:is (true|false)|(cannot) be proved)\.",
                      run.stdout, re.MULTILINE)


def scenario_ok(path):
    want = re.search(r"\(\* expect: (.*) \*\)", path.read_text()).group(1).split()
    got = [a or b for a, b in results(path, HERE / "upgrade.pvl")]
    return path.stem, got == want, " ".join(got)


def cut_ok(item, folder):
    name, (scenario, changes) = item
    text = re.sub(r"\s+", " ", re.sub(r"\(\*.*?\*\)", "",
                  (HERE / "upgrade.pvl").read_text(), flags=re.DOTALL))
    for old, new in changes:
        if text.count(old) != 1:
            raise SystemExit(f"cut of {name}: {old!r} is there {text.count(old)} times")
        text = text.replace(old, new)
    protocol = folder / (re.sub(r"\W+", "-", name) + ".pvl")
    protocol.write_text(text)
    got = [a or b for a, b in results(HERE / f"{scenario}.pv", protocol)]
    return f"without {name}", "false" in got[2:], " ".join(got)


def main():
    with tempfile.TemporaryDirectory() as folder, \
            concurrent.futures.ThreadPoolExecutor(4) as pool:
        jobs = [pool.submit(scenario_ok, p) for p in sorted(HERE.glob("*.pv"))]
        jobs += [pool.submit(cut_ok, c, pathlib.Path(folder)) for c in CUTS.items()]
        rows = [job.result() for job in jobs]
    for name, ok, got in rows:
        print(f"{'ok  ' if ok else 'FAIL'} {name}: {got}")
    return 0 if all(ok for _, ok, _ in rows) else 1


if __name__ == "__main__":
    sys.exit(main())
