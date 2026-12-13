# Research: container metadata stripping without a codec (2026-12-13)

> Research record made on 2026-12-13 by a research agent (task TSTRIP,
> M6 evaluation), to answer the owner's question whether kyubi can strip
> metadata from videos and HEIC/AVIF images without ffmpeg and without
> decoding or encoding anything. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide. It proposes nothing on its own; the decision is the owner's.

Labels: **[V]** read in a primary source (upstream source at the named
version, the crates.io API, the GitHub API) or run here. **[S]** taken
from a search-result extract or a README not otherwise checked. **[I]**
inferred.

## Summary

- **Yes, for the three container families tried, on synthetic files.** A
  hand-written keep-list walker of about 3,000 lines of Rust, with no
  dependencies, takes a file's bytes and returns stripped bytes or a
  refusal. On the 16 fixtures it accepted, out of 17 made with ffmpeg
  and ExifTool or copied from kyubi's corpus (MP4, QuickTime, HEIC,
  AVIF, Matroska, WebM) it left none of the seeded metadata that
  ExifTool reports, decoded to the same frames before and after
  (`framemd5`), and gave no new ffprobe warnings [V].
- **Its residue is smaller than today's ffmpeg command's.** On the eight
  MP4 and QuickTime fixtures that both handle, the
  `-map_metadata -1 -c copy -fflags +bitexact` baseline kept the `hdlr`
  names (`VideoHandler`, `SoundHandler`) and the encoder's settings
  string (`x264 - core ...`, `x265 (build ...`) in every file; the
  walker removed both. Both kept the AAC encoder's version string inside
  the first audio frame [V].
