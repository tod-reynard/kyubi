# Playing videos

A plan for videos and sounds that play inside Kyubi, written on
2026-12-25 and **built on 2026-12-26** but for its last step and what
Q1140 and Q1141 leave open. What the player does is described in
[ui-and-keyboard.md](../ui-and-keyboard.md#videos-in-the-viewer); what
is left is in [TODO.md](../../TODO.md). The owner had decided: videos
play in Kyubi on every system through a bundled library, rare and
damaged files included, streamed in memory with nothing unencrypted on
disk ([Q354](../open-questions.md#for-the-user)), and decoded in a
locked-down process ([D841](../architecture.md#decision-records)).
Pictures already are ([D850](../architecture.md#decision-records)), and
this plan builds on that process.

## The library

**FFmpeg's own libraries**, which the owner chose on 2026-12-25
([D851](../architecture.md#decision-records)). A prototype played the
same files through them and through libmpv, both in the confined process
of D850, with FFmpeg 9.1 and mpv 0.41 on Linux, and FFmpeg 9.1 and
ready-made builds of both on Windows (2026-12-25, a cloud container with
4 cores and GitHub's `windows-2025` runner, neither with a graphics
card).

| | FFmpeg's libraries | libmpv |
|---|---|---|
| 26 rare or damaged files, Linux | 22 play, 4 refused, no crash | the same 22 and 4 |
| Full HD, 60 frames a second, Linux | every frame, 42 % of a core | 239 frames shown, 167 dropped, 98 % |
| The same, Windows | every frame, 35 % | about 0.5 s late to start, then smooth, 51 % |
| 4K, 60 frames a second, shown at 4K, Windows | every frame, 146 % | 54 frames a second, 178 % |
| First frame | 0.05 to 0.07 s | 0.3 to 0.5 s |
| Protections on Windows | all, when linked into the program | the ready-made library needs three off: no window-system calls, no new code, only Microsoft's libraries |
| Sound | handed over as samples | none: libmpv plays to the speakers itself, which the process can't reach |
| Size on Linux, stripped | 23 MB with dav1d | 29 MB and about 23 MB of further libraries |

On Windows the program with FFmpeg linked in is 17 MB, without dav1d.
libmpv reads files with FFmpeg, so what can be played is the same. What
libmpv would save is the player around it: the clock, the queues and the
subtitles. Its source says of sound that "there is no such thing as
audio output embedding" (`client.h`, mpv 0.41.0), and calls the renderer
that needs no graphics card very slow (`render.h`).

**Not measured:** macOS, a machine with a graphics card, a user's own
computer, and a libmpv built by us, which might need fewer exceptions.

## The program

- **`kyubi-player`, beside `kyubi-decoder`.** Pictures keep a program
  without C code. FFmpeg stands in the new one alone.
- **One process for each video**, confined as D850 says, that ends when
  the video is closed. It has threads, so its `seccomp` list also allows
  starting a thread, and nothing else new. The self-test of D850 found
  nothing reachable with that list.
- **FFmpeg is built from source**, its archive named by version and
  SHA-256, without network, protocols, devices, filters, encoders,
  programs and hardware decoding, and linked in. On GitHub's Windows
  runner that takes 6 minutes with Microsoft's compiler, once for each
  version and then from the cache. dav1d is built the same way, for AV1.
- **FFmpeg's licence** is LGPL 2.1 or later when built so, which the GPL
  3 permits. The packages carry its notice, and a release its source.
- **A small C file of ours** calls FFmpeg and offers four things: open,
  next, seek, close. It runs only in the confined process.

## Where the bytes come from

- The process has no file and no address. It asks kyubi for a range of
  bytes, and kyubi answers from what has arrived, decrypted for that
  answer alone. AES-CTR can start at any place.
- **What has arrived stays in memory as it came**, encrypted where the
  room is. Nothing goes to the disk before the hash is checked. After
  that the file is kept in the account's encrypted store under the
  permit of [D638](../architecture.md#decision-records), as a picture
  is.
- **The first version loads from the start to the end** and plays
  meanwhile. A jump ahead of what has arrived waits and says so.
- **Loading from the middle** needs a server that answers a `Range`
  request. tuwunel 2.1.0 ignores the header and sends the whole file
  (tested on 2026-12-25), and Synapse's media code reads no such header
  (read on 2026-12-23, `develop`). A content network in front of a
  server may answer one. But the SDK never sends the header, so one that
  does stands out ([D23](../architecture.md#decision-records)), and it
  tells the server where the user jumps. This is Q1140.
- **An MP4 whose index stands at its end** can't start before the end
  has arrived. The row says how much is there.
- **A connection that breaks off** is asked for again, a few times and
  from the start, since a server need not answer for a part. What is
  there already is skipped and goes on playing.
- **The hash** is compared once the whole file is here. Until then
  nothing of it can be saved, opened or forwarded. A mismatch stops the
  video and says so.

## Picture, sound and time

- **Pictures** come back as BGRA in the size the panel shows, never
  larger than the video. kyubi checks width, height and length before it
  reads one. A pipe carried 4K at 60 frames a second on Windows and 24
  on Linux, so 4K there needs shared memory or a smaller picture.
- **Sound** comes back as samples at the speaker's rate. kyubi plays
  them through the session's sound server on Linux and `cpal` elsewhere
  ([D853](../architecture.md#decision-records)). Values that are no
  numbers are taken out and the rest is limited before they reach the
  speaker.
- **The sound card's clock leads**, and pictures are shown or dropped by
  it. A video without sound follows the system's clock.
- **Limits**: a process that gives no picture and no sound for 10
  seconds while it has its bytes is ended. 30 seconds of the processor's
  time, as for pictures, would end every longer video, so the hard limit
  becomes 4 hours, and kyubi watches the rest.

## What it looks like

The mockup is the scene "Video & Sound" of
[docs/design/mockups/workspace.html](../design/mockups/workspace.html)
(`?scene=video`), which plays by mouse and by key and has a button for
each state.

- **The row** shows the sender's thumbnail, the length and the size, and
  a button to play. Nothing plays by itself.
- **It plays in the media viewer** in the first version, and later in
  the row (Q1141).
- **Keys**, each an action with a palette entry
  ([D25](../architecture.md#decision-records)): space to pause, the
  arrow keys to jump 5 seconds and to change the volume, `m` to mute,
  `,` and `.` for one picture back and forward, digits for tenths of the
  video. By mouse: a click pauses, and a bar jumps.
- **Sounds and voice messages** use the same process and a bar in the
  row. The mockup's waveform is not built: only some programs send one,
  and to compute it the file would have to be fetched.

## What is decided in the core

New properties beside component 153, frozen and audited before the code:

- which range may be answered, and that an answer never holds bytes that
  have not arrived;
- that no use of the file is permitted before its hash was compared, and
  none ever after a mismatch;
- which picture is shown, dropped or waited for at a given time;
- when a process that gives nothing is ended.

Tests hold the rest: the disk is searched for the video's bytes after it
was played, a changed byte stops it, and a fuzz target reads the
process's answers.

## What can't be promised

The system may write memory to its page file. A video's bytes are too
many to lock in memory, so a disk that isn't encrypted may hold pieces
of one there. The [on-device plan](on-device-data-security.md) says what
helps.

## Also with FFmpeg

- **Received HEIC and AVIF pictures** could be shown by the same
  program. Whether FFmpeg joins the tiles of an iPhone's HEIC from
  memory must be tried with a real file.
- **The user's own ffmpeg is needed for nothing any more**, and its
  setting and code are gone
  ([D852](../architecture.md#decision-records)).
- **Converting HEIC and AVIF to send them, cleaning videos that are sent
  and making their posters** come after the player, with the same
  libraries in the confined process.

## Order of work

1. The program, its build in CI and the packages, and the confinement
   test on each system.
2. The properties, their audit and their proofs.
3. Loading while playing, with the hash.
4. Sound and the clock.
5. The viewer's page, by mouse and by key.
6. The row's thumbnail, voice messages and sounds.
7. HEIC and AVIF.

## Questions

[Q1140 to Q1142](../open-questions.md#for-the-user): whether kyubi asks
a server for a part of a video, where a video plays first, and what
happens with one over 512 MiB. The plan above follows what is
recommended there.
