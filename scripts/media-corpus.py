# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes the two corpus files of scripts/media-corpus.sh that ffmpeg and
ExifTool cannot start from: a one-page PDF with a cross-reference table,
which ExifTool then updates incrementally, and a ZIP archive.

Usage: python scripts/media-corpus.py pdf <path>
       python scripts/media-corpus.py zip <path>
"""

import struct
import sys
import zipfile


def pdf(path: str) -> None:
    """A one-page PDF with no Info dictionary and no XMP."""
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 72 72] >>",
    ]
    out = bytearray(b"%PDF-1.4\n")
    offsets = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % number + body + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n" % (len(objects) + 1)
    out += b"0000000000 65535 f \n"
    for offset in offsets:
        out += b"%010d 00000 n \n" % offset
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\n" % (len(objects) + 1)
    out += b"startxref\n%d\n%%%%EOF\n" % xref
    with open(path, "wb") as f:
        f.write(out)


def zip_archive(path: str) -> None:
    """One entry with an MS-DOS time of 2001-02-03 13:35:06, as a local
    clock at +09:30 shows 04:05:06 UTC, the UTC time in an extended-timestamp
    extra field (0x5455), and an entry comment and an archive comment."""
    utc = 981173106  # 2001-02-03T04:05:06Z
    extra = struct.pack("<HHBI", 0x5455, 5, 1, utc)
    info = zipfile.ZipInfo("notes/report.txt", date_time=(2001, 2, 3, 13, 35, 6))
    info.extra = extra
    info.comment = b"Corpus comment"
    info.create_system = 3  # Unix, as Info-ZIP on Linux writes
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.comment = b"Corpus comment"
        z.writestr(info, "A report.\n")


if __name__ == "__main__":
    kind, target = sys.argv[1], sys.argv[2]
    {"pdf": pdf, "zip": zip_archive}[kind](target)
