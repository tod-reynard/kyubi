# AT report: component 17, attachment decisions

Commit 62a688f1. Nothing was built or run. The findings are numbered
AT-1 to AT-12 as the brief asks; they are headed "Finding AT-n", and any
other AT-n is a property of verification.md.

## Covered

- `attachment.rs`: `neutral_name`, `outbound_name`, `body_and_filename`,
  `attachment_permit`, `generated_text`,
  `AttachmentPermit::{acct, dest, item, name, body, filename}` and its
  type invariant.
- `attachment/action.rs`: `attachment_action`.
- `attachment/keep.rs`: `jpeg_verdict`, `png_verdict`, `webp_verdict`,
  `gif_verdict`, `kept_places`, `webp_flags`.
- `attachment/orient.rs`: `orientation_transform`, `orientation_exif`,
  `orientation_block`, `orientation_of_block`.
- `attachment/encode.rs`: `scaled_size`, `image_encoding`, `encoded_as`.
- `attachment/found.rs`: `jpeg_benign`, `found_places`.
- `attachment/saved.rs`: `saved_name`.

Not covered: no public function was left out. Callers read:
`kyubi-media` (all but `ffmpeg.rs`), `kyubi-matrix`
`account/attachments.rs` and the parts of `actor.rs` and `polls.rs` that
call the core, `kyubi-ui` `workspace/attachment_review.rs`.
`saved_name`, `scaled_size`, `image_encoding`, `encoded_as`,
`jpeg_benign` and `found_places` have no caller outside tests.

Every function's result is pinned to its spec function by `==` or, for
the permit, by `<==>` and an equation for each field, so no finding
below needs a wrong body: each is about what the spec function says or
what it is fed.

## Findings

### Finding AT-1. WRONG. A video in which nothing was found is sent without a confirmation

- Functions: `attachment_action`
  (`crates/kyubi-core/src/attachment/action.rs:232`, `spec_unprocessed`
  at 110) and `attachment_permit`
  (`crates/kyubi-core/src/attachment.rs:913`,
  `spec_clean_or_confirmed`).
- Design: "A video always needs a confirmation (Q161)" and "AT-9, AT-10
  [...] change" (docs/architecture.md, D80, accepted). Also "sends a
  video unmodified only after the user confirms it in the review panel"
  (docs/privacy-and-security.md, Video, audio, documents and archives).
- Input: `mime: Some(Mp4)`, `strip: true`, `ffmpeg: false`,
  `unstrippable: Ask`, inventory `{ findings: [], parse_ok: true }`. The
  spec gives `AsIs`, and `attachment_permit` with `confirmed: []` gives
  `Ok`. The permit is told `upload.sniffed` and its spec never reads it
  for this. The design wants no permit without a confirmation.
- Shell: `kyubi-media`'s `video`
  (`crates/kyubi-media/src/inventory.rs:152`) adds no finding of its own
  for a video, so the gap is live: an MP4 whose tracks nom-exif reads
  without a tag shows "Nothing was found: ready to send".
- Confidence: high.
- Wrong body: none; the present body is the case.
- Known: yes. TODO.md "The owner's answers to Q138, Q140, Q161, ..."
  (3416), and Q295: AT-30 and AT-31 are frozen on a branch, not on
  master.

### Finding AT-2. WRONG (shell). A confirmation given before the findings are known counts for them

- Function: `attachment_permit`
  (`crates/kyubi-core/src/attachment.rs:913`), fed by
  `crates/kyubi-ui/src/workspace/attachment_review.rs:399` and `:440`.
- Design: "`policy` is `Ask` and every finding in it is among those the
  user confirmed for this item" (docs/verification.md, AT-6); "An item
  that is not clean needs its own explicit confirmation"
  (docs/privacy-and-security.md, The pre-send review panel).
- Input: the dialog is in `Stage::Preparing` (just opened, or after
  `alt-q`). `alt-c` toggles `draft.confirmed` with no look at the stage,
  so it becomes true while nothing is listed. The answer then arrives;
  `prepared` sets `Stage::Ready` and leaves `confirmed` true.
  `ctrl-enter` sends every finding ID of a list the user had not seen
  when they confirmed, and the core issues the permit. The dialog then
  reads "You confirmed sending what was found". Only `prepare_review`
  (`:292`) resets the flag, before the answer.
