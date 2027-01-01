// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// One HEIC or AVIF picture behind the two calls of still.h (D856). Like
// player.c it runs in the confined process alone.
//
// Such a file is an MP4 file of pictures. Its main one is a stream of FFmpeg's,
// or a group of streams that are its tiles: a phone's photo has dozens. How
// much of it can be seen through is a picture of its own.

#include "colours.h"
#include "still.h"

#include <limits.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/imgutils.h>
#include <libavutil/intreadwrite.h>
#include <libswscale/swscale.h>

#define BUFFER (64 * 1024)
// Of a tile, and of all together with what is cut off at the edges. No picture
// is larger than 8192 each way.
#define MOST_SIDE 8192
#define MOST_CANVAS (MOST_SIDE + 1024)
// A photo of 48 megapixels has 192 tiles.
#define MOST_STREAMS 1024

struct ky_stills {
    const uint8_t *file;
    int64_t size, at;
    int threads;
    AVFormatContext *format;
    AVPacket **packets; // the first of each stream that is needed
    unsigned streams;
    struct SwsContext *sws;
    AVFrame *picture, *alpha;
};

// The picture itself or its alpha: one stream, or a grid of them.
typedef struct layer {
    const AVStream *stream;
    const AVStreamGroup *grid;
} layer;

static int read_memory(void *opaque, uint8_t *to, int len) {
    ky_stills *s = opaque;
    int64_t left = s->size - s->at;
    if (left <= 0 || len <= 0)
        return AVERROR_EOF;
    len = (int)FFMIN(left, len);
    memcpy(to, s->file + s->at, len);
    s->at += len;
    return len;
}

static int64_t seek_memory(void *opaque, int64_t to, int whence) {
    ky_stills *s = opaque;
    if (whence & AVSEEK_SIZE)
        return s->size;
    whence &= ~AVSEEK_FORCE;
    if (whence == SEEK_CUR && to <= INT64_MAX - s->at)
        to += s->at;
    else if (whence == SEEK_END && to <= 0)
        to += s->size;
    else if (whence != SEEK_SET)
        return AVERROR(EINVAL);
    if (to < 0)
        return AVERROR(EINVAL);
    return s->at = to;
}

// A file that names another gets nothing.
static int open_no_other(AVFormatContext *format, AVIOContext **pb, const char *url, int flags,
                         AVDictionary **options) {
    (void)format, (void)url, (void)flags, (void)options;
    *pb = NULL;
    return AVERROR(EACCES);
}

static const void *side_data(layer l, enum AVPacketSideDataType type, size_t least, size_t *size) {
    const AVPacketSideData *side =
        l.grid ? av_packet_side_data_get(l.grid->coded_side_data, l.grid->nb_coded_side_data, type)
               : av_packet_side_data_get(l.stream->codecpar->coded_side_data,
                                         l.stream->codecpar->nb_coded_side_data, type);
    if (!side || side->size < least)
        return NULL;
    if (size)
        *size = side->size;
    return side->data;
}

// The stream of a grid's tile, or NULL.
static const AVStream *tile_stream(const AVStreamGroup *grid, unsigned tile) {
    unsigned index = grid->params.tile_grid->offsets[tile].idx;
    if (index >= grid->nb_entries || grid->entries[index]->type != AV_STREAM_GROUP_ENTRY_STREAM)
        return NULL;
    return grid->entries[index]->stream;
}

static int is_picture(const AVStream *stream) {
    return stream && stream->codecpar->codec_type == AVMEDIA_TYPE_VIDEO;
}

// What the file says is its main picture. Without one nothing is drawn: any
// other may be one that nobody was to see.
static layer main_picture(const AVFormatContext *format) {
    layer l = {0};
    for (unsigned i = 0; i < format->nb_stream_groups; i++) {
        const AVStreamGroup *group = format->stream_groups[i];
        if (group->type == AV_STREAM_GROUP_PARAMS_TILE_GRID &&
            group->disposition & AV_DISPOSITION_DEFAULT) {
            l.grid = group;
            return l;
        }
    }
    for (unsigned i = 0; i < format->nb_streams; i++)
        if (is_picture(format->streams[i]) &&
            format->streams[i]->disposition & AV_DISPOSITION_DEFAULT) {
            l.stream = format->streams[i];
            return l;
        }
    return l;
}

