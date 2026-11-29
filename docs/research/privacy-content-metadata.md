# Research: privacy, content-metadata (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Content-borne personal data in kyubi: findings and proposed defaults

Scope: personal data that leaves in what kyubi *sends*, not in how it
connects. Labels: **[V]** means I read it in a primary source (spec,
upstream source at the named tag, official docs, or the crates.io API).
**[S]** means it came from a search-result extract or a mirror. **[I]**
means inferred. Nothing was installed or run.

### 1. What matrix-sdk 0.20 does for kyubi

matrix-sdk 0.20 does no media processing, so every protection below is
kyubi's job.

- `attachment.rs` at `matrix-sdk-0.20.0` defines `AttachmentConfig`,
  `BaseImageInfo` and `Thumbnail` as plain data. They hold height,
  width, size, blurhash and `is_animated`. There is no EXIF removal,
  resizing, re-encoding, blurhash or waveform generation. The caller
  supplies the thumbnail and blurhash [V]. The SDK issue asking for EXIF
  stripping (matrix-rust-sdk #2325) is still open [S].
- The `make_media_type!` macro behaves as follows [V]:
  - with a caption, `body` is the caption and `filename` is the given
    name;
  - without one, `body` is the filename and `filename` is unset.
- Neither `Room::send_attachment` nor the send queue
  (`send_queue/upload.rs`) sends the filename with the upload. The
  queued `MediaUpload` request carries only the content type and a cache
  key [V].
- The send queue calls `debug!(filename, %content_type, ...)`, so the
  original filename reaches the SDK's debug logs [V]. kyubi's redactor
  does not cover file names.
- In matrix-sdk-ui's `Timeline::send_attachment`,
  `AttachmentSource::File(PathBuf)` takes the name from
  `path.file_name()`. `AttachmentSource::Data { bytes, filename }` takes
  the caller's name [V]. **Rule: kyubi only ever builds `Data`, with
  bytes the processing step has already produced.** A path-based source
  would skip both the filename policy and the stripping step.

What the spec requires [V, matrix-spec `main` schemas]:

- For `m.image`, `m.file`, `m.audio` and `m.video`, `body` is required.
- "If `filename` is not set or the value of both properties are
  identical, this is the filename of the original upload". Otherwise
  `body` is a caption (Matrix 1.10).
- For `m.location`, `body` is "A description of the location … or some
  kind of content description for accessibility e.g. 'location
  attachment'".

An empty body therefore does not fit media events. The answer there is a
neutral filename. "Empty or fixed" applies only to fallbacks the client
generates itself.

### 2. What other clients do

| Client | Behaviour | Evidence |
|---|---|---|
| Signal Desktop | Re-encodes every image through a canvas. Orientation comes from `blueimp-load-image` with `orientation: true`. Commit 9563644 (2023-04-25) removed the "return the original blob if there is no EXIF" path. Larger images become JPEG at fixed quality levels | [V] upstream `.patch`, as of 2023. `ts/util/scaleImageToLevel.ts` returns 404 on `main` today, so current behaviour is unverified |
| Element Web/Desktop | Uploads the original bytes, and `body` is the local file name. Issue #4426, "Options to strip EXIF metadata from media uploads" (opened 2017), is still **open** (last activity 2026-02-22). Voice messages use the fixed English literals `"Voice message"` and `"Voice message.ogg"`, with no `_t()` | #4426 [S]; voice body [V] on `develop` (`apps/web/src/utils/createVoiceMessageContent.ts`) |
| matrix-js-sdk | The location fallback is fixed English with a UTC ISO time: `"[User] Location \"desc\" geo:… at (source: toISOString())"` | [V] `content-helpers.ts` on `develop` |
| Element X Android | `removeSensitiveImageMetadata` nulls the GPS IFD and every GPS tag, `UserComment` and `ImageDescription`, for images sent as *media*. Images sent as *files* are left as they are. Make, model, date and serial number are kept | [V] commit f7861ac (2024-11-04) |
| Element X Android, video | PR #6224 (2026-02-18) found that "Media3 Transformer purposefully keeps all metadata from the original video unless instructed otherwise". Stripping had only seemed to work because the system picker already did it | [S] |
| Element X iOS | Strips location data and checks every image for a location in original quality. HDR gain maps are kept (26.10.6) | [S] release notes |
| FluffyChat | Issue #2279, "Strip EXIF from images", is open. Voice files are named `voice_message_<millisecondsSinceEpoch>.<ext>` (as of 2026-03-22), which shows the recording instant | [S] mirror |

Lessons for kyubi:

- Partial tag deny-lists (Element X Android) leave camera identity and
  timestamps behind.
- A "send as file" path that bypasses stripping is the usual hole, and
  users do not see it (element-android #3539) [S].
- Transcoding does not imply stripping (Element X Android #6224).

### 3. Images

What leaks:

- **EXIF**: GPS, plus `Make`/`Model` (0x010f/0x0110), `BodySerialNumber`
  0xa431, `LensSerialNumber` 0xa435, `CameraOwnerName` 0xa430,
  `ImageUniqueID` 0xa420, `Software`, `HostComputer`, `Artist`,
  `UserComment` and MakerNotes 0x927c [V, ExifTool tag table].
- **Timezone in EXIF**:
  `OffsetTime`/`OffsetTimeOriginal`/`OffsetTimeDigitized`
  (0x9010–0x9012) state the offset outright [V].
- **The IFD1 thumbnail** (0x0201/0x0202) [V]. It can show the image
  before a crop if an editor did not regenerate it [I].
- **Other containers**: XMP, IPTC (APP13), and ICC profiles, which can
  identify a device [I].
- **PNG**: `tEXt`/`zTXt`/`iTXt` (XMP lives in `iTXt`), `eXIf`, `tIME`
  ("the time when the PNG image was last modified"), `iCCP` and `pHYs`
  [V, PNG 3rd ed., W3C Rec 2025-06-24]. A HiDPI `pHYs` value suggests a
  Retina Mac [I].
- **WebP**: RIFF `EXIF`, `XMP` and `ICCP` chunks. **HEIC/AVIF**: Exif
  and XMP items located through `iinf`/`iloc` [I].
- **Data after EOI**: MPF secondary images and Android motion-photo MP4s
  are appended after the JPEG EOI [I].
- **Pixel dimensions**: these reveal the sensor class, for example
  4032×3024 [I].

**`image` crate (0.25.10, 2026-03-10; 0.25.7 and 0.25.3 yanked; no
0.26)** [V]:

- `DynamicImage` carries no metadata, so decoding and re-encoding drops
  EXIF, XMP, IPTC, ICC and PNG text.
- `ImageDecoder` exposes `icc_profile()`, `exif_metadata()`,
  `xmp_metadata()`, `iptc_metadata()` and `orientation()`.
- Orientation is **not** applied automatically. Read
  `decoder.orientation()` and call `DynamicImage::apply_orientation`.
- Encoders write metadata only if told to: `set_icc_profile` and
  `set_exif_metadata` exist, and `JpegEncoder` writes ICC as APP2 and
  EXIF as APP1.
- `JpegEncoder::new` uses quality 75 and always writes a JFIF APP0. On
  subsampling, the doc comment says 4:2:2 but the code builds every
  component 1×1. A summariser flagged the conflict and I did not settle
  it.
- `WebPEncoder` is "lossless only". Re-encoding a lossy WebP inflates
  it, so WebP input should be re-encoded as JPEG, or as PNG when it has
  alpha.
- `moxcms ^0.8` is a required dependency (moxcms itself is at 0.9.2,
  2026-11-07).
- `AnimationDecoder` is implemented by `GifDecoder`, `ApngDecoder` and
  `WebPDecoder`.
- AVIF decoding needs `avif-native` (dav1d, C). The crate has no HEIC
  decoder.
- GPUI already depends on `image` (`research/rust-libraries.md`), so
  kyubi gets the version GPUI's graph resolves.

**Re-encode pipeline (proposed default):**

1. Sniff the type from the bytes, never from the extension.
2. Decode with `Limits` set.
3. Apply the orientation.
4. Convert an embedded ICC profile to sRGB with moxcms. Drop the
   profile, or embed only kyubi's own canonical sRGB or Display P3
   profile [I].
5. Downscale to a long edge of 2048 px, unless the user picks "original
   size".
6. Encode JPEG, or PNG when there is alpha.
7. Re-parse the output with a parser independent of the writer:
   `kamadak-exif` 0.6.2 (2026-11-05, BSD-2) or `nom-exif` 3.8.0
   (2026-09-07; licence field "non-standard", check before use).
8. Issue the send permit only if the inventory is empty (section 7).

A side effect is that kyubi's fixed quantization tables mark images as
sent from kyubi. Signal and Element share this property [I].

**"Original quality" path, without re-encoding:** this uses `img-parts`
0.4.2 (2026-11-03, MIT/Apache-2.0; JPEG, PNG and RIFF/WebP only, no GIF,
HEIF or TIFF) [V]. It must be an **allow-list**:

- **JPEG**: keep SOI, DQT, DHT, DAC, DRI, SOFn, SOS and the
  entropy-coded data. Keep APP14 "Adobe", which sets the colour
  transform for CMYK/YCCK [I]. Drop APP0–APP13 and APP15, including
  Exif, XMP, Extended XMP, MPF, IPTC and Ducky, and drop COM.
  **Truncate after the first EOI.** img-parts parses only up to the
  first SOS and keeps "any following scans, the EOI marker and anything
  after it" [V]. Used naively, it would ship motion-photo video and MPF
  images untouched.
- **PNG**: keep IHDR, PLTE, IDAT, IEND, tRNS, sRGB, gAMA, cHRM and cICP,
  plus acTL, fcTL and fdAT for APNG. Drop text chunks, eXIf, tIME, iCCP
  (after conversion) and pHYs.
- **WebP**: keep VP8, VP8L, VP8X, ALPH, ANIM and ANMF. Drop EXIF, XMP
  and ICCP. Whether img-parts clears the VP8X flag bits is undocumented,
  so kyubi rewrites the flags itself (open question).
- **Orientation**: segment removal cannot rotate. If the orientation tag
  is not 1, either re-encode or insert a synthetic EXIF block of kyubi's
  own that holds only `Orientation`. Each of the 8 values maps to a
  constant byte string, so this is a core table.
  **Recommendation: use the synthetic block on this path.**
- **Do not use `little_exif`** (0.6.23, 2026-01-13): `new_from_vec`
  documents that "unsupported types currently panic", it is
  EXIF-centric, and its clear functions are undocumented [V].

**Animated images:** GIF has no segment-level stripper among the crates
evaluated. Re-encoding through `image` (`GifDecoder` frames into
`GifEncoder`) re-quantizes the palette. A small block filter of kyubi's
own is feasible: keep NETSCAPE2.0, drop comment and XMP application
extensions [I]. APNG and animated WebP: use the allow-lists above.
Re-encoding them would lose the animation, because `image` has no APNG
or animated-WebP encoder [I].

**HEIC/AVIF:** by default kyubi offers to convert the image to JPEG
through an optional decoder, or to send it as a file after a warning.
The decoder options are `libheif-rs` 3.0.0 (2026-08-18, a C dependency),
dav1d, or the platform's WIC/ImageIO codecs [I].

**Thumbnails and blurhash** are always computed from the processed,
oriented sRGB pixels, never from the embedded EXIF thumbnail. Crates:
`blurhash` 0.2.3 (2024-07-23, maintained by whisperfish). The thumbnail
goes through the same encoder.

**Clipboard:** GPUI's `ClipboardEntry` is `String`,
`Image { format, bytes, id }` or `ExternalPaths` [V, gpui-pre 0.3.14
docs]. Pasted image bytes may be a source app's original file and must
take the full pipeline [I]. Pasted paths follow the filename policy.

### 4. Video, audio, documents, archives

**Video:**

- What leaks: QuickTime `©xyz` (GPSCoordinates); `mdta` keys
  `location.ISO6709`, `make`, `model`, `software` and `creationdate`;
  the `©too` encoder [V, ExifTool]; `mvhd`/`tkhd`/`mdhd` times [I]; x264
  option strings in SEI [I].
- Crates: no pure-Rust stripper that works end to end was found.
  `mp4-atom` 0.17.1 (2026-11-04) models `Udta`, `Meta`, `Keys`, `Ilst`,
  `Mvhd` and `Iloc`, but how it handles unknown atoms is undocumented
  [V]. Chunk offsets also have to be fixed after `moov` shrinks [I]. A
  kyubi-owned rewriter is therefore an open question, not a
  recommendation.
- Inventory: `nom-exif` reads MOV/MP4 metadata, so the review panel can
  show what a video contains.
- **Default: videos are sent unmodified only after explicit
  confirmation, with the panel listing what was found.**

**ffmpeg as an optional external tool falls under the IP-leak rule
first.** ffmpeg is a network client, and "All protocols are allowed by
default" [V]. A crafted "video" can be probed as a playlist that fetches
remote URLs [I]. A process outside `kyubi-net` would break boundary 3
and D6 for Tor accounts. Preconditions:

- input over stdin;
- `-protocol_whitelist pipe` (or `file`), documented as a ","-separated
  allow-list [V], and `-format_whitelist mov,mp4` [V];
- `-map_metadata -1` ("disables automatic copying" [V]; whether
  stream-level metadata goes too is unverified), `-map_chapters -1`,
  `-c copy`, and `-fflags +bitexact` ("Only write platform-, build- and
  time-independent data" [V]);
- re-verification of the output with kyubi's own parser;
- not offered to `tor` and `tor-external` accounts until a test shows
  the whitelist holds against crafted input, or until ffmpeg runs
  without a network (for example in an unshared network namespace on
  Linux) [I].

**Audio:**

- `lofty` 0.25.5 (2026-10-25, MIT/Apache) removes ID3v1/v2, APE, Vorbis
  comments, MP4 `ilst`, RIFF INFO and AIFF text through
  `TagType::remove_from(&mut impl FileLike)` [V].
- It does not cover MP4 `udta`/`mdta`, and the Vorbis vendor string
  probably survives [I].
- Voice messages are recorded by kyubi, so kyubi controls them: no tags,
  a fixed vendor string, the name `voice-message.ogg`, and the body
  `Voice message`.

**Documents and archives:** detect and warn, do not rewrite.

- PDF: the Info dictionary (Author, Creator, Producer, and dates in
  `D:…+01'00'` form) and XMP; incremental updates keep earlier revisions
  [I]. `lopdf` 0.47.0 (2026-11-04) can read them.
- OOXML: `docProps/core.xml` and `app.xml` (creator, lastModifiedBy,
  Company, TotalTime), plus tracked-change authors [I].
- ZIP: times are "standard MS-DOS format" [V]. They are local time in
  practice [I], so set beside the UTC extended timestamp in 0x5455 they
  give the timezone offset. The Info-ZIP extra field 0x7875 carries
  UID/GID [V, APPNOTE 6.3.10]. tar headers carry user and group names
  [I].
- `zip` 9.9.0 (2026-11-28) can read archive entries for the inventory.

### 5. Filenames and bodies

Original names leak in several ways [I]:

- local time in names such as `IMG_20261128_143012.jpg` and
  `Screenshot 2026-11-28 143012.png`; set beside `origin_server_ts`,
  this gives the timezone;
- UI language, for example "Bildschirmfoto";
- device usage counters such as `DSC_0412`;
- the app a file came from, such as "WhatsApp Image …".

**Default:** the core generates the name from the processed type alone:
`image.jpg`, `image.png`, `video.mp4`, `audio.ogg`, `voice-message.ogg`,
or `file.<ext>`. The extension comes from a fixed allow-list keyed by
the sniffed MIME type, and `file.bin` is the fallback. With a caption,
`body` is the caption and `filename` is the neutral name. Without one,
`body` is the neutral name. "Keep original name" is a per-send checkbox
plus a setting. The kept name is shown in the panel and still goes
through the `debug!` log path noted above.

### 6. Language and timezone in generated text

- **Fallback language:** every string kyubi generates is a fixed English
  constant from one table in `kyubi-core`, whatever the UI language.
  That covers `Voice message`, `Location`, `location attachment`, poll
  fallbacks (the question plus `1. answer`, and `The poll has ended`)
  and `image`. Generated text never contains a locale-formatted date.
  Where a time is unavoidable it is UTC ISO 8601, as matrix-js-sdk does.
- **Location precision:** rounding the geo URI is a separate question.
- **`m.tz`:** the owner asks for "never send m.tz". The current docs
  disagree. `privacy-and-security.md` has an opt-in
  `privacy.profile.publish_timezone` (merge `replace`), while
  `features-and-mscs.md` line 1142 says `tighten-only`.
  **Recommendation: make it "Fixed: never published", with no setting**,
  enforced by a core gate that refuses `set_profile_field` for `m.tz`
  and `us.tcpip.msc4175`. If the account already has `m.tz` set by
  another client, kyubi shows a notice and offers
  `delete_profile_field`.
- **Delayed events:** MSC4140 was merged as an MSC in Sept–Oct 2026, and
  its spec PR is pending [S]. Sending at a scheduled local-clock time
  reveals the timezone. A future "send later" feature should take
  relative delays and add jitter [I].
- **Activity patterns** (daily rhythm) are out of scope. D11's jitter
  does not hide them.

### 7. Pre-send review panel, and the core/shell split

Opening an attachment runs the processing step and shows a panel before
anything is uploaded. For each attachment it lists:

- the sending account, and whether the room is encrypted (in an
  unencrypted room the homeserver and federation see the media);
- the outbound filename, `body`, MIME type, dimensions, size and
  duration;
- the thumbnail and blurhash it generated;
- what it removed, and what remains that kyubi cannot remove.

Every element is keyboard-reachable. Confirming sends; one key toggles
"original quality" or "keep name".

| Decision, in `kyubi-core` (D15) | Shell work |
|---|---|
| `classify(inventory) -> Action` (strip, re-encode, ask, refuse) from a plain-data inventory of segments and tags | Parsing formats into that inventory (img-parts, kamadak-exif or nom-exif, lofty, zip, lopdf) |
| Segment allow-list `keep(kind) -> bool` over the parsed list | Byte splicing, EOI truncation, VP8X rewriting |
| Neutral-name generator. Proof: every output is in the finite set {stems} × {extensions}, is ASCII `[a-z.-]`, and takes no input from the original name (the device-name proof pattern) | MIME sniffing |
| `body`/`filename` choice from (caption, keep-name flag, neutral name, original name) | Building `AttachmentSource::Data` and `AttachmentConfig` |
| Fallback-text table. Proof: output is a table constant concatenated with user-supplied fields only | Rendering the panel |
| Orientation into a transform, and the 8 synthetic EXIF byte strings | Decoding, resizing, colour management, encoding, blurhash |
| **Send permit:** a capability token issued only when the post-processing inventory, re-parsed independently, is clean, or the user confirmed an "unclean" item explicitly | ffmpeg spawn and clipboard access |
| `m.tz` profile-write gate | Profile API calls |

### 8. Proposed defaults (provisional keys)

| Key | Default | Max scope | Merge | Status |
|---|---|---|---|---|
| `privacy.attachments.strip` | `true` (re-encode images, apply orientation, convert to sRGB) | room | replace\* | P |
| `privacy.attachments.original_quality` | `false`; `true` uses the segment allow-list, never raw bytes | room | replace\* | P |
| `privacy.attachments.max_dimension` | `2048` | application | replace | P |
| `privacy.attachments.keep_filenames` | `false` (neutral names) | room | replace\* | P |
| `privacy.attachments.unstrippable` | `ask`; values `ask`, `refuse` | room | tighten-only | P |
| `privacy.attachments.review` | `always`; values `always`, `when_unclean` | application | replace | P |
| `privacy.attachments.ffmpeg_path` | none; not used for Tor policies (precondition above) | application | replace | P |
| Fixed: thumbnails and blurhash | Computed from processed pixels only | n/a | n/a | P |
| Fixed: attachment source | `AttachmentSource::Data` only; `File(path)` is banned by review and a wrapper API | n/a | n/a | P |
| Fixed: generated fallback text | English constants from the core table; UTC when a time is needed | n/a | n/a | P |
| Fixed: `m.tz` | Never published; replaces `privacy.profile.publish_timezone` (owner to confirm) | n/a | n/a | P |

\* The same per-room opt-out problem as the existing \* rows: a
space-scope value must not loosen these.

## Key facts

- matrix-sdk 0.20 attachment.rs does no metadata stripping, resizing,
  re-encoding, blurhash or waveform generation; thumbnail and blurhash
  are caller-supplied (read-source-or-docs)
  <https://raw.githubusercontent.com/matrix-org/matrix-rust-sdk/matrix-sdk-0.20.0/crates/matrix-sdk/src/attachment.rs>
- make_media_type!: with caption, body=caption and filename=given name;
  without caption, body=filename and filename unset
  (read-source-or-docs) (source: matrix-rust-sdk matrix-sdk-0.20.0
  crates/matrix-sdk/src/room/mod.rs)
- Send queue MediaUpload request carries content_type and cache_key, not
  the filename; send_attachment_impl logs debug!(filename, ...)
  (read-source-or-docs) (source: matrix-rust-sdk matrix-sdk-0.20.0
  crates/matrix-sdk/src/send_queue/upload.rs)
- matrix-sdk-ui Timeline AttachmentSource::File(PathBuf) derives the
  filename from path.file_name(); AttachmentSource::Data takes caller
  bytes and filename (read-source-or-docs) (source: matrix-rust-sdk
  matrix-sdk-ui-0.20.0 crates/matrix-sdk-ui/src/timeline/mod.rs)
- Spec: body is required for m.image/m.file/m.audio; if filename is
  unset or identical, body is the original upload's filename; otherwise
  a caption (Matrix 1.10). m.location body is a description or e.g.
  'location attachment' (read-source-or-docs) (source: matrix-spec main
  data/event-schemas/schema/m.room.message$m.image.yaml, $m.file.yaml,
  $m.audio.yaml, $m.location.yaml)
- image 0.25.10 (2026-03-10) is the newest; 0.25.7 and 0.25.3 are
  yanked; it depends non-optionally on moxcms ^0.8; dav1d and mp4parse
  are optional (avif-native) (read-source-or-docs) (source: crates.io
  API /crates/image and /crates/image/0.25.10/dependencies)
- image ImageDecoder exposes icc_profile, exif_metadata, xmp_metadata,
  iptc_metadata, orientation; orientation must be applied by the caller
  via DynamicImage::apply_orientation (read-source-or-docs)
  <<https://docs.rs/image/0.25.10/image/trait.ImageDecoder.html> and
  enum.DynamicImage.html>
- image JpegEncoder::new uses quality 75, always writes a JFIF APP0, and
  implements set_icc_profile (APP2) and set_exif_metadata (APP1); its
  subsampling doc comment (4:2:2) disagrees with the code (1x1
  components), as flagged by a summariser (read-source-or-docs) (source:
  docs.rs/crate/image/0.25.10/source/src/codecs/jpeg/encoder.rs)
- image WebPEncoder supports lossless encoding only
  (read-source-or-docs)
  <https://docs.rs/image/0.25.10/image/codecs/webp/struct.WebPEncoder.html>
- AnimationDecoder implementors in image 0.25.10: WebPDecoder,
  ApngDecoder, GifDecoder (read-source-or-docs)
  <https://docs.rs/image/0.25.10/image/trait.AnimationDecoder.html>
- img-parts 0.4.2 (2026-11-03) supports JPEG, PNG and RIFF/WebP only;
  Jpeg parses segments up to the first SOS and keeps 'any following
  scans, the EOI marker and anything after it' (read-source-or-docs)
  (source: crates.io API; docs.rs img-parts 0.4.2 jpeg::Jpeg and
  src/jpeg/image.rs)
- little_exif 0.6.23 (2026-01-13): new_from_vec docs say unsupported
  types currently panic; clear_metadata is undocumented
  (read-source-or-docs)
  <https://docs.rs/little_exif/0.6.23/little_exif/metadata/struct.Metadata.html>
- lofty 0.25.5 (2026-10-25) TagType::remove_from removes Ape, Id3v1,
  Id3v2, Mp4Ilst, VorbisComments, RiffInfo and AiffText tags from a
  FileLike (read-source-or-docs)
  <https://docs.rs/lofty/0.25.5/lofty/tag/enum.TagType.html>
- Crate versions per the crates.io API on 2026-11-28: kamadak-exif 0.6.2
  (2026-11-05, BSD-2-Clause), nom-exif 3.8.0 (2026-09-07, licence
  non-standard), mp4-atom 0.17.1 (2026-11-04), mp4ameta 0.13.0
  (2025-05-29), blurhash 0.2.3 (2024-07-23), moxcms 0.9.2 (2026-11-07),
  lopdf 0.47.0 (2026-11-04), zip 9.9.0 (2026-11-28), oxipng 10.2.1
  (2026-09-02), libheif-rs 3.0.0 (2026-08-18) (read-source-or-docs)
  <crates.io API /api/v1/crates/<name>>
- Signal Desktop commit 9563644 (2023-04-25) made scaleImageToLevel
  always re-encode images through canvas; the current file path returns
  404 on main (read-source-or-docs)
  <https://github.com/signalapp/Signal-Desktop/commit/95636445250294bec078e6afdd0c5163b6341347.patch>
- Element X Android removeSensitiveImageMetadata nulls the GPS IFD
  pointer, every GPS tag, UserComment and ImageDescription; images sent
  as files are left as they are (read-source-or-docs)
  <<https://github.com/element-hq/element-x-android/commit/f7861acd7fe087153084d2ed0998e52e85ab1b1e.patch>;
  PR #3781>
- Element Web voice messages use the hard-coded English literals 'Voice
  message' and 'Voice message.ogg', not wrapped in _t()
  (read-source-or-docs)
  <https://raw.githubusercontent.com/element-hq/element-web/develop/apps/web/src/utils/createVoiceMessageContent.ts>
- Element Web issue #4426 (EXIF stripping) is open, last updated
  2026-02-22 (search-snippet-only)
  <https://github.com/element-hq/element-web/issues/4426>
- Element X Android PR #6224 (2026-02-18): Media3 Transformer keeps all
  video metadata unless instructed otherwise (search-snippet-only)
  <https://github.com/element-hq/element-x-android/pull/6224>
- Element X iOS 26.10.6 release notes: HDR gain maps are kept when
  stripping location data; every image is checked for a location in
  original quality (search-snippet-only)
  <https://github.com/element-hq/element-x-ios/releases>
- FluffyChat voice messages are named
  voice_message_<millisecondsSinceEpoch>.<ext> (commit of 2026-03-22);
  FluffyChat issue #2279 (Strip EXIF) is open (search-snippet-only)
  (source: FluffyChat mirror commit 8d66130687;
  github.com/krille-chan/fluffychat/issues/2279)
- matrix-js-sdk location fallback text is fixed English with a UTC ISO
  time: '[User] Location "desc" geo:… at (source: toISOString())'
  (read-source-or-docs)
  <https://raw.githubusercontent.com/matrix-org/matrix-js-sdk/develop/src/content-helpers.ts>
- EXIF OffsetTime, OffsetTimeOriginal and OffsetTimeDigitized
  (0x9010-0x9012) record timezone offsets; BodySerialNumber 0xa431,
  LensSerialNumber 0xa435, CameraOwnerName 0xa430, ImageUniqueID 0xa420;
  the IFD1 thumbnail is at 0x0201/0x0202 (read-source-or-docs)
  <https://exiftool.org/TagNames/EXIF.html>
- PNG 3rd edition (W3C Rec 2025-06-24) defines the tEXt/zTXt/iTXt, eXIf,
  tIME (last-modification time), iCCP, cICP and APNG chunks
  (read-source-or-docs) <https://www.w3.org/TR/png-3/>
- ffmpeg allows all protocols by default; protocol_whitelist and
  format_whitelist are ','-separated allow-lists; -map_metadata with a
  negative index disables automatic copying; -fflags bitexact writes
  only platform-, build- and time-independent data (read-source-or-docs)
  <<https://ffmpeg.org/ffmpeg-protocols.html>, ffmpeg-formats.html,
  ffmpeg.html>
- GPUI ClipboardEntry variants are String, Image (format, bytes, id) and
  ExternalPaths (read-source-or-docs)
  <https://docs.rs/gpui-pre/0.3.14/gpui/enum.ClipboardEntry.html>
- MSC4140 delayed events was merged as an MSC (TWIM 2026-10-02); its
  spec PR is still missing (search-snippet-only) (source: matrix.org
  TWIM 2026-10-02; element-hq/synapse issue #20254)
- kyubi docs disagree on m.tz: privacy-and-security.md has opt-in
  privacy.profile.publish_timezone with merge replace, while
  features-and-mscs.md line 1142 says publishing is tighten-only
  (read-source-or-docs) (source: a local scratch path lines 761-763 and
  1110; a local scratch path line 1142)
- Re-encoding with the image crate drops all metadata, because
  DynamicImage carries none and encoders write ICC or EXIF only when
  told to (inferred) (source: image 0.25.10 docs (DynamicImage,
  ImageEncoder))
- Archive and video timestamps (ZIP MS-DOS local times beside the 0x5455
  UTC timestamp, QuickTime creationdate) and local-time screenshot names
  reveal the timezone when compared with origin_server_ts (inferred)
  (source: APPNOTE 6.3.10 (MS-DOS format); general knowledge)

## Open questions

- Does img-parts 0.4.2 update the WebP VP8X flag bits on set_exif and
  set_icc_profile and on chunk removal, or must kyubi rewrite VP8X
  itself?
- How does mp4-atom 0.17.1 handle unknown atoms (preserved, skipped,
  rejected), and can it rewrite moov while fixing stco/co64 offsets?
  This decides whether a kyubi-owned MP4 metadata rewriter is feasible.
- Do ffmpeg's -protocol_whitelist pipe and -format_whitelist actually
  stop all network access on crafted input (for example an HLS playlist
  disguised as MP4)? Until a test shows they do, ffmpeg must not run for
  Tor accounts.
- Does ffmpeg's -map_metadata -1 also drop stream-level metadata, or
  does it need -map_metadata:s -1 as well? Does -fflags +bitexact zero
  mvhd/tkhd creation times?
- What chroma subsampling does image 0.25.10's JpegEncoder actually
  produce (the doc comment and the code disagree)?
- Owner decision: should m.tz become 'Fixed: never published' (no
  setting), superseding privacy.profile.publish_timezone? The docs
  currently disagree between replace and tighten-only.
- Which HEIC/AVIF decode route, if any: libheif-rs (C, LGPL libheif),
  dav1d via image's avif-native, platform codecs (WIC/ImageIO), or
  refuse-as-image by default?
- What should the default image long-edge cap be (2048 is proposed), and
  should original pixel dimensions ever be kept outside 'original
  quality'?
- Should kyubi keep or embed an ICC profile (for example canonical
  Display P3 for wide-gamut photos) or always convert to sRGB? Which
  moxcms version, given image pins ^0.8 and 0.9.2 is current?
- Since matrix-sdk debug-logs the filename in send_queue/upload.rs,
  should kyubi filter that event or rely on neutral names, given kept
  original names reach logs?
- How can AttachmentSource::File be banned mechanically? clippy
  disallowed-methods cannot ban enum-variant construction or the blanket
  From<Into<PathBuf>>, so a wrapper API plus review may be the only
  option.
- Is Signal Desktop's current behaviour unchanged since 2023?
  scaleImageToLevel.ts moved or was renamed on main.
- Should location sharing round the geo URI precision by default, and
  should the location body be 'Location' or the spec's example 'location
  attachment'?
