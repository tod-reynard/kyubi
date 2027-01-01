// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// What src/still.rs calls of FFmpeg to decode one HEIC or AVIF picture, and
// nothing more (D856). The two are changed together.

#ifndef KYUBI_STILL_H
#define KYUBI_STILL_H

#include <stdint.h>

typedef struct ky_still {
    int32_t width;
    int32_t height;
    int32_t stride;       // bytes from one row to the next
    int32_t turn;         // what to do with it, as EXIF's Orientation counts: 1 to 8
    const uint8_t *rgba;  // `height` rows
    const uint8_t *icc;   // the profile of its colours, or NULL where they are sRGB
    int32_t icc_length;
    int32_t cut;          // whether its edges were cut off
    int32_t see_through;  // whether another picture said how much can be seen through
} ky_still;

typedef struct ky_stills ky_stills;

// Decodes the picture a file is about, of its `size` bytes, which stay as they
// are until ky_still_close. NULL for one that can't be. FFmpeg passes over some
// of what a file says, so src/items.rs reads one first and writes a new one for
// this, and src/still.rs looks whether what it says was done.
ky_stills *ky_still_open(const uint8_t *file, int64_t size, int32_t threads, ky_still *still);

void ky_still_close(ky_stills *stills);

#endif
