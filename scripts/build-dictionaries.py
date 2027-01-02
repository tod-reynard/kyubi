#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2027 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# /// script
# requires-python = ">=3.11"
# dependencies = ["brotli==1.2.0"]
# ///
"""Pack the spelling dictionaries that ship with kyubi (D1383).

Downloads the Hunspell dictionaries in DICTIONARIES from one commit of
LibreOffice's collection and writes crates/kyubi-spelling/assets/:

- <tag>.aff.br and <tag>.dic.br: the two files, in UTF-8 and with Unix line
  ends, and else as they came.
- sources.toml: the commit, and for each dictionary its two addresses, their
  checksums as downloaded, and its licence.

The words of every language change slowly; a new COMMIT is a change like a
dependency's. Look at each licence again (the README or LICENSE beside the
files), then run the tests of kyubi-spelling, which load every dictionary.

Usage: uv run scripts/build-dictionaries.py [<folder with a checkout>]
"""

import concurrent.futures
import hashlib
import pathlib
import re
import sys
import urllib.request

import brotli

COMMIT = "79195b017e6d70151337856c59e7d13d311d6630"
DAY = "2026-11-24"
SOURCE = f"https://raw.githubusercontent.com/LibreOffice/dictionaries/{COMMIT}"
TARGET = pathlib.Path(__file__).parent.parent / "crates/kyubi-spelling/assets"

# In the order in which a language without a country finds its dictionary
# (SP-8), so the first of each language is the one of most people.
DICTIONARIES = [
    ("en-US", "en/en_US", "LicenseRef-SCOWL"),
    ("en-GB", "en/en_GB", "LGPL-2.1-or-later"),
    ("en-AU", "en/en_AU", "LicenseRef-SCOWL"),
    ("en-CA", "en/en_CA", "LicenseRef-SCOWL"),
    ("de-DE", "de/de_DE_frami", "GPL-3.0-only"),
    ("de-AT", "de/de_AT_frami", "GPL-3.0-only"),
    ("de-CH", "de/de_CH_frami", "GPL-3.0-only"),
    ("fr-FR", "fr_FR/dictionaries/fr", "MPL-2.0"),
    ("es-ES", "es/es_ES", "GPL-3.0-or-later"),
    ("pt-BR", "pt_BR/pt_BR", "LGPL-3.0-only"),
    ("pt-PT", "pt_PT/pt_PT", "LGPL-2.1-only"),
    ("it-IT", "it_IT/it_IT", "GPL-3.0-only"),
    ("nl-NL", "nl_NL/nl_NL", "BSD-3-Clause"),
    ("pl-PL", "pl_PL/pl_PL", "Apache-2.0"),
    ("ru-RU", "ru_RU/ru_RU", "LicenseRef-Lebedev"),
    ("sv-SE", "sv_SE/dictionaries/sv_SE", "LGPL-3.0-only"),
]


def read(name: str, folder: pathlib.Path | None) -> bytes:
    if folder is not None:
        return (folder / name).read_bytes()
    with urllib.request.urlopen(f"{SOURCE}/{name}", timeout=120) as answer:
        return answer.read()


def encoding(affixes: bytes) -> str:
    """What the SET line of a dictionary says that both files are in."""
    # A file may start with the mark that says it is in UTF-8.
    found = re.search(rb"^(?:\xef\xbb\xbf)?SET\s+(\S+)", affixes, re.MULTILINE)
    if found is None:
        sys.exit("a dictionary without a SET line")
    return found[1].decode("ascii").replace("ISO8859", "ISO-8859")


def packed(content: bytes, was: str) -> bytes:
    text = content.decode("utf-8-sig" if was == "UTF-8" else was)
    text = re.sub(r"^SET\s+\S+", "SET UTF-8", text, count=1, flags=re.MULTILINE)
    lines = "\n".join(line.rstrip("\r") for line in text.split("\n"))
    return brotli.compress(lines.encode("utf-8"), quality=11, lgwin=24)


def pack(job: tuple[str, str, pathlib.Path | None]) -> tuple[list[str], int]:
    """Writes one dictionary's two files, and gives its lines of sources.toml
    and its size."""
    tag, name, folder = job
    affixes, words = read(f"{name}.aff", folder), read(f"{name}.dic", folder)
    was = encoding(affixes)
    lines, total = [], 0
    for kind, content in (("aff", affixes), ("dic", words)):
        small = packed(content, was)
        (TARGET / f"{tag}.{kind}.br").write_bytes(small)
        total += len(small)
        lines.append(f'{kind} = "{SOURCE}/{name}.{kind}"')
        lines.append(f'{kind}_sha256 = "{hashlib.sha256(content).hexdigest()}"')
    print(f"{tag}: {len(affixes) + len(words):,} bytes, in {was}, {total:,} packed")
    return lines, total


def build(folder: pathlib.Path | None) -> None:
    TARGET.mkdir(parents=True, exist_ok=True)
    toml = [
        "# Written by scripts/build-dictionaries.py (D1383).",
        f'commit = "{COMMIT}"',
        f'day = "{DAY}"',
    ]
    jobs = [(tag, name, folder) for tag, name, _ in DICTIONARIES]
    with concurrent.futures.ProcessPoolExecutor() as pool:
        done = list(pool.map(pack, jobs))
    for (tag, _, licence), (lines, _) in zip(DICTIONARIES, done, strict=True):
        toml += ["", "[[dictionary]]", f'tag = "{tag}"', f'licence = "{licence}"', *lines]
    (TARGET / "sources.toml").write_text("\n".join(toml) + "\n", encoding="utf-8", newline="\n")
    print(f"{sum(size for _, size in done):,} bytes in all")


if __name__ == "__main__":
    build(pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else None)