static layer entry_layer(const AVStreamGroupEntry *entry) {
    layer l = {0};
    if (entry->type == AV_STREAM_GROUP_ENTRY_STREAM)
        l.stream = is_picture(entry->stream) ? entry->stream : NULL;
    else if (entry->stream_group->type == AV_STREAM_GROUP_PARAMS_TILE_GRID)
        l.grid = entry->stream_group;
    return l;
}

// The picture of how much of `base` can be seen through, if it has one.
static layer alpha_of(const AVFormatContext *format, layer base) {
    layer none = {0};
    for (unsigned i = 0; i < format->nb_stream_groups; i++) {
        const AVStreamGroup *group = format->stream_groups[i];
        unsigned at;
        layer of;
        if (group->type != AV_STREAM_GROUP_PARAMS_ALPHA || group->nb_entries != 2)
            continue;
        at = group->params.layered_video->el_index;
        if (at > 1)
            continue;
        of = entry_layer(group->entries[1 - at]);
        if (of.stream == base.stream && of.grid == base.grid)
            return entry_layer(group->entries[at]);
    }
    return none;
}

static void want(layer l, uint8_t *wanted) {
    if (l.stream)
        wanted[l.stream->index] = 1;
    for (unsigned i = 0; l.grid && i < l.grid->params.tile_grid->nb_tiles; i++) {
        const AVStream *stream = tile_stream(l.grid, i);
        if (is_picture(stream))
            wanted[stream->index] = 1;
    }
}

// Reads the first packet of each stream that is needed.
static int read_packets(ky_stills *s, layer base, layer alpha) {
    AVFormatContext *format = s->format;
    AVPacket *packet;
    unsigned missing = 0;
    uint8_t *wanted = av_calloc(format->nb_streams, 1);
    s->packets = av_calloc(format->nb_streams, sizeof *s->packets);
    s->streams = format->nb_streams;
    packet = av_packet_alloc();
    if (!wanted || !s->packets || !packet) {
        av_free(wanted);
        av_packet_free(&packet);
        return -1;
    }
    want(base, wanted);
    want(alpha, wanted);
    for (unsigned i = 0; i < s->streams; i++) {
        missing += wanted[i];
        format->streams[i]->discard = wanted[i] ? AVDISCARD_DEFAULT : AVDISCARD_ALL;
    }
    while (missing > 0 && av_read_frame(format, packet) >= 0) {
        unsigned i = packet->stream_index;
        if (i < s->streams && wanted[i] && !s->packets[i]) {
            s->packets[i] = packet;
            missing--;
            format->streams[i]->discard = AVDISCARD_ALL;
            packet = av_packet_alloc();
            if (!packet)
                break;
        } else {
            av_packet_unref(packet);
        }
    }
    av_packet_free(&packet);
    av_free(wanted);
    return missing == 0 ? 0 : -1;
}

// The first picture of `stream`, decoded, or NULL.
static AVFrame *decoded(ky_stills *s, const AVStream *stream, int threads) {
    const AVCodec *codec = avcodec_find_decoder(stream->codecpar->codec_id);
    AVCodecContext *decoder = codec ? avcodec_alloc_context3(codec) : NULL;
    AVFrame *frame = av_frame_alloc();
    int good = 0;
    if (decoder && frame && avcodec_parameters_to_context(decoder, stream->codecpar) >= 0) {
        decoder->pkt_timebase = stream->time_base;
        decoder->thread_count = threads;
        decoder->thread_type = FF_THREAD_SLICE;
        decoder->max_pixels = (int64_t)MOST_SIDE * MOST_SIDE;
        good = avcodec_open2(decoder, codec, NULL) >= 0 &&
               avcodec_send_packet(decoder, s->packets[stream->index]) >= 0 &&
               avcodec_send_packet(decoder, NULL) >= 0 &&
               avcodec_receive_frame(decoder, frame) >= 0 && frame->width > 0 &&
               frame->height > 0;
    }
    avcodec_free_context(&decoder);
    if (good) {
        // What the file says of the colours goes before what the stream says.
        const AVCodecParameters *says = stream->codecpar;
        if (says->color_space != AVCOL_SPC_UNSPECIFIED)
            frame->colorspace = says->color_space;
        if (says->color_range != AVCOL_RANGE_UNSPECIFIED)
            frame->color_range = says->color_range;
        if (says->color_primaries != AVCOL_PRI_UNSPECIFIED)
            frame->color_primaries = says->color_primaries;
        if (says->color_trc != AVCOL_TRC_UNSPECIFIED)
            frame->color_trc = says->color_trc;
        known_colours(frame);
    } else {
        av_frame_free(&frame);
    }
    return frame;
}