- The contract cannot catch this: IDs count from 0 in every inventory,
  and `confirmed: &[u64]` carries no item.
- Confidence: high for the path, from the code; not run.
- Wrong body: none (shell).
- Known: no. TODO.md "Attachments: what is left" says only that `alt-c`
  confirms all at once.

### Finding AT-3. WRONG (shell). A stripped audio file is called clean by the parser that stripped it

- Function: `attachment_permit`'s `inventory` argument, and
  `attachment_action`'s `Strip` for audio. Fed by
  `crates/kyubi-media/src/process.rs` (`strip`) and `inventory.rs:210`
  (`audio`), both `lofty`.
- Design: the send permit is "issued only when the independently
  re-parsed inventory is clean" (docs/privacy-and-security.md, Core and
  shell); for audio, "MP4 `udta` and the Vorbis vendor string may
  survive (inferred), so the panel lists what remains" (same file,
  Video, audio, documents and archives).
- Input: a WAV from a field recorder with a `bext` chunk (originator,
  date and time) or `iXML`. `lofty` 0.25.5 skips every RIFF chunk but
  `fmt `, `fact`, `data`, `LIST`/`INFO` and `ID3` (`iff/wav/read.rs`,
  the `_ => {}` arm). The strip leaves the chunk in, the re-parse does
  not see it, and the inventory is `{ findings: [], parse_ok: true }`: a
  permit with no question. An M4A voice memo likewise keeps its `mvhd`
  creation time, which `lofty` reads and throws away
  (`mp4/properties.rs:390`). The design wants what remains listed.
- The Vorbis vendor string is listed: `lofty` gives it back as
  `EncoderSoftware`.
- Confidence: high for WAV and `mvhd` (library source read); the rest of
  `udta` was not traced.
- Wrong body: none (shell).
- Known: no. TODO.md's review item (line 79) lists which audio items
  count as which kind, not that unread chunks pass; Q255 is another
  matter.

### Finding AT-4. WRONG (shell). An item whose parser reads only part of it is reported as fully parsed with nothing found

- Function: `attachment_action` (`action.rs:232`), `AsIs`, and the
  permit. Fed by `exif_only` (`inventory.rs:140`), `pdf` (`:260`) and
  `archive` (`:294`).
- Design: what leaks includes "HEIC and AVIF Exif and XMP items";
  without ffmpeg "the review panel lists the metadata found and offers
  to send the file as a plain file" (docs/privacy-and-security.md,
  Images). "Documents and archives are detected and warned about", and
  "incremental updates keep earlier revisions" (same file).
- Input: a HEIC with an XMP item holding a place and no `Exif` item.
  `kamadak-exif` 0.6.2 looks only for an item of type `Exif`
  (`isobmff.rs`, `parse_infe`) and answers `NotFound`, which `found`
  maps to `Nothing`. The inventory is empty with `parse_ok: true`, the
  action is `AsIs` and the permit needs no confirmation. This is today's
  path for every HEIC, since the actor gives no ffmpeg. A HEIC that has
  both is asked about for its EXIF kinds and the XMP is not listed.
- Same shape: a PDF whose last revision dropped its Info dictionary
  (`pdf`'s own comment says earlier revisions are not read); an Office
  file, listed as `Time` and `Embedded` for its ZIP entries with its
  author never named.
- The owner's reason for finding AT-1 ("none of kyubi's parsers sees
  everything a video can hold", Q161) holds for these types too, and no
  argument of the core says that a parse was partial.
- Confidence: high for HEIC; medium that the owner wants the PDF case
  asked.
- Wrong body: none (shell).
- Known: in part. TODO.md "Review what `kyubi-media`'s first code chose"
  (line 79) says a HEIC or AVIF with XMP and no EXIF is sent without a
  question. The PDF and Office cases: no.

### Finding AT-5. WRONG. `saved_name` keeps the sender's extension for a type without an entry

- Function: `saved_name`
  (`crates/kyubi-core/src/attachment/saved.rs:917`), `spec_extended` at
  379.
- Design: "The sender chooses an inbound file's name and extension, so
  "Save as" never takes them as given: The save dialog pre-fills a name
  whose extension comes from the same allow-list keyed by the sniffed
  MIME type that neutral names use" (docs/privacy-and-security.md, Saved
  files). That list's fallback is `file.bin`, and "Every other type has
  no entry and is sent as `file.bin`". verification.md's summary of the
  component says the name "takes its extension from the sniffed type".
