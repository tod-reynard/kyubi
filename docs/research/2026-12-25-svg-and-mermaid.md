# Drawing received SVG and Mermaid: what was measured

Researched and measured on 2026-12-25 for
[D930](../architecture.md#decision-records). Everything ran on Linux
(x86-64) in a cloud container, in release builds and not inside the
decoding process of D850. Nothing ran on Windows or macOS.

## SVG

The library is [resvg](https://github.com/linebender/resvg) 0.51.0 of
2026-12-07 (`Apache-2.0 OR MIT`), with usvg and tiny-skia
(`BSD-3-Clause`). GPUI 0.3.0 brings resvg 0.49.0.

**It runs nothing and connects to nothing**: no scripts, no animation,
no network. But its default image resolver opens any local file whose
path the SVG names
([`default_string_resolver`](https://docs.rs/usvg/0.51.0/usvg/struct.ImageHrefResolver.html)).
With an own test picture on disk, the SVG showed it, and `/dev/zero`
took 1 GB. With a resolver that refuses, nothing was drawn. GPUI's own
SVG and image elements keep the default.

**Hostile files crash it or hold it up.** They are small, and both
versions are affected:

- a 94-byte path panics in tiny-skia; a 112-byte one panics a second
  time while the first unwinds, which ends the process past
  `catch_unwind` (known upstream:
  [tiny-skia#196](https://github.com/linebender/tiny-skia/issues/196));
- one elliptical arc with a far end point never finishes parsing
  ([resvg#1332](https://github.com/linebender/resvg/issues/1332); a fix
  waits in
  [svgtypes#74](https://github.com/linebender/svgtypes/pull/74), in a
  repository that is no longer maintained);
- one dashed line in 169 bytes takes 8 s, since the time grows with the
  square of the dashes
  ([tiny-skia#213](https://github.com/linebender/tiny-skia/issues/213));
- nested masks and `use`, and many large filters, take from seconds to
  minutes
  ([resvg#1233](https://github.com/linebender/resvg/issues/1233)).

About 19,000 randomly damaged files gave more than 30 crashes and hangs.
All that was seen were panics, hangs and refused allocations. No
sanitizer was run, so faults in memory were not looked for.

**A strict profile stops all of it.** With only basic shapes, paths and
gradients, at most 32 KiB, bounded numbers and no dashes, checked before
usvg reads the file, and bounds on shapes after it, 131,000 damaged
files gave no crash and no hang.

**Everyday files are harmless and cheap.** 1,508 files were drawn with
text and embedded pictures switched on: samples of the npm packages
devicon, flag-icons, openmoji, @twemoji/svg, simple-icons and
tabler-icons, and 8 plots by matplotlib.

| Longer side | Files | Median | 99th percentile | Slowest | Most memory |
|---:|---:|---:|---:|---:|---:|
| 1,024 px | 1,508 | 2.7 ms | 20 ms | 118 ms | 23 MiB |
| 3,840 px | 257 | 21 ms | 357 ms | 886 ms | 220 MiB |

All were drawn. Nine compared by eye with Chromium looked the same. The
largest file was 452 kB, the median 1.2 kB. Many would fail the strict
profile: 250 have a `class` attribute, 63 use `use`, 27 a clip path, 22
a `style` attribute, 9 a document type, 4 text and 2 an embedded
picture. Drawing programs that write their labels as HTML inside the SVG
(`foreignObject`) were not in the sample, and resvg does not draw such
labels.

**Size**: a test program was 1.9 MB without text and embedded pictures
and 5.4 MB with both and three of kyubi's fonts.

## Mermaid

- [mermaid.js](https://github.com/mermaid-js/mermaid) needs a browser
  engine. [OSV](https://osv.dev/list?ecosystem=npm&q=mermaid) lists nine
  faults published in 2026, four of them injections of HTML or CSS
  (CVE-2026-41148, CVE-2026-41149, CVE-2026-41159, CVE-2026-50159).
- [merman](https://crates.io/crates/merman) 0.13.1 is a port to Rust,
  first published in February 2026. It drew 6 ordinary diagrams in 7 to
  11 ms and drew or refused 14 hostile ones within 1.8 s. Of 50,000
  damaged ones 5 panicked, all in tiny-skia. It is about a million lines
  with its tests, carries its own fork of usvg and is released weekly. A
  test program took 41 MB with 12 kinds of diagram and 27 MB with 3.
- [mermaid-rs-renderer](https://crates.io/crates/mermaid-rs-renderer)
  0.3.1 is far smaller, but 4 of the 14 hostile diagrams took over 5 s.
