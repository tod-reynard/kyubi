#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# /// script
# requires-python = ">=3.11"
# dependencies = ["brotli==1.2.0"]
# ///
"""Build the tables of countries and networks that ship with kyubi (D980).

Downloads the published databases, checks them against the checksums their
project publishes, and writes crates/kyubi-matrix/assets/networks/:

- country-v4.br, country-v6.br, network-v4.br, network-v6.br: the ranges in
  the format of `kyubi_core::address_facts` (component 167). A record is three
  LEB128 numbers: the addresses skipped since the last range, the range's
  length less one, and its value. IPv6 counts in networks of 64 bits. A
  country's value is its two letters read as a number of base 26.
- names.br: a line for each network, "<its number less the last one> <name>".
- vpn.txt, hosting.txt: numbers of networks, one a line.
- sources.toml: where each came from, with its checksum, and the day.

Usage: uv run scripts/build-network-tables.py [<folder with downloads>]
A folder that holds the files already is used as it is, and still checked.
"""

import csv
import datetime
import hashlib
import ipaddress
import pathlib
import re
import sys
import tempfile
import unicodedata
import urllib.request

import brotli

RELEASES = "https://github.com/sapics/ip-location-db/releases/download"
LISTS = "https://raw.githubusercontent.com/X4BNet/lists_vpn/main/input"
TARGET = pathlib.Path(__file__).parent.parent / "crates/kyubi-matrix/assets/networks"
# A name is one line of a table on the dashboard.
LONGEST_NAME = 80


def fetch(url: str, into: pathlib.Path) -> bytes:
    if not into.exists():
        with urllib.request.urlopen(url, timeout=120) as answer:
            into.write_bytes(answer.read())
    return into.read_bytes()


def database(name: str, folder: pathlib.Path) -> tuple[pathlib.Path, str]:
    """A published database, checked against its published checksum."""
    path = folder / f"{name}.csv"
    found = hashlib.sha256(fetch(f"{RELEASES}/latest/{name}.csv", path)).hexdigest()
    told = fetch(f"{RELEASES}/checksum/{name}.csv.sha256", folder / f"{name}.sha256")
    if told.split()[0].decode() != found:
        sys.exit(f"{name}.csv does not match its published checksum; delete it and try again")
    return path, found


def number(value: int) -> bytes:
    out = bytearray()
    while value >= 0x80:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    out.append(value)
    return bytes(out)


def packed(ranges: list[tuple[int, int, int]]) -> bytes:
    """The ranges, ascending and apart, with neighbours of one value joined."""
    joined: list[list[int]] = []
    free = 0
    for first, last, value in sorted(ranges):
        first = max(first, free)
        if last < first:
            continue
        if joined and joined[-1][2] == value and first == free:
            joined[-1][1] = last
        else:
            joined.append([first, last, value])
        free = last + 1
    out = bytearray()
    free = 0
    for first, last, value in joined:
        out += number(first - free) + number(last - first) + number(value)
        free = last + 1
    return bytes(out)


def tables(rows: list[tuple[str, str, int]]) -> dict[str, bytes]:
    ranges: dict[int, list[tuple[int, int, int]]] = {4: [], 6: []}
    for start, end, value in rows:
        first, last = ipaddress.ip_address(start), ipaddress.ip_address(end)
        cut = 0 if first.version == 4 else 64
        ranges[first.version].append((int(first) >> cut, int(last) >> cut, value))
    return {f"v{version}": packed(found) for version, found in ranges.items()}


def country(letters: str) -> int:
    if not re.fullmatch("[A-Z]{2}", letters):
        sys.exit(f"not a country's two letters: {letters!r}")
    return (ord(letters[0]) - 65) * 26 + ord(letters[1]) - 65


def one_line(name: str) -> str:
    """A name without control, format or line characters, cut to one line."""
    kept = "".join(c if unicodedata.category(c)[0] not in "CZ" else " " for c in name)
    kept = " ".join(kept.split())
    return kept if len(kept) <= LONGEST_NAME else kept[: LONGEST_NAME - 1].rstrip() + "…"


def write(name: str, content: bytes) -> None:
    small = brotli.compress(content, quality=11, lgwin=24)
    (TARGET / name).write_bytes(small)
    print(f"{name}: {len(content):,} bytes, {len(small):,} compressed")


def build(folder: pathlib.Path) -> None:
    TARGET.mkdir(parents=True, exist_ok=True)
    sources = []

    path, checksum = database("user-country", folder)
    sources.append((f"{RELEASES}/latest/user-country.csv", checksum, "PDDL-1.0"))
    with path.open(encoding="utf-8", newline="") as file:
        rows = [(row[0], row[1], country(row[2])) for row in csv.reader(file)]
    for version, table in tables(rows).items():
        write(f"country-{version}.br", table)

    path, checksum = database("origin-asn", folder)
    sources.append((f"{RELEASES}/latest/origin-asn.csv", checksum, "PDDL-1.0"))
    names: dict[int, str] = {}
    rows = []
    with path.open(encoding="utf-8", newline="") as file:
        for start, end, network, name in csv.reader(file):
            rows.append((start, end, int(network)))
            names[int(network)] = one_line(name)
    for version, table in tables(rows).items():
        write(f"network-{version}.br", table)
    lines = []
    before = 0
    for network in sorted(names):
        lines.append(f"{network - before} {names[network]}\n")
        before = network
    write("names.br", "".join(lines).encode())

    for kind, source in (("vpn", "vpn"), ("hosting", "datacenter")):
        url = f"{LISTS}/{source}/ASN.txt"
        text = fetch(url, folder / f"{source}-ASN.txt")
        sources.append((url, hashlib.sha256(text).hexdigest(), "MIT"))
        found = {int(n) for n in re.findall(r"^\s*AS(\d+)", text.decode(), re.MULTILINE)}
        if not found:
            sys.exit(f"no networks in {url}")
        (TARGET / f"{kind}.txt").write_text("".join(f"{n}\n" for n in sorted(found)), newline="\n")
        print(f"{kind}.txt: {len(found)} networks")

    # The day of the oldest file, which is the day it was downloaded.
    files = ("user-country.csv", "origin-asn.csv", "vpn-ASN.txt", "datacenter-ASN.txt")
    oldest = min((folder / file).stat().st_mtime for file in files)
    day = datetime.datetime.fromtimestamp(oldest, datetime.UTC).date().isoformat()
    toml = ["# Written by scripts/build-network-tables.py (D980).", f'day = "{day}"']
    for url, checksum, licence in sources:
        toml += ["", "[[source]]", f'url = "{url}"', f'sha256 = "{checksum}"', f'licence = "{licence}"']
    (TARGET / "sources.toml").write_text("\n".join(toml) + "\n", newline="\n")


if len(sys.argv) > 1:
    build(pathlib.Path(sys.argv[1]))
else:
    with tempfile.TemporaryDirectory() as scratch:
        build(pathlib.Path(scratch))