// Whether the brightness curve is that of an HDR picture, which has to be
// brought into the range of others. The curves of ordinary video are drawn as
// sRGB, as browsers do.
static int is_other_curve(enum AVColorTransferCharacteristic curve) {
    switch (curve) {
    case AVCOL_TRC_BT709:
    case AVCOL_TRC_SMPTE170M:
    case AVCOL_TRC_BT2020_10:
    case AVCOL_TRC_BT2020_12:
    case AVCOL_TRC_IEC61966_2_1:
    case AVCOL_TRC_UNSPECIFIED:
    case AVCOL_TRC_RESERVED0:
    case AVCOL_TRC_RESERVED:
        return 0;
    default:
        return 1;
    }
}

// `from` as `to`, which is RGBA in sRGB, or grey for an alpha. With `profiled`
// the numbers stay in their own colours, which a profile speaks of.
static AVFrame *converted(ky_stills *s, AVFrame *from, enum AVPixelFormat to, int profiled) {
    AVFrame *out = av_frame_alloc();
    if (!out)
        return NULL;
    if (!s->sws) {
        s->sws = sws_alloc_context();
        if (!s->sws)
            goto fail;
        s->sws->flags = SWS_BICUBIC | SWS_ACCURATE_RND | SWS_FULL_CHR_H_INT;
        s->sws->threads = s->threads;
    }
    out->width = from->width;
    out->height = from->height;
    out->format = to;
    out->color_range = AVCOL_RANGE_JPEG;
    out->colorspace = to == AV_PIX_FMT_RGBA ? AVCOL_SPC_RGB : from->colorspace;
    if (!profiled && from->color_primaries != AVCOL_PRI_UNSPECIFIED)
        out->color_primaries = AVCOL_PRI_BT709;
    else
        out->color_primaries = from->color_primaries;
    if (profiled || !is_other_curve(from->color_trc))
        from->color_trc = AVCOL_TRC_IEC61966_2_1;
    out->color_trc = AVCOL_TRC_IEC61966_2_1;
    if (av_frame_get_buffer(out, 0) < 0 || sws_scale_frame(s->sws, out, from) < 0)
        goto fail;
    return out;
fail:
    av_frame_free(&out);
    return NULL;
}

// Copies `tile` into `canvas` at `x` and `y`, as far as there is room.
static void put(AVFrame *canvas, const AVFrame *tile, int x, int y, int bytes) {
    if (x >= canvas->width || y >= canvas->height)
        return;
    av_image_copy_plane(canvas->data[0] + (ptrdiff_t)y * canvas->linesize[0] + (ptrdiff_t)x * bytes,
                        canvas->linesize[0], tile->data[0], tile->linesize[0],
                        FFMIN(tile->width, canvas->width - x) * bytes,
                        FFMIN(tile->height, canvas->height - y));
}

// A frame of its own, all of it written.
static AVFrame *empty(int width, int height, enum AVPixelFormat format, const uint8_t *fill) {
    AVFrame *frame = av_frame_alloc();
    int bytes = format == AV_PIX_FMT_RGBA ? 4 : 1;
    if (!frame)
        return NULL;
    frame->width = width;
    frame->height = height;
    frame->format = format;
    if (av_frame_get_buffer(frame, 0) < 0) {
        av_frame_free(&frame);
        return NULL;
    }
    for (int y = 0; y < height; y++)
        for (int x = 0; x < width; x++)
            memcpy(frame->data[0] + (ptrdiff_t)y * frame->linesize[0] + (ptrdiff_t)x * bytes, fill,
                   bytes);
    return frame;
}