- Input: `Sniffed { stem: File, mime: None }`, offered
  `holiday-photos.exe` or `photo.jpg.scr`. The spec gives the offered
  name unchanged. Read as written, the design wants an extension that
  does not come from the sender, so `holiday-photos.exe.bin`.
- The author lists this as a reading ("keeps any other extension it was
  offered with, `.exe` included"). The design's second sentence, that a
  shell-interpreted type is saved with `.bin`, only makes sense as an
  extra rule if the first left other unknown types alone, which supports
  the reading. The two sentences pull apart, and the owner's answer to
  Q162 settled the list, not this.
- Confidence: medium. Not live: nothing calls the function.
- Wrong body: none (reasoning on values).
- Known: no as a question or TODO item. It is only a reading in
  verification.md, "for the owner to confirm"; Q162 and Q296 do not ask
  it.

### Finding AT-6. DOUBT. What AT-25 tells the shell to report makes kyubi's own orientation block a finding

- Function: `found_places`
  (`crates/kyubi-core/src/attachment/found.rs:182`) and `jpeg_benign`
  (`:112`).
- Design: "kyubi inserts a synthetic EXIF block holding only
  `Orientation`" and "Issue the send permit only if that inventory is
  empty" (docs/privacy-and-security.md, Images). AT-17:
  `orientation_of_block` exists "so the re-parse of what kyubi wrote can
  tell its own block from a finding".
- Input: a portrait JPEG under original quality. The output's parts are
  the start of image, an APP1 with kyubi's 26-byte block, then coding
  segments. `jpeg_verdict(0xE1, ..)` is `Drop` and `jpeg_benign` is
  `false`, so `found_places` answers `[1]`. verification.md's "When the
  shell asks" has the shell report "a finding for each place
  `found_places` answers". Followed as written, the item is refused
  under `refuse` and asked about under `ask`. For PNG and WebP it
  "passes no flag for another format", with the same result.
- The shell today filters the block out itself (`inventory.rs`,
  `image`), by its own comparison between two core answers. The contract
  should either take that fact or say that the filter comes after.
  Passing it as a `benign` flag would not do: only the first flagged
  part passes, so a JPEG with a JFIF header and the block would still
  have a finding.
- Confidence: high that the two texts disagree; low that it ships, since
  the present code has the filter. `found_places` is not called yet.
- Wrong body: none.
- Known: no. Q297 and the TODO item for AT-24 and AT-25 (3543) do not
  mention the orientation block.

### Finding AT-7. DOUBT. A kept name keeps an extension the re-encode made false

- Function: `outbound_name` (`crates/kyubi-core/src/attachment.rs:821`),
  and through it `body_and_filename` and the permit.
- Design: "'Keep original name' is a per-send toggle"
  (docs/privacy-and-security.md, File names, bodies and generated text).
  It says nothing about the extension of a file whose format changed.
  D85 turns every opaque PNG, WebP and GIF into a JPEG.
- Input: `keep_name: true`, `encoded_as(Jpeg)`, original
  `screenshot.png` gives `screenshot.png` over JPEG bytes sent as
  `image/jpeg`; `IMG_1.HEIC` gives `IMG_1.HEIC`. A receiver that goes by
  the name opens it as the wrong type.
- Question for the owner: replace or append the sent type's extension
  for a kept name, as `saved_name` does inbound?
- Confidence: high for the value; the design is silent. Not live until
  the re-encode is built.
- Wrong body: none.
- Known: no.

### Finding AT-8. DOUBT. An animated AVIF or HEIC is re-encoded to one frame

- Function: `attachment_action` (`action.rs:232`), `spec_processing` at
  70: the `Converted` arm never reads `facts.animated`.
- Design: the Animated images paragraph names GIF, APNG and animated
  WebP only (docs/privacy-and-security.md). D52 has ffmpeg write "one
  frame of PNG". AT-9's reason for images is that "re-encoding would
  lose the animation".
- Input: `mime: Some(Avif)`, `animated: true`, `strip: true`,
  `ffmpeg: true`, `policy: Direct` gives `ReEncode`: the recipient gets
  a still picture, and nothing tells the user. The other outcome is the
  one for "no ffmpeg": ask.
- Shell: `animated` (`crates/kyubi-media/src/process.rs`) answers
  `false` for every AVIF and HEIC, including brand `avis`, which `sniff`
  accepts, so the core would not be told anyway.
- Confidence: high for the value; the design is silent. Not live: no
  ffmpeg is given yet.
- Wrong body: none.
- Known: no.

### Finding AT-9. DOUBT. `saved_name` appends a second extension to ordinary names

- Function: `saved_name` (`saved.rs:917`), `spec_extended` at 379.
- Design: the extension "comes from the same allow-list keyed by the
  sniffed MIME type" (docs/privacy-and-security.md, Saved files). It
  does not say what happens to another correct spelling or to a format
  inside a container.
- Inputs: JPEG bytes offered as `photo.jpeg` give `photo.jpeg.jpg`. An
  Office file starts with `PK\x03\x04`, which `sniff` reads as ZIP, so
  `report.docx` gives `report.docx.zip`, which opens as an archive. Any
  UTF-8 text gets `.txt`: `notes.md.txt`, `main.rs.txt`.
- The append is what keeps `x.lnk` with text in it safe, so a change
  needs a second list (accepted other extensions for a type), not a
  weaker rule.
- Confidence: high for the values; whether the owner minds is open. Not
  live.
- Wrong body: none.
- Known: in part. TODO.md (line 71) has the owner confirm that the name
  appends and never replaces; it names none of these cases.

### Finding AT-10. DOUBT. A kept APP14 segment or GIF loop extension may hold any bytes

- Functions: `jpeg_verdict`
  (`crates/kyubi-core/src/attachment/keep.rs:243`) and `gif_verdict`
  (`:336`).
- Design: "keep the coding segments and APP14 "Adobe"" and "keeps the
  loop extension and drops comment and other application extensions"
  (docs/privacy-and-security.md, Images). "removes metadata by
  allow-list, never by deny-list".
- Input: marker `0xEE` with data `Adobe` and then 60 KB of text is
  `Keep`; so is an application extension `NETSCAPE2.0` with further
  sub-blocks of text. Neither is written off as a finding, because a
  kept part never is, so the permit is issued unasked. The real Adobe
  segment is 12 bytes and the real loop block has one 3-byte sub-block.
  `jpeg_benign` (AT-24) does pin its header to exactly 14 bytes for this
  reason.
- `GifBlock` gives the core no length to judge by, so a fix adds a fact
  there. The author lists the APP14 half as a reading; for both, "the
  bytes of a kept part hold what its name says" is under Not proved.
- Confidence: high for the values; low that a common program writes such
  parts.
- Wrong body: none.
- Known: no as a question or TODO item (the APP14 half is a reading in
  verification.md).

### Finding AT-11. DOUBT (shell). "Offered as a plain file" is sent as an image

- Function: `neutral_name` through `Sniffed.stem`, fed by
  `crates/kyubi-media/src/sniff.rs` (`stem_of`).
- Design: without ffmpeg "the image is offered as a plain file"
  (docs/architecture.md, D51; the same in docs/privacy-and-security.md).
- Input: a HEIC left as it is. `stem_of` gives `Stem::Image`, so the
  name is `image.heic` and the declared type `image/heic`, which makes
  it an image message. `file.heic` is in AT-1's set and would be the
  plain file. The core takes the stem as a fact and has no way to know
  the item was left as it is.
- Confidence: medium; "plain file" may only mean "unprocessed".
- Wrong body: none (shell).
- Known: no.

### Finding AT-12. WRONG (shell). A type without a parser is refused, where the owner wants it asked about

- Function: `attachment_action`'s and `attachment_permit`'s `inventory`,
  fed by `inventory` (`crates/kyubi-media/src/inventory.rs:66`).
- Design: "A type kyubi has no parser for is a parsed item with an
  `Unknown` finding the user may confirm (Q186)" (docs/architecture.md,
  D80, accepted).
