// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// What a file says of its colours, before libswscale reads it.

#ifndef KYUBI_PLAYER_COLOURS_H
#define KYUBI_PLAYER_COLOURS_H

#include <libavutil/csp.h>
#include <libavutil/frame.h>
#include <libswscale/swscale.h>

// Takes away the numbers that libswscale has no colours for, so that the
// picture is drawn as one that says nothing. FFmpeg 9.1 reads through a null
// pointer at the unassigned primaries 13 to 21, which its own check lets
// through (B1312).
static inline void known_colours(AVFrame *frame) {
    if (!av_csp_primaries_desc_from_id(frame->color_primaries))
        frame->color_primaries = AVCOL_PRI_UNSPECIFIED;
    if (!sws_test_transfer(frame->color_trc, 0) || !sws_test_transfer(frame->color_trc, 1))
        frame->color_trc = AVCOL_TRC_UNSPECIFIED;
    if (!sws_test_colorspace(frame->colorspace, 0))
        frame->colorspace = AVCOL_SPC_UNSPECIFIED;
}

#endif