// The pixels of a layer as `format`, or NULL.
static AVFrame *drawn(ky_stills *s, layer l, enum AVPixelFormat format, int profiled) {
    const AVStreamGroupTileGrid *grid;
    AVFrame *canvas, *frame;
    uint8_t fill[4];
    int bytes = format == AV_PIX_FMT_RGBA ? 4 : 1;
    if (l.stream) {
        frame = decoded(s, l.stream, s->threads);
        canvas = frame ? converted(s, frame, format, profiled) : NULL;
        av_frame_free(&frame);
        return canvas;
    }
    grid = l.grid->params.tile_grid;
    if (grid->coded_width < 1 || grid->coded_height < 1 || grid->coded_width > MOST_CANVAS ||
        grid->coded_height > MOST_CANVAS || grid->nb_tiles > MOST_STREAMS)
        return NULL;
    // Where no tile is, nothing shows through.
    memcpy(fill, grid->background, 3);
    fill[3] = 255;
    if (format != AV_PIX_FMT_RGBA)
        fill[0] = 255;
    canvas = empty(grid->coded_width, grid->coded_height, format, fill);
    for (unsigned i = 0; canvas && i < grid->nb_tiles; i++) {
        const AVStream *stream = tile_stream(l.grid, i);
        AVFrame *tile = NULL;
        frame = is_picture(stream) ? decoded(s, stream, 1) : NULL;
        if (frame)
            tile = converted(s, frame, format, profiled);
        if (tile && grid->offsets[i].horizontal >= 0 && grid->offsets[i].vertical >= 0)
            put(canvas, tile, grid->offsets[i].horizontal, grid->offsets[i].vertical, bytes);
        else
            av_frame_free(&canvas);
        av_frame_free(&frame);
        av_frame_free(&tile);
    }
    return canvas;
}

// A part of a frame.
typedef struct view {
    uint8_t *data;
    int stride, width, height;
} view;

static const uint8_t *edges(layer l) {
    return side_data(l, AV_PKT_DATA_FRAME_CROPPING, 16, NULL);
}

// Finds the part of a layer's pixels, `bytes` each, that is meant to be seen.
// Returns whether it is one.
static int cropped(layer l, const AVFrame *frame, int bytes, view *seen) {
    // Rows and columns to leave out at the top, the bottom, the left and the
    // right.
    const uint8_t *crop = edges(l);
    int64_t x = 0, y = 0, w = frame->width, h = frame->height;
    if (l.grid) {
        const AVStreamGroupTileGrid *grid = l.grid->params.tile_grid;
        x = grid->horizontal_offset;
        y = grid->vertical_offset;
        w = grid->width;
        h = grid->height;
    }
    if (crop) {
        y += AV_RL32(crop);
        h -= (int64_t)AV_RL32(crop) + AV_RL32(crop + 4);
        x += AV_RL32(crop + 8);
        w -= (int64_t)AV_RL32(crop + 8) + AV_RL32(crop + 12);
    }
    if (x < 0 || y < 0 || w < 1 || h < 1 || x + w > frame->width || y + h > frame->height ||
        w > MOST_SIDE || h > MOST_SIDE)
        return 0;
    seen->stride = frame->linesize[0];
    seen->data = frame->data[0] + y * seen->stride + x * bytes;
    seen->width = (int)w;
    seen->height = (int)h;
    return 1;
}

// Puts what can be seen through into the picture. One of another size is
// stretched over it.
static void put_alpha(const view *to, const view *from) {
    for (int y = 0; y < to->height; y++) {
        const uint8_t *grey =
            from->data + (int64_t)y * from->height / to->height * from->stride;
        uint8_t *row = to->data + (ptrdiff_t)y * to->stride;
        for (int x = 0; x < to->width; x++)
            row[4 * x + 3] = grey[(int64_t)x * from->width / to->width];
    }
}

