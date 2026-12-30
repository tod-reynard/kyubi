// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// What src/ffmpeg.rs calls of FFmpeg, and nothing more (D851). The two are
// changed together.

#ifndef KYUBI_PLAYER_H
#define KYUBI_PLAYER_H

#include <stdint.h>

// Speakers get this, whatever the file holds.
#define KY_RATE 48000
#define KY_CHANNELS 2

enum { KY_INTERRUPTED = -2, KY_REFUSED = -1, KY_END = 0, KY_PICTURE = 1, KY_SOUND = 2 };

// Gives at most `len` bytes of the file from `at`: how many it wrote, 0 at the
// file's end, or KY_INTERRUPTED.
typedef int32_t (*ky_read)(void *context, int64_t at, uint8_t *to, int32_t len);

typedef struct ky_media ky_media;

typedef struct ky_about {
    int64_t duration; // microseconds, or -1
    int32_t pictures; // 1 if it has any that can be decoded
    int32_t sound;    // 1 if it has any that can be decoded
    int32_t width;    // as shown before it is turned
    int32_t height;
    int32_t turns; // quarter turns clockwise, 0 to 3
} ky_about;

// Valid until the next call for the same medium.
typedef struct ky_item {
    int64_t at; // microseconds from the start
    int32_t width;
    int32_t height;
    int32_t stride; // bytes from one row to the next
    int32_t frames; // of sound, each KY_CHANNELS floats
    const uint8_t *data;
} ky_item;

// `size` is the file's length, or -1 where it isn't known yet. Returns NULL for
// a file that can't be played, with *interrupted set if a read was.
ky_media *ky_open(ky_read read, void *context, int64_t size, int32_t threads, ky_about *about,
                  int32_t *interrupted);

// No picture will be larger than this. At least 2 each.
void ky_fit(ky_media *media, int32_t width, int32_t height);

int32_t ky_next(ky_media *media, ky_item *item);

// Goes on at `at`, for the next ky_next. 0, KY_REFUSED or KY_INTERRUPTED.
int32_t ky_seek(ky_media *media, int64_t at);

void ky_close(ky_media *media);

#endif
