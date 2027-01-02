# The player's test files

Made for these tests on 2026-12-26 with ffmpeg 6.1 on Linux: red for a
second, blue for a second, 96 by 64 pixels, ten pictures a second, and a
tone of 440 Hz. They hold nothing else.

| File | What it is |
|---|---|
| `index-last.mp4` | H.264 and AAC, with the index at the end |
| `index-first.mp4` | the same with the index at the start |
| `long.mp4` | the same as `index-first.mp4` with twelve seconds, eleven of them blue |
| `vp9.webm` | VP9 and Opus |
| `av1.mkv` | AV1, half a second, no sound |
| `sound.mp3` | the tone alone, one second |
| `turned.mp4` | H.264, 96 by 32, red on the left two thirds and blue on the right, to be shown turned clockwise by a quarter |
| `unused-colours.mkv` | AV1, red alone; it gives 13 for its primaries, which stands for nothing |
| `sound-ends-first.mp4` | H.264 and AAC, 24 pictures a second, the tone for 1.2 seconds (made on 2027-01-01) |
| `large-pictures.mp4` | H.264 and AAC, 3840 by 2160, 60 pictures a second, red and blue for half a second each, the tone for 0.3 seconds (made on 2027-01-02) |

`still/` holds pictures of 200 by 120 pixels, made on 2026-12-26 with
avifenc 1.0 and heif-enc 1.17: red at the top left, green at the top
right, blue at the bottom left and yellow at the bottom right.

| File | What it is |
|---|---|
| `plain.avif`, `plain.heic` | nothing more |
| `alpha.avif`, `alpha.heic` | the left quarter can't be seen, the next one half |
| `irot1.avif` to `irot3.avif` | to be turned to the left by so many quarters |
| `imir0.avif`, `imir1.avif` | to be mirrored, top to bottom and left to right |
| `irot1imir0.avif`, `irot1imir1.avif` | first turned, then mirrored |
| `clap.avif` | to be cut to 100 by 60 within the green |
| `gridcut.avif` | tiles of 128 by 96, which are cut at the right and below |
| `gridturned.avif` | tiles that make 256 by 192, to be turned by a quarter; the same turn that avifenc gives each tile was taken out |
| `unused-colours.avif` | gives 13 for its primaries, which stands for nothing |
| `p3.avif`, `hdr.avif` | the same numbers as P3 colours, and as BT.2020 with the PQ curve |