- Input: a WebM clip or a `.tar` gives `parse_ok: false`, so `Refuse`
  and `ParseFailed` under either setting. The design wants `Ask` under
  `ask`. It fails closed. The module's doc comment still calls Q186
  open.
- Confidence: high.
- Wrong body: none (shell).
- Known: yes. Q186 (answered) and TODO.md "The owner's answers to Q138,
  ..." (3416).

## Considered and dropped

- AT-1: `Sniffed { stem, mime }` pairs that make no sense (`image.mp4`):
  stated in the rule, harmless.
- AT-4: a caption of spaces only is a caption, and a kept name of spaces
  only is kept. The design says "empty"; silent on blanks.
- AT-5: the poll fallback matches matrix-sdk-ffi's `fallback_text` at
  the tag (fetched). An answer that holds a line break can imitate a
  further answer, as it can there.
- AT-5: the poll end's text is D80's and waits on Q298.
- AT-6: two findings with one ID are confirmed together. `kyubi-media`
  numbers them apart, so it does not arise.
- AT-7: a voice message's `body` should be `Voice message`, and the
  permit gives `voice-message.ogg` without a caption. The caller can
  pass the text as the caption; nothing records voice messages yet.
- AT-9: an item whose parse failed is still stripped through ffmpeg,
  though `attachment_action`'s comment says "Nothing is stripped whose
  parse failed". verification.md says "by kyubi's own code"; the comment
  is loose, the re-parse decides.