- **HEIC and AVIF can be stripped without a decoder**, grid images
  included, keeping every coded tile byte for byte except user-data SEI
  messages. This is the "original quality" kind of strip, not the
  re-encode the design defaults to for still images: resolution, pixels
  and pixel-level traces stay (see [Residue](#residue)).
- **No panics or hangs in 10 minutes of mutation per format** (about
  7.4, 22.7 and 11.9 million inputs), and every accepted output
  restripped to itself [V]. Checking a sample of the accepted outputs
  with ffprobe found gaps the loop alone did not: outputs ffprobe could
  not open, because the walker copied parts it had not checked (an EBML
  header, a nested Matroska element, a size-0 box inside `ipco`, a grid
  without data). Each was fixed with a refusal or a rebuild, and in the
  final runs every sampled output opened [V]. One class is not fixed:
  codec configuration the walker copies without reading (Matroska
  `CodecPrivate`, and by the same reasoning `esds`, `avcC` and most of
  `av1C` [I]) can still give an accepted output that ffprobe cannot
  open; one such Matroska output from an earlier run is still accepted
  (see [Robustness](#robustness)) [V].
- **mp4-atom 0.17.1 is not a good base.** It works for the MP4 strip
  (outputs decode to the same frames), but it drops every box its types
  do not model, re-encodes what it keeps in its own canonical form, is
  about 31,500 lines with five required dependencies, and its decode and
  re-encode of an unchanged HEIF file broke all five HEIF fixtures
  (`meta` changed size, `iloc` offsets were not moved, ffmpeg decoded no
  frame) [V]. No HEIF crate on crates.io writes HEIF with item edits
  that this task could use (see [Crates](#crates)).
- **Verus looks feasible but large** (see
  [Verifying it with Verus](#verifying-it-with-verus)). The walker was
  written in a shape Verus can take. Vest, the Verus community's
  verified parser framework, pins exactly kyubi's Verus release and
  `vstd`, but kyubi-core's vstd-only rule does not allow it as a
  dependency as the rule stands.
- **Not tested:** files from real cameras and phones (no sample with a
  clear licence was found in the time), fragmented MP4, files over 4 GiB
  or with `co64`, HEIF with alpha, depth or gain-map items, Dolby
  Vision, image sequences (refused), and H.264 or HEVC user data inside
  Matroska blocks (not removed).

## What the owner asked, and today's design

The design runs the user's ffmpeg for MP4 and QuickTime
(`-map_metadata -1 -c copy`), because "no pure-Rust stripper that works
end to end was found", and converts HEIC and AVIF to PNG through ffmpeg
before kyubi's own re-encode
([privacy-and-security.md](../privacy-and-security.md#video-audio-documents-and-archives),
D51, D52, AT-9 in [verification.md](../verification.md)). ffmpeg brings
[Q107](../open-questions.md#settled-by-a-test-or-prototype) (whether its
whitelists hold against crafted input, so it is not offered to Tor
accounts) and D52's plaintext temporary file for HEIC and AVIF. The
ffmpeg route was built in `kyubi-media` on 2026-12-12 but is not yet
given to it by the account actor. Building it raised
[Q300](../open-questions.md#for-the-user): ffmpeg cannot read from a
pipe an MP4 whose `moov` follows its media, so video may need a
temporary file too. The walker works on bytes in memory, and the
mdat-first fixture below stripped like the others [V].

## The prototype

A scratch Cargo project, `stripper-proto/`, outside the repository and
outside kyubi's workspaces, pinned to Rust 1.100.0. Its source is not
committed; the task report gives its location. Three crates:

- `kstrip`: the walker. No dependencies, `#![forbid(unsafe_code)]`, no
  I/O. `strip(&[u8]) -> Result<(Kind, Vec<u8>, Stats), Refuse>`, where
  `Refuse` carries a constant string naming the rule and `Stats` only
  counters.
- `harness`: the command line (strip a file, print a box tree), a HEIF
  writer for fixtures, and the mutation loop.
- `atomcmp`: the same MP4 strip built on mp4-atom 0.17.1, and a HEIF
  round-trip check.

The build profile was `dev` with `opt-level = 2` and overflow checks and
debug assertions on, so the mutation loop sees every arithmetic overflow
as a panic.

### Shape

The walker plans from the input and writes a new file; it never shifts
offsets by a delta. Media data is rebuilt from the tables that point at
it (`stsc`/`stsz`/`stco` for video, `iloc` for HEIF), so bytes no sample
or item references never reach the output, whatever box they sat in. The
output layout is fixed: `ftyp`, then `moov` or `meta`, then one `mdat`
(EBML header, then one Segment, for Matroska).

A box of size 0 ("to the end of the file") is accepted only at the top
level, as ISO-BMFF allows. Boxes the walker copies whole are checked at
their own level only; their insides are copied as they are.

Offsets are written at a fixed width, so the header's size does not
depend on their values. The header is built once with a base of zero to
learn its size, then again with the real base; the two must be equal
length or the file is refused.

For Verus (D15): plain `&[u8]` and `Vec<u8>`, no external crates, no
trait objects; `while` loops whose measure (bytes left, or a count
bounded by the input) visibly decreases, because every box is at least 8
bytes and every EBML element at least 2; no recursion except one check
of the elements nested in a Matroska track, bounded at 4 levels
(elsewhere nesting follows the format's fixed levels); every addition on
a size or offset checked; no `Vec::with_capacity` from a header value.
Not yet in that shape: one `sort_unstable` of chunk offsets, `map_err`
closures on conversions, and `u32::try_from`, `leading_zeros` and
`extend_from_slice`, which would need `vstd` specifications or trusted
assumptions [I].

### MP4 and QuickTime

Refused: fragmented files (`moof`, `mfra`, `sidx`, `styp`, `ssix`,
`emsg` at the top, or `mvex`), encrypted samples (`saiz`, `saio`,
`senc`, or a sample entry not on the lists below), external data
references (a `dref` entry without the self-contained flag), more than
one sample description in a track that needs SEI filtering, overlapping
chunks, chunks outside every `mdat`, a track without exactly one `tkhd`,
`mdhd` and `stts`, sample tables that disagree, and a table (`stts`,
`ctts`, `stss`, `stps`, `elst`) whose length does not match its entry
count.

| Level | Kept | Rewritten |
|---|---|---|
| file | `ftyp`, `moov`, `mdat` (rebuilt) | everything else dropped: `free`, `skip`, `wide`, `uuid`, `meta`, `udta` |
| `moov` | `mvhd`, `trak` of handler `vide` or `soun` | `mvhd` creation and modification times set to zero; other tracks (text, chapters, timecode, timed metadata, hint) dropped; `udta`, `meta`, `iods`, `uuid` dropped |
| `trak` | `tkhd`, `edts` (only `elst`), `mdia`, `tapt` | `tkhd` times zeroed; `tref`, `udta`, `meta` dropped |
| `mdia` | `mdhd`, `hdlr`, `minf` | `mdhd` times zeroed; `hdlr` reserved fields zeroed and name emptied |
| `minf` | `vmhd`, `smhd`, `hdlr`, `dinf`, `stbl` | `dinf` rewritten as N self-contained `url` entries (a QuickTime `alis` record can hold a file path) |
| `stbl` | `stsd`, `stts`, `ctts`, `cslg`, `stss`, `stps`, `sdtp`, `stsc`, `stsz`/`stz2`, `stco`/`co64`, `sbgp`, `sgpd` | `stsz` and `stco` rebuilt (`co64` when an offset needs it); `stz2` becomes `stsz` |
| video sample entry | formats `avc1`, `avc3`, `hvc1`, `hev1`, `dvh1`, `dvhe`, `av01`, `vp09`, `vp08`, `mp4v`, `apch`, `apcn`, `apcs`, `apco`, `ap4h`, `jpeg`; children `avcC`, `hvcC`, `av1C`, `vpcC`, `esds`, `pasp`, `colr`, `btrt`, `clap`, `fiel`, `mdcv`, `clli`, `dvcC`, `dvvC`, `dvwC`, `SmDm`, `CoLL`, `gama`, `st3d`, `sv3d`, `glbl`, `chrm` | vendor and compressor name zeroed; user-data SEI removed from `hvcC`'s arrays |
| sound sample entry | formats `mp4a`, `ac-3`, `ec-3`, `Opus`, `fLaC`, `alac`, `lpcm`, `ipcm`, `sowt`, `twos`, `in24`, `in32`, `fl32`, `fl64`, `raw `, `ulaw`, `alaw`, `.mp3` (QuickTime versions 0 to 2); children `esds`, `wave`, `chan`, `dOps`, `dfLa`, `dac3`, `dec3`, `alac`, `btrt`, `chnl`, `SA3D` | vendor zeroed |

Samples of H.264 and HEVC tracks are filtered NAL by NAL, using the
length size from `avcC` or `hvcC`:

- SEI NAL units (H.264 type 6, HEVC 39 and 40) are unescaped and their
  messages read. Payload types 4 (registered user data, ITU-T T.35) and
  5 (unregistered user data, where x264 and x265 write their settings)
  are removed. A unit that held only those is dropped; one that also
  held other messages (buffering period, picture timing, recovery point)
  is rewritten with the others and re-escaped. A malformed SEI refuses
  the file.
- NAL types outside a keep list are dropped: H.264 filler (12), reserved
  and unspecified types; HEVC filler (38), reserved 41 to 47 and
  unspecified 48 to 63 (which removes a Dolby Vision RPU in 62 [I]).
  Slice data is copied unchanged.

The new `mdat` holds the chunks in their original file order, so
interleaving is kept; `stsz` gets the filtered sizes and `stco` the new
chunk offsets. Output is always `moov` before `mdat`.

### HEIF (HEIC and AVIF)

Refused: a file with both `meta` and `moov` (image sequences, animated
AVIF), a `meta` handler other than `pict`, `infe` versions 0 and 1,
protected items, `iloc` construction method 2, items in another file,
extents of implied length (0), external data references, a primary item
built from an item type off the list, an essential property off the
list, an image item without an `ispe` of nonzero width and height
(mandatory for every image item), an `av1C` that is not a version 1
record, an image item other than `iden` without data, a grid whose
descriptor is malformed, whose rows times columns differ from its number
of tiles, or whose output size differs from its `ispe`, and an item that
the SEI filter would leave empty (an `iloc` extent of length 0 means "to
the end").

- **Items kept:** the primary item (`pitm`); the items it is derived
  from through `dimg` (grid tiles, overlays), repeated until nothing is
  added; an item that is `auxl` to a kept item and whose `auxC` names an
  alpha plane. Item types `hvc1`, `av01`, `grid`, `iovl`, `iden`.
  Everything else is dropped: `Exif`, `mime` (XMP), thumbnails (`thmb`),
  depth maps and gain maps (`auxl` of another kind), `uri `, unknown
  items.
- **References kept:** `dimg` from kept items (order kept, which keeps
  the tile order), `auxl` and `prem` between kept items. `thmb`, `cdsc`,
  `base` and others dropped.
- **Properties kept:** `hvcC`, `av1C`, `ispe`, `colr`, `pixi`, `irot`,
  `imir`, `clap`, `auxC`, `rloc`, `lsel`, `pasp`, `clli`, `mdcv`,
  `a1op`, `a1lx`, `lhvC`, only those associated with kept items; `ipco`
  renumbered and `ipma` rewritten (8- or 15-bit indices as needed).
  `hvcC` gets the SEI filter.
- **Rebuilt:** `hdlr` (name emptied), `pitm`, `iinf` (item names
  emptied, hidden flags kept), `iref`, `iprp`, `iloc` (version 1 or 2,
  one extent per item, offsets 4 or 8 bytes), `idat` (method-1 data of
  kept items, which holds grid descriptors), and one `mdat`. HEVC item
  data goes through the NAL filter; all other item data is copied.
  `grpl`, `dinf` and other `meta` children are dropped.

### Matroska and WebM

- **Dropped:** Tags, Attachments, Chapters, Void, a second Segment and
  unknown top-level elements; in Info, everything but TimestampScale,
  Duration and SegmentUUID (Title, DateUTC, SegmentFilename, the
  previous and next segment links, ChapterTranslate). MuxingApp and
  WritingApp are mandatory, so they are written empty.
- **TrackEntry keep list:** number, UIDs, type, flags, lacing, caches,
  default durations, timestamp scale, block-addition mapping, language,
  CodecID, CodecPrivate (HEVC's goes through the `hvcC` filter), codec
  delay, seek pre-roll, Video, Audio, ContentEncodings, TrackOperation.
  Name, CodecName, TrackTranslate and AttachmentLink are dropped. Video,
  Audio, ContentEncodings and TrackOperation are copied whole after a
  check that every element nested in them fits its parent; a track with
  a repeated element (other than BlockAdditionMapping) or a video track
  without a nonzero PixelWidth and PixelHeight is refused.
- **Rebuilt:** the EBML header, from the input's DocType (`matroska` or
  `webm`) and its two versions, with EBML version 1 and maximum ID and
  size lengths of 4 and 8. SeekHead keeps only entries whose target is
  kept; Cues keep CueTime and CueTrackPositions whose cluster is kept,
  without CueCodecState and CueReference. Both get their positions
  remapped and written as 8-byte integers.
- **Copied:** Clusters, byte for byte; a Cluster's Position element is
  patched in place, or the file is refused if the new value does not
  fit. A Segment or Cluster of unknown size (live recordings, browsers'
  MediaRecorder [I]) is handled: the Segment keeps the unknown size, and
  a Cluster ends at the next top-level element.
- **Not done:** blocks are not filtered, so H.264 or HEVC user-data SEI
  inside Matroska frames stays (see [Residue](#residue)).

## Method

Inputs:

- kyubi's media corpus (`crates/kyubi-media/tests/corpus/`, written by
  `scripts/media-corpus.sh`): `clip.mp4`, `clip.mov` and `clip.webm`,
  read only.
- Files made for this task with ffmpeg 9.1 and ExifTool 13.67, seeded
  with the corpus script's made-up strings (`CorpusCam`,
  `Corpus Person`, `CorpusSoft 1.0`, a place in the open sea, a date in
  2001, `+09:30`): H.264 and HEVC with AAC in MP4 (moov first and mdat
  first), HEVC in QuickTime, QuickTime with chapters and a timecode
  track, fragmented MP4, Matroska with H.264, AAC, tags, chapters, an
  attachment and a track title, and WebM with VP9, Opus and cues at the
  front. ExifTool added QuickTime `Keys`, `UserData` and XMP to the MP4
  and QuickTime files.
- HEIF: this ffmpeg has no HEIC muxer and its AVIF muxer writes no
  grids, so the harness writes HEIF itself. Tiles of a 256×128 test
  picture were encoded by ffmpeg (libx265 or libaom, one frame each) and
  assembled into a 2×2 grid with an Exif item (the corpus JPEG's EXIF,
  with GPS, serial number and an IFD1 thumbnail), an XMP item and a
  thumbnail item, the way a camera lays them out; also a single-image
  HEIC, a grid HEIC whose Exif and XMP ExifTool wrote with its own HEIF
  writer, and ffmpeg's own AVIF with ExifTool's metadata.
- Real camera files: none. The Nokia HEIF conformance files used for
  Q126 have no licence file in their repository
  (`nokiatech/heif_conformance`, checked through the GitHub API on
  2026-12-13), so they were not used.

The oracle, per file:

- `exiftool -a -G1 -s`, counting lines outside the System, ExifTool and
  File groups that match the seeded strings or tag names such as GPS,
  Make, Model, Software, Artist, Title, Comment, dates and encoder.
- A byte search of the file for the seeded strings and known encoder and
  handler strings (`x264 - core`, `x265 (build`, `Lavf`, `Lavc`,
  `VideoHandler`, `SoundHandler`), which also finds what ExifTool does
  not show.
- `ffmpeg -i F -map 0:v? -map 0:a? -f framemd5 -` (video), or the first
  frame of the primary image (HEIF), compared before and after. For the
  grids the decoded frame is 49,152 bytes, the whole 256×128 picture in
  4:2:0, not one tile.
- `ffprobe -v warning -show_streams -show_format`, counting warning
  lines before and after.
- For MP4 and QuickTime, the design's ffmpeg command on the same input
  (`-map_metadata -1 -map_chapters -1 -c copy -fflags +bitexact`,
  default stream selection, as the design stated it when this task
  began) and the same checks on its output. The route since built writes
  to a pipe and so adds `-movflags frag_keyframe+empty_moov`; that
  variant was not run here.

## Results

All 16 files that were not fragmented were stripped; the fragmented MP4
was refused. Every stripped file decoded to the same frames as its input
(`framemd5`, video and audio), restripping it gave the same bytes, and
ffprobe printed no warnings for any output (it printed three for each of
two inputs: the QuickTime file with chapters and timecode, and the
Matroska file, both from their text tracks or chapters) [V].

| Fixture | Size in | Walker out | ExifTool seeded lines in → out | Byte search, walker out | ffmpeg baseline residue |
|---|---|---|---|---|---|
| corpus `clip.mp4` | 3,292 | 2,029 | 14 → 6 (zeroed dates) | none | 7 lines: dates zeroed, `VideoHandler`; `x264 - core` in the bytes |
| corpus `clip.mov` | 3,069 | 2,030 | 12 → 6 | none | as above |
| H.264+AAC, moov first (rewritten by ExifTool) | 39,389 | 34,896 | 27 → 10 | `Lavc` (AAC) | 12 lines; `VideoHandler`, `SoundHandler`, `x264 - core`, `Lavc` |
| H.264+AAC, moov first (ffmpeg `+faststart`) | 39,389 | 34,896 | 27 → 10 | `Lavc` (AAC) | as above |
| H.264+AAC, mdat first | 35,862 | 34,896 | 18 → 10 | `Lavc` (AAC) | as above |
| HEVC+AAC MP4 | 39,044 | 32,886 | 27 → 10 | `Lavc` (AAC) | as above with `x265 (build` |
| HEVC QuickTime | 14,779 | 8,726 | 23 → 6 | none | 7 lines; `VideoHandler`, `x265 (build` |
| QuickTime, chapters and timecode | 40,743 | 34,990 | 40 → 10 | `Lavc` (AAC) | 12 lines; as H.264+AAC |
| fragmented MP4 | 17,424 | refused | | | not run |
| HEIC grid, own writer | 11,698 | 2,489 | 17 → 0 | none | not applicable |
| HEIC grid, ExifTool's metadata | 8,860 | 2,489 | 17 → 0 | none | not applicable |
| HEIC single image | 10,424 | 1,183 | 17 → 0 | none | not applicable |
| AVIF grid | 6,288 | 1,805 | 17 → 0 | none | not applicable |
| ffmpeg's AVIF, ExifTool's metadata | 5,489 | 1,462 | 16 → 0 | none | not applicable |
| Matroska H.264+AAC | 38,170 | 34,640 | 19 → 0 | `x264 - core`, `Lavc` | not applicable |
| corpus `clip.webm` | 2,745 | 2,474 | 5 → 0 | none | not applicable |
| WebM VP9+Opus | 36,409 | 35,751 | 10 → 0 | none | not applicable |

Sizes are in bytes. The "10" and "6" left in MP4 and QuickTime are the
creation and modification dates of the movie, each track and each media,
all `0000:00:00 00:00:00`; the baseline zeroes them too (`+bitexact`).
The two HEIC grid fixtures hold the same image data and differ only in
how their metadata was written; their outputs are byte-identical. So are
the outputs of the ExifTool-rewritten and the mdat-first H.264+AAC
files; the `+faststart` one differs from them in 30 bytes, the movie
time scale and durations that ffmpeg's remux wrote.

The ExifTool tags left in a stripped HEIC are the brands, the handler
type, the `hvcC` fields, the two `ispe` sizes and the primary item
reference; in a stripped Matroska file the EBML header, TimestampScale,
Duration, the empty MuxingApp and WritingApp, and per track the number,
UID, language, CodecID, type and video or audio parameters.

Timing (wall clock, one call each in the harness, on a desktop-class
machine): 0.1 to 11 ms per stripped file of up to 41 KB over two runs,
most under 1 ms; refusing the fragmented file took 0.01 ms. The mutation
loops' slowest single call in 10 minutes was 0.26 s, while three loops
shared the machine [V].

## Residue

What each approach leaves, from the fixtures above and from reading the
code. Items marked [I] were not tested.

| Residue | Walker | ffmpeg `-c copy` baseline |
|---|---|---|
| Container metadata (`udta`, `meta`, `Keys`, `ilst`, XMP, `©xyz`, Exif and XMP items, Matroska Tags, Chapters, Attachments, Info title and dates) | removed | removed in MP4 and QuickTime |
| `hdlr` names (they name the writing software, as `Core Media Video` does for Apple's [I]) | emptied | kept |
| Encoder settings in user-data SEI (x264, x265; camera vendors' SEI [I]) | removed in MP4, QuickTime and HEIF; kept inside Matroska blocks | kept |
| AAC encoder version in the first frame's fill element (`Lavc63.24.100`) | kept | kept |
| Timecode, chapter, timed-metadata tracks | dropped | dropped by default stream selection |
| Creation and modification times in `mvhd`, `tkhd`, `mdhd` | zeroed | zeroed |
| `mdhd` language, track count and order, codec parameters (`avcC`, `hvcC`, `esds`), `colr` with an ICC profile, `pasp`, frame rate, durations | kept | kept |
| Bytes in `mdat` that no sample references | dropped | dropped (it re-muxes) |
| Matroska TrackUID and SegmentUUID (random per file; they tie copies of one file together) | kept | not tested |
| HEIF: image dimensions (`ispe`), `colr` ICC profile, alpha plane, HEVC or AV1 configuration | kept | not applicable |
| HEIF: thumbnails, depth and gain-map auxiliary images | dropped | not applicable |
| AV1 metadata OBUs inside AVIF items and `av01` samples (ITU-T T.35 user data, HDR metadata) | kept: only H.264 and HEVC are filtered [I] | kept [I] |
| VP8 and VP9 frames, and H.264 or HEVC frames inside Matroska blocks | copied unchanged | not applicable |
| Pixel content: sensor noise and lens marks that can identify a camera, and the full original resolution | kept | kept (video); the current HEIC path decodes, downscales and re-encodes, which reduces but does not remove this [I] |
| A layout that marks the file as rewritten by this tool (`moov` first, one `mdat`, empty `hdlr` names, the zeroed fields) | yes [I] | yes, ffmpeg's own [I] |

For still images, the walker is comparable to the design's "original
quality" keep lists for JPEG, PNG and WebP, not to its default
re-encode. Orientation is not a problem here: HEIF stores rotation and
mirroring as the `irot` and `imir` properties, which are kept, not in
the Exif item.

## Robustness

The mutation loop draws a seed file and applies one to three of: 1 to 8
bit flips, a truncation, a box-size lie (a real box header's 32-bit size
set to 0, 1, the maximum, a random value or the old value ±1 to 16; for
Matroska, an element's size field rewritten at the same length, with the
unknown size among the choices), up to 64 inserted random bytes, up to
64 zeroed bytes, or a duplicated range of up to 256 bytes. Each call
runs under `catch_unwind`, a watchdog that ends the run if one call
takes over 5 seconds, and an allocation cap of 512 MiB. Every accepted
output is stripped again and must come back unchanged.

| Format (seeds) | Inputs in 10 minutes | Accepted | Refused | Panics | Hangs | Restrip not identical | Restrip refused |
|---|---|---|---|---|---|---|---|
| MP4 and QuickTime (9 files) | 7,382,177 | 1,562,872 | 5,819,305 | 0 | 0 | 0 | 0 |
| HEIF (5 files) | 22,717,431 | 4,027,054 | 18,690,377 | 0 | 0 | 0 | 0 |
| Matroska and WebM (3 files) | 11,921,602 | 2,379,991 | 9,541,611 | 0 | 0 | 0 | 0 |

The table is from the final code, three loops running at once. Most
refusals are a box or element larger than its parent, as expected for
random size changes.

Earlier runs, and what they found:

1. The first HEIF run accepted 852 inputs whose output it then refused:
   when a mutation made every NAL unit of a tile droppable, the new
   `iloc` got an extent of length 0, which HEIF reads as "to the end of
   the file". Fixed with a refusal.
2. The loop checks only that an output restrips to itself, which a
   damaged structure the walker copies unread passes. So a sample of
   accepted outputs, every seventh up to 300 per format, was given to
   `ffprobe -v warning -show_streams`. On the second round of runs (4.9,
   14.9 and 12.1 million inputs, no panics; the Matroska run before EBML
   size lies were added) ffprobe opened all 300 video outputs, but some
   warned of a missing `stts` or an `elst` shorter than its count. It
   could not open 2 HEIF outputs (an `ispe` of 0×0, a grid with no
   `ispe`) or 2 Matroska outputs (a TrackEntry's Video element with an
   overrunning child, and a PixelHeight of 0). Fixes: table lengths
   checked against their counts and `tkhd`, `mdhd` and `stts` required;
   every image item needs a nonzero `ispe`; masters inside a TrackEntry
   checked to their depth, repeated elements refused, and video tracks
   need a nonzero pixel size.
3. The third round's samples: video all opened; HEIF 1 failure (a grid
   item with no data, so ffprobe read a 1×29 grid of 4 tiles); Matroska,
   now with EBML size lies, 19 failures, 18 of them an EBML header the
   walker had copied with damaged children and one an AAC configuration
   the decoder rejected. Fixes: grid descriptors checked against their
   tiles and `ispe`, image items other than `iden` need data, and the
   EBML header is rebuilt.
4. The fourth round's HEIF sample had 1 failure: a `colr` of size 0
   inside `ipco`, copied with its "to the end of the file" header. Fix:
   size 0 is refused below the top level, which touches the MP4 path
   too, so video and HEIF were run again. An `av1C` check was added at
   the same time.

In the final runs' samples ffprobe opened all 900 outputs. It still
printed warnings for 60 video, 31 HEIF and 33 Matroska outputs. Almost
all come from the codecs: mutations inside coded data, or inside an
`av1C` or AAC configuration whose fields the walker copies (27 of the
HEIF warnings are AV1 streams with no pixel format). Container-level
ones remain in a few files: edit lists pointing at a time with no key
frame (up to 4 video outputs), and 4 Matroska outputs: an unknown
CodecID (2), a block naming a track that does not exist (1), and an
11-byte TrackNumber after which ffprobe misread the rest of the track
(1). Those are values and Cluster contents the walker copies without
reading; ffprobe opened the files anyway.

The sample is not proof that every accepted output opens. An output of
the third round's Matroska sample that ffprobe could not open, because
its AAC `CodecPrivate` contradicts the track's sample rate, is still
accepted by the final code and still fails to open [V]; the final sample
of 300 did not happen to draw such a file. The walker reads `hvcC` (it
filters its SEI arrays), checks only the first byte of `av1C`, reads
only the NAL length size from `avcC`, and copies Matroska `CodecPrivate`
(other than HEVC's) and `esds` unread. A product stripper would need a
decision on how far to validate what it copies, or to accept that a
damaged input can give a damaged output that the receiving client then
fails to play [I].

The mp4-atom variant ran 300 seconds of flips and truncations of the
same MP4 seeds: 908,012 inputs, 422,834 accepted, no panic [V].

## Crates

Checked through `https://crates.io/api/v1/crates/<name>` on 2026-12-13
[V]. "Read" means the source of that version was downloaded and searched
for `unsafe`, `std::fs`, `File::open` and `std::net`; line counts are
all `.rs` files in the package, tests included.

| Crate | Version, date | Licence | MSRV | What it is | Read |
|---|---|---|---|---|---|
| [mp4-atom](https://crates.io/crates/mp4-atom) | 0.17.1, 2026-11-04 | MIT OR Apache-2.0 | 1.88 | Typed decoder and encoder of ISO-BMFF boxes, `meta`/`iinf`/`iloc`/`iref`/`iprp` included | yes: 31,528 lines, no `unsafe`, no file or network access (generic `Buf`/`Read`; `tokio` optional) |
| [mp4box](https://crates.io/crates/mp4box) | 0.14.0, 2026-09-16 | MIT | 1.88 | Parser and editor; its `edit` module removes or replaces boxes by path and remaps `stco`/`co64`, and refuses `moof`, `sidx` and `iloc` files | yes: 15,114 lines, no `unsafe`; `samples.rs` has a `File::open` convenience function; depends on `anyhow` |
| [isobmff](https://crates.io/crates/isobmff) | 0.2.0, 2026-12-08 (first release 2026-12-04) | MIT OR Apache-2.0 | 1.95.0 | Box syntax, sans-IO reader and writers, still-image items | counted only: 192,643 lines, one `unsafe` match; not evaluated, nine days old |
| [iso-bmff](https://crates.io/crates/iso-bmff) | 0.1.3, 2026-11-11 | MIT OR Apache-2.0 | 1.96 | Sans-IO mux and demux | counted only: 7,974 lines, 28 `unsafe` matches |
| [heif](https://crates.io/crates/heif) | 0.1.0, 2025-09-09 | MIT | none | Name placeholder: its only code is an `add` function | yes |
| [avif-parse](https://crates.io/crates/avif-parse) | 2.1.0, 2026-03-27 | MPL-2.0 | 1.90 | AVIF parser (by its description, no writer) | no |
| [mp4parse](https://crates.io/crates/mp4parse) | 0.17.0, 2023-05-29 | MPL-2.0 | none | Mozilla's parser (no writer) | no |
| [re_mp4](https://crates.io/crates/re_mp4) | 0.6.0, 2026-11-27 | MIT | 1.92 | MP4 parser | no |
| [mp4](https://crates.io/crates/mp4) | 0.14.0, 2023-08-01 | MIT | none | Reader and writer, not updated since 2023 | no |

Matroska crates found but not evaluated (the stretch part was written by
hand): matroska-demuxer 0.8.1 (2026-08-07, Zlib OR MIT OR Apache-2.0,
demux only), webm-iterable 0.7.1 (2026-08-28, MIT, reader and writer
over ebml-iterable), mkv-element 0.4.0 (2026-03-02, MIT, reader and
writer), matroska 0.30.1 (2026-04-15, MIT/Apache-2.0, metadata parsing).

### mp4-atom compared with the hand-written walker

- **MP4 and QuickTime:** an mp4-atom version of the same strip (decode
  the top-level boxes, clear `meta`, `udta`, `tref`, times and `hdlr`
  names, keep `vide` and `soun` tracks, rebuild `mdat` and the tables,
  reuse the walker's NAL filter) took about 270 lines. Of the nine video
  fixtures it stripped eight and refused the fragmented one; the eight
  gave the same frames, no ffprobe warnings and the same byte-search
  residue (`Lavc` in AAC) as the walker [V]. Its outputs were 98 bytes
  smaller to 48 bytes larger and laid out differently: it writes `mvhd`,
  `tkhd` and `mdhd` as version 1, and puts `vmhd` after `stbl` and
  `edts` after `mdia` [V].
- **It is a keep list by accident.** Without the `strict` feature,
  `decode_unknown` drops a child box no struct models, with a `tracing`
  warning (`error.rs`, 0.17.1) [V]. Which boxes survive is therefore set
  by the crate's types, which change with each release (28 versions
  since 2024-09), not by kyubi. A `Codec::Unknown` sample entry decodes
  but fails to encode (`UnknownCodec`) [V].
- **HEIF:** decoding the five HEIF fixtures' top-level boxes with
  `Any::decode_maybe` and encoding them back unchanged changed the
  `meta` box by +1 to −7 bytes (`iinf` and `iloc` re-encoded) without
  moving the `iloc` file offsets; ffmpeg decoded no frame from any of
  the five results [V]. A HEIF strip on mp4-atom would have to rebuild
  `iloc` itself, which is most of the walker's HEIF code.
- **Cost:** five required dependencies (`derive_more`, `num`, `pastey`,
  `thiserror` 1 and `tracing`, with their proc-macro trees) against
  none, and it cannot be used inside `kyubi-core` (vstd only).

## Code size

Lines of the walker after `rustfmt` (width 100), without blank and
comment lines [V]:

| Module | Lines |
|---|---|
| shared: reads, box headers, entry point (`rd`, `bmff`, `lib`) | 290 |
| NAL and SEI filter, `hvcC` arrays (`nal`) | 261 |
| MP4 and QuickTime (`video`) | 780 |
| HEIF (`heif`) | 904 |
| Matroska and WebM (`mkv`) | 720 |
| **Total** | **2,955** |

The test harness (HEIF writer, mutation loop, command line) is 702 more,
the mp4-atom comparison 297 (with its HEIF round-trip check and mutation
loop), and the fixture and oracle scripts 119.

## Verifying it with Verus

kyubi-core takes only `vstd`, and D15 puts a decision over plain data
there. A strip is a function from bytes to bytes or a refusal, so it
belongs there if kyubi adopts it. The walker was written for that shape
(see [Shape](#shape)); no Verus was run on it here.

### Properties that could be stated

| Property | How it would be stated | Difficulty [I] |
|---|---|---|
| No panic, no overflow, on any input | Verus's default obligations for exec code: indexing in bounds, checked arithmetic, no `unwrap` | low; the code already checks every size and offset |
| Termination | `decreases` on the bytes left in each loop (a box is at least 8 bytes, an EBML element 2, an SEI message 2), on the item count in the HEIF keep-set loop, and on the remaining depth (at most 4) in the one recursive Matroska check | low |
| The output's box tree is the input's tree filtered by the keep lists | a spec parser `spec_tree(bytes)` (depth-bounded) and serialiser, a round-trip lemma, and `spec_tree(out) == keep(spec_tree(in))` up to the boxes the walker rewrites, each named with its rewrite | medium; the round-trip lemma is what Vest proves for its formats |
| Kept payloads are byte-identical | follows from the previous one for copied boxes, stated per box | low once the tree is specified |
| Every sample still points at the same media bytes | a spec of the sample table (`stsc` runs expanded to chunks, `stsz`, `stco`) giving each sample's byte range; `out` sample *i* equals `filter(in` sample *i*`)`, and equals it byte for byte for tracks without SEI filtering | high: run expansion, the chunk sort, and the two-pass base offset |
| The SEI filter and the `stsz` rewrite | a NAL-unit model, lemmas that escaping inverts unescaping, that only types 4 and 5 are removed, and that the new size is the filtered length | high; the most proof per line of code |
| HEIF `iloc` | each kept item's bytes, read through the output's `iloc` (methods 0 and 1, `idat` or the file), equal its bytes read through the input's; the keep set is the closure of `pitm` under `dimg` and alpha `auxl` | high: variable field widths, two construction methods, and the closure loop's invariant |
| No dropped box type anywhere in the output | for every box of `spec_tree(out)`, its type is on its parent's keep list | medium; a corollary of the tree property, or provable alone by a simpler walk |
| Idempotence: `strip(strip(x)) == strip(x)` | needs the output form to be canonical (zero times stay zero, filtered SEI has nothing left to filter, a compact `mdat` rebuilds to itself) | high; 8.0 million accepted mutation outputs in the final runs restripped to themselves, which is evidence, not proof |
| Matroska positions | each rebuilt SeekHead and Cue position equals the new start of the element the old position named | medium |

**Size of the spec [I].** kyubi-socks, the one verified parser in the
repository, has 708 exec lines, 571 spec lines and 1,507 proof lines
(ratio 2.9; [ledger](../verification-ledger.md), 2026-12-01). The walker
is about 3,000 exec lines over three formats, with more semantic content
per line (sample tables, item graphs). Estimate: 1,500 to 2,500 spec
lines (box tree and its round trip 300 to 500, MP4 sample tables 400 to
700, NAL and SEI 200 to 400, HEIF items 400 to 700, Matroska 300 to
500), and 2 to 3 times that in proof, so 5,000 to 10,000 lines in all.
MP4 alone, without SEI filtering, would be the smallest useful first
step (about a third) [I].

### Prior art

| Work | What it is | Date, licence, pins | Bearing on kyubi |
|---|---|---|---|
| [Vest](https://github.com/secure-foundations/vest) ([paper](https://www.usenix.org/system/files/usenixsecurity25-cai-yi.pdf), USENIX Security 2025) | Verified parser and serialiser combinators in Verus (`vest_lib`) and a DSL compiler that generates verified Rust. Proved for every generated format: memory and arithmetic safety, termination, no panic, parser soundness and completeness, serialiser non-ambiguity, serialise-then-parse round trip; non-malleability and others for some formats ([guarantees](https://secure-foundations.github.io/vest/guide/guarantees.html)) [S] | `vest` and `vest_lib` 0.2.4 on crates.io, 2026-11-25, MIT [V]. `main` at `ed481bb` (2026-11-28) pins Verus `0.2026.11.22.1ce6a59`, Rust 1.100.0 and `vstd =0.0.0-2026-11-22-0344`, the same three pins as kyubi; `vest_lib` 0.2.4 depends on `vstd` alone [V]. `vest_lib` 0.2.4 is 59,501 lines, ASN.1 and CBOR included [V]; the paper states the framework uses no `unsafe` [S] | It would give the box-tree property with its round trip. The guide says the DSL "currently only accepts and produces non-malleable formats" [S]; ISO-BMFF headers are malleable (a size can be written in 32 or 64 bits, or as 0), so the DSL may not take them and the combinators would be used directly [I] |
| [Verdict](https://www.usenix.org/system/files/usenixsecurity25-lin-zhengyao.pdf) (USENIX Security 2025) | Verified X.509 validator in Verus whose parser is built on Vest, proving soundness, completeness, non-malleability and prefix security of `parse_x509` [S] | paper only, not checked further | Shows Vest carrying a real format end to end [S] |
| [microsoft/jpeg2000_rs](https://github.com/microsoft/jpeg2000_rs) | JPEG 2000 decoder with Verus specifications attached, including the JP2 container, a box format like ISO-BMFF [S] | created 2026-10-14, last push 2026-12-11, MIT; optional `vstd =0.0.0-2026-11-29-0413` (a week newer than kyubi's) [V] | Prior art for a box walker under Verus; what it proves of the box layer was not read |
| [zhouxt1/verified_binary_formats](https://github.com/zhouxt1/verified_binary_formats) | Verus-proved decoders; its `vh26x` crate claims H.264 and HEVC NAL units, parameter sets and slice headers, decoder and encoder inverse to the standards' syntax tables [S] | created 2026-10-05, last push 2026-10-08, MIT, `vstd =0.0.0-2026-09-20-0158` [V]; one star | Closest to the SEI filter; README only, claims unconfirmed |

**Does kyubi-core's rule allow Vest?** Not as it stands [I, from the
rule's text]. AGENTS.md says `kyubi-core` has "only `vstd` as a
dependency", so `vest_lib` as a dependency would need a D-record
superseding that rule. Vendoring the needed part of `vest_lib` into
`kyubi-core` (MIT, allowed by D21 with its notice and origin recorded)
would keep the letter of the rule; its size for the combinators kyubi
would use was not measured. A verified island in `kyubi-media` could
list `vest_lib` beside `vstd` under `trusted_crates`, as islands do with
`kyubi-core` ([verification.md](../verification.md#verified-islands));
but a pure strip is core logic under D15, so that would be a placement
the owner chooses, not a default.

## Recommendation for the owner

The evidence supports replacing ffmpeg in the attachment path with a
hand-written keep-list stripper, with these limits stated:

1. **Video (MP4 and QuickTime).** A like-for-like replacement for
   today's `-c copy` command, which re-muxes without decoding too, with
   less residue (handler names and encoder SEI). It has no network code
   at all, so Q107's question (whether ffmpeg's whitelists stop crafted
   input from reaching the network) would not arise for this path, and
   it could be offered to Tor accounts [I: that is the reading of Q107's
   rule, not a decision]. Fragmented files would be refused and fall
   back to the review panel as today. Files whose `moov` follows their
   media need no temporary file, which bears on Q300.
2. **HEIC and AVIF.** A stripped original, kept at full resolution with
   its coded data unchanged, instead of ffmpeg's decode and kyubi's
   re-encode. This removes D52's temporary file and ffmpeg, but it is an
   "original quality" result: if the owner wants HEIC and AVIF
   downscaled and re-encoded by default, a decoder is still needed, and
   this stripper only serves the original-quality choice and the
   no-ffmpeg case.
3. **WebM and Matroska.** Today left as they are; the stripper would
   remove their tags, chapters, attachments and titles. In-block SEI of
   H.264 or HEVC in Matroska is not removed yet.
4. **Where it lives.** Hand-written, in `kyubi-core` under Verus, with
   the MP4 box and sample-table properties as the first island of proof
   and SEI and HEIF after. mp4-atom is not recommended: its HEIF round
   trip broke every file, and its keep list is whatever its types model.
   Vest is worth a separate evaluation if the owner will allow a second
   dependency or a vendored copy in `kyubi-core`.
5. **Before relying on it:** test on real files from current iPhone,
   Android and camera models (HEIC with depth and gain maps, QuickTime
   with Apple's timed metadata tracks, Samsung and Google MP4 with
   vendor boxes), each with a clear licence or made by the owner, and
   run the mutation loop for longer under a coverage-guided fuzzer.

Decisions this needs from the owner: whether HEIC and AVIF are sent as
stripped originals; whether video stripping moves from ffmpeg to kyubi's
own code (and so whether Tor accounts get it, and whether Q300 still
needs an answer); whether Matroska is stripped; and whether `kyubi-core`
may take Vest.