// The matrix that says how a picture is turned and mirrored, as EXIF counts.
static int turn_of(layer l) {
    const int32_t *m = side_data(l, AV_PKT_DATA_DISPLAYMATRIX, 9 * sizeof(int32_t), NULL);
    if (!m)
        return 1;
    // A pixel at (x, y) is shown at (m[0] x + m[3] y, m[1] x + m[4] y).
    if (FFABS((int64_t)m[0]) + FFABS((int64_t)m[4]) >= FFABS((int64_t)m[1]) + FFABS((int64_t)m[3]))
        return m[0] >= 0 ? (m[4] >= 0 ? 1 : 4) : (m[4] >= 0 ? 2 : 3);
    return m[3] >= 0 ? (m[1] >= 0 ? 5 : 8) : (m[1] >= 0 ? 6 : 7);
}

ky_stills *ky_still_open(const uint8_t *file, int64_t size, int32_t threads, ky_still *still) {
    ky_stills *s = av_mallocz(sizeof *s);
    uint8_t *buffer = av_malloc(BUFFER);
    AVIOContext *io = NULL;
    layer base, alpha;
    view seen;
    size_t icc_length = 0;
    memset(still, 0, sizeof *still);
    if (!s || !buffer)
        goto fail;
    av_log_set_level(AV_LOG_QUIET);
    s->file = file;
    s->size = size;
    s->threads = threads;
    s->format = avformat_alloc_context();
    io = avio_alloc_context(buffer, BUFFER, 0, s, read_memory, NULL, seek_memory);
    if (io)
        buffer = NULL;
    if (!s->format || !io)
        goto fail;
    s->format->pb = io;
    s->format->flags |= AVFMT_FLAG_CUSTOM_IO;
    s->format->io_open = open_no_other;
    s->format->max_streams = MOST_STREAMS;
    // On an error it frees the context, but not the file it was given.
    if (avformat_open_input(&s->format, NULL, av_find_input_format("mov"), NULL) < 0)
        goto fail;
    base = main_picture(s->format);
    if (!base.stream && !base.grid)
        goto fail;
    alpha = alpha_of(s->format, base);
    if (read_packets(s, base, alpha) < 0)
        goto fail;
    still->icc = side_data(base, AV_PKT_DATA_ICC_PROFILE, 1, &icc_length);
    // A phone may give the profile with each tile alone.
    if (!still->icc && base.grid) {
        layer tile = {0};
        tile.stream = base.grid->params.tile_grid->nb_tiles ? tile_stream(base.grid, 0) : NULL;
        if (tile.stream)
            still->icc = side_data(tile, AV_PKT_DATA_ICC_PROFILE, 1, &icc_length);
    }
    if (icc_length > INT32_MAX)
        goto fail;
    still->icc_length = (int32_t)icc_length;
    s->picture = drawn(s, base, AV_PIX_FMT_RGBA, still->icc != NULL);
    if (!s->picture || !cropped(base, s->picture, 4, &seen))
        goto fail;
    if (alpha.stream || alpha.grid) {
        view through;
        s->alpha = drawn(s, alpha, AV_PIX_FMT_GRAY8, 1);
        // Without it, what was meant to be hidden would show.
        if (!s->alpha || !edges(alpha) != !edges(base) || !cropped(alpha, s->alpha, 1, &through))
            goto fail;
        put_alpha(&seen, &through);
    }
    still->width = seen.width;
    still->height = seen.height;
    still->stride = seen.stride;
    still->rgba = seen.data;
    still->turn = turn_of(base);
    still->cut = edges(base) != NULL;
    still->see_through = s->alpha != NULL;
    return s;
fail:
    av_free(buffer);
    if (s && !s->format && io) {
        av_freep(&io->buffer);
        avio_context_free(&io);
    }
    ky_still_close(s);
    memset(still, 0, sizeof *still);
    return NULL;
}

void ky_still_close(ky_stills *s) {
    AVIOContext *io;
    if (!s)
        return;
    io = s->format ? s->format->pb : NULL;
    for (unsigned i = 0; s->packets && i < s->streams; i++)
        av_packet_free(&s->packets[i]);
    av_free(s->packets);
    avformat_close_input(&s->format);
    if (io) {
        av_freep(&io->buffer);
        avio_context_free(&io);
    }
    sws_free_context(&s->sws);
    av_frame_free(&s->picture);
    av_frame_free(&s->alpha);
    av_free(s);
}