- AT-9: ffmpeg may run for a `proxy` account and would not use the
  proxy. The design names the two Tor policies only. Silent; worth the
  owner's eye when ffmpeg is switched on.
- AT-9: an animated image whose EXIF alone cannot be read is refused,
  though a strip would drop the EXIF. Fails closed.
- AT-9: an unreadable still image with original quality asked for is
  re-encoded at full size. Step 5 exempts original quality.
- AT-11: the marker list and the codes agree with T.81 as recalled.
- AT-12: `mDCV` and `cLLI`, colour chunks of PNG's third edition, are
  dropped. An allow-list may drop them; HDR images lose a hint.
- AT-12: `cHRM` and `gAMA` can hint at a monitor. The design keeps the
  colour chunks.
- AT-13: `VP8X`'s three reserved bytes after the flags are not cleared.
  Too small to matter, and the design speaks of the flags.
- AT-14: dropping a plain text extension can leave its graphic control
  extension to the next image. Rare.
- AT-16, AT-17: 5 is the transpose and 7 the transverse, matching
  `image`'s names; the block's bytes are a valid TIFF directory.
- AT-19, AT-26: `.scr`, `.cpl`, `.hta` and others are not on the list.
  The owner fixed the list in Q162; see finding AT-5 for the wider
  question.
- AT-27 to AT-29: the replacements, marks, `COM0`, the 240 bytes and the
  16-byte extension are Q296. A cut can drop `.searchconnector-ms` (19
  bytes); the result is no longer a shell type, so it is safe.
- AT-20, AT-21: half up, at least 1, both orientations and the refusals
  hold on the values tried; `lemma_at21_the_rounding` gives uniqueness.
- AT-32: the meaning of "transparent" is Q305.
- AT-24, AT-25: the list of one benign part is Q297. `found_places` is
  exact.
- The JFIF finding with stripping off, and the missing re-encode, are
  D80 and D85 work not yet in the shell; both fail closed.
- Files with no finding of their own: `orient.rs`, `encode.rs`.
