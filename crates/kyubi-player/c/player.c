// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

// FFmpeg behind the few calls of player.h (D851). It runs in the confined
// process alone. Whatever a file makes of it, it can reach nothing: what is
// checked here keeps a file from taking all time and memory, and gives
// src/ffmpeg.rs sizes that hold.

#include "colours.h"
#include "player.h"

#include <limits.h>
#include <math.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/display.h>
#include <libavutil/fifo.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>

#ifdef __GLIBC__
#include <malloc.h>
#endif

#define BUFFER (64 * 1024)
// 8192 by 8192, the most FFmpeg may decode.
#define MOST_PIXELS (8192LL * 8192)
// How many damaged packets in a row end a file.
#define MOST_ERRORS 500
// How many bytes of packets are held to find the next of the other stream.
#define MOST_WAITING (32LL << 20)
// How far the sound is ahead of the pictures, in microseconds, so that slow
// pictures don't hold it up. Of very large pictures so few may wait that a
// sound card which is behind for longer than this plays none of it.
#define SOUND_AHEAD 500000
// The same before the first picture after the start or a jump, which would be
// seen later for it in a file that is still fetched.
#define SOUND_AHEAD_AT_FIRST 250000

struct ky_media {
    ky_read read;
    void *context;
    int64_t size;
    int64_t at;
    int interrupted;

    AVFormatContext *format;
    AVPacket *packet;
    AVFrame *frame;
    AVFrame *scaled;
    struct SwsContext *sws;
    SwrContext *swr;
    // The form `swr` was set up for.
    AVChannelLayout sound_layout;
    int sound_format, sound_rate;
    float *sound;
    int sound_frames;

    AVCodecContext *decoder[2]; // pictures, sound
    int stream[2];
    int threads;
    int width, height; // the most a picture may have
    int64_t start;     // the file's first moment, microseconds
    int64_t last;      // the last picture's
    int64_t from;      // nothing before it is given: where a seek went
    int errors;
    int seen;          // whether a picture was given since the start or a jump
    // A file may have a second of pictures before their sound. Packets wait
    // here, so that both come out in the order of their moments.
    AVFifo *waiting[2];
    int64_t waiting_bytes;
    int64_t fed[2]; // the moment of the last packet each decoder got
    int drained[2]; // whether it was told that no more come
    int ended;      // the file has no more packets
    int pending;    // which decoder may hold more, or -1
};

static int read_file(void *opaque, uint8_t *to, int len) {
    ky_media *m = opaque;
    int32_t got;
    if (m->interrupted)
        return AVERROR_EXIT;
    got = m->read(m->context, m->at, to, len);
    if (got == KY_INTERRUPTED) {
        m->interrupted = 1;
        return AVERROR_EXIT;
    }
    if (got <= 0 || got > len)
        return AVERROR_EOF;
    m->at += got;
    return got;
}

static int64_t seek_file(void *opaque, int64_t to, int whence) {
    ky_media *m = opaque;
    if (whence & AVSEEK_SIZE)
        return m->size >= 0 ? m->size : AVERROR(ENOSYS);
    whence &= ~AVSEEK_FORCE;
    if (whence == SEEK_CUR) {
        if (to > INT64_MAX - m->at)
            return AVERROR(EINVAL);
        to += m->at;
    } else if (whence == SEEK_END) {
        if (m->size < 0 || to > 0)
            return AVERROR(EINVAL);
        to += m->size;
    } else if (whence != SEEK_SET) {
        return AVERROR(EINVAL);
    }
    if (to < 0)
        return AVERROR(EINVAL);
    m->at = to;
    return to;
}

// A file that names another gets nothing.
static int open_no_other(AVFormatContext *format, AVIOContext **pb, const char *url, int flags,
                         AVDictionary **options) {
    (void)format, (void)url, (void)flags, (void)options;
    *pb = NULL;
    return AVERROR(EACCES);
}

static AVCodecContext *open_decoder(AVStream *stream, int threads) {
    const AVCodec *codec = avcodec_find_decoder(stream->codecpar->codec_id);
    AVCodecContext *decoder = codec ? avcodec_alloc_context3(codec) : NULL;
    if (!decoder)
        return NULL;
    decoder->pkt_timebase = stream->time_base;
    decoder->thread_count = threads;
    decoder->max_pixels = MOST_PIXELS;
    if (avcodec_parameters_to_context(decoder, stream->codecpar) < 0 ||
        avcodec_open2(decoder, codec, NULL) < 0)
        avcodec_free_context(&decoder);
    return decoder;
}

// The quarter turns clockwise that show the pictures of `stream` upright.
static int turns_of(const AVStream *stream) {
    const AVPacketSideData *side =
        av_packet_side_data_get(stream->codecpar->coded_side_data,
                                stream->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    double degrees;
    if (!side || side->size < 9 * sizeof(int32_t))
        return 0;
    degrees = av_display_rotation_get((const int32_t *)side->data);
    if (!(degrees >= -360 && degrees <= 360)) // not a number, too
        return 0;
    // FFmpeg's angle is counterclockwise.
    return ((int)lrint(-degrees / 90) % 4 + 4) % 4;
}

// The size `width` by `height` has on a screen whose pixels are square.
static void squared(int width, int height, AVRational aspect, int64_t *w, int64_t *h) {
    *w = width;
    *h = height;
    if (aspect.num > 0 && aspect.den > 0 && aspect.num < 100LL * aspect.den &&
        aspect.den < 100LL * aspect.num)
        *w = FFMAX(1, av_rescale(width, aspect.num, aspect.den));
}

ky_media *ky_open(ky_read read, void *context, int64_t size, int32_t threads, ky_about *about,
                  int32_t *interrupted) {
    ky_media *m = av_mallocz(sizeof *m);
    uint8_t *buffer = av_malloc(BUFFER);
    AVIOContext *io;
    memset(about, 0, sizeof *about);
    *interrupted = 0;
    if (!m || !buffer) {
        av_free(buffer);
        av_free(m);
        return NULL;
    }
#ifdef __GLIBC__
    // Each of glibc's arenas reserves 64 MiB of the memory the process may
    // take, and it makes one for every thread.
    mallopt(M_ARENA_MAX, 2);
#endif
    av_log_set_level(AV_LOG_QUIET);
    m->read = read;
    m->context = context;
    m->size = size;
    m->threads = threads;
    m->width = m->height = 2;
    m->from = m->last = INT64_MIN;
    m->fed[0] = m->fed[1] = INT64_MIN;
    m->pending = -1;
    m->waiting[0] = av_fifo_alloc2(16, sizeof(AVPacket *), AV_FIFO_FLAG_AUTO_GROW);
    m->waiting[1] = av_fifo_alloc2(16, sizeof(AVPacket *), AV_FIFO_FLAG_AUTO_GROW);
    m->packet = av_packet_alloc();
    m->frame = av_frame_alloc();
    m->scaled = av_frame_alloc();
    m->format = avformat_alloc_context();
    io = avio_alloc_context(buffer, BUFFER, 0, m, read_file, NULL, seek_file);
    if (!io)
        av_free(buffer);
    if (m->format) {
        m->format->pb = io;
        m->format->flags |= AVFMT_FLAG_CUSTOM_IO;
    }
    if (!m->waiting[0] || !m->waiting[1] || !m->packet || !m->frame || !m->scaled || !m->format || !io) {
        if (!m->format && io) {
            av_freep(&io->buffer);
            avio_context_free(&io);
        }
        ky_close(m);
        return NULL;
    }
    m->format->io_open = open_no_other;
    m->format->max_streams = 64;
    // On an error it frees the context, but not the file it was given.
    if (avformat_open_input(&m->format, NULL, NULL, NULL) < 0) {
        *interrupted = m->interrupted;
        av_freep(&io->buffer);
        avio_context_free(&io);
        ky_close(m);
        return NULL;
    }
    // A file whose streams it can't tell may play all the same.
    (void)avformat_find_stream_info(m->format, NULL);
    m->stream[0] = av_find_best_stream(m->format, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
    // A cover beside a sound is no video.
    if (m->stream[0] >= 0 &&
        m->format->streams[m->stream[0]]->disposition & AV_DISPOSITION_ATTACHED_PIC)
        m->stream[0] = -1;
    m->stream[1] = av_find_best_stream(m->format, AVMEDIA_TYPE_AUDIO, -1, m->stream[0], NULL, 0);
    if (m->stream[0] >= 0)
        m->decoder[0] = open_decoder(m->format->streams[m->stream[0]], threads);
    if (m->stream[1] >= 0)
        m->decoder[1] = open_decoder(m->format->streams[m->stream[1]], 1);
    for (unsigned i = 0; i < m->format->nb_streams; i++)
        if (!(m->decoder[0] && (int)i == m->stream[0]) &&
            !(m->decoder[1] && (int)i == m->stream[1]))
            m->format->streams[i]->discard = AVDISCARD_ALL;
    if (m->interrupted || (!m->decoder[0] && !m->decoder[1])) {
        *interrupted = m->interrupted;
        ky_close(m);
        return NULL;
    }
    m->start = m->format->start_time == AV_NOPTS_VALUE ? 0 : m->format->start_time;
    about->duration = m->format->duration == AV_NOPTS_VALUE || m->format->duration < 0
                          ? -1
                          : m->format->duration;
    about->sound = m->decoder[1] != NULL;
    if (m->decoder[0]) {
        AVStream *stream = m->format->streams[m->stream[0]];
        int64_t w, h;
        squared(m->decoder[0]->width, m->decoder[0]->height,
                av_guess_sample_aspect_ratio(m->format, stream, NULL), &w, &h);
        about->pictures = 1;
        about->width = (int32_t)av_clip64(w, 0, INT_MAX);
        about->height = (int32_t)av_clip64(h, 0, INT_MAX);
        about->turns = turns_of(stream);
    }
    return m;
}

void ky_fit(ky_media *m, int32_t width, int32_t height) {
    m->width = av_clip(width, 2, 8192);
    m->height = av_clip(height, 2, 8192);
}

// Puts the decoded picture into `item`, no larger than asked for.
static int picture(ky_media *m, ky_item *item) {
    AVFrame *from = m->frame, *to = m->scaled;
    int64_t w, h;
    if (from->width < 1 || from->height < 1)
        return AVERROR_INVALIDDATA;
    squared(from->width, from->height,
            av_guess_sample_aspect_ratio(m->format, m->format->streams[m->stream[0]], from), &w,
            &h);
    if (w > m->width || h > m->height) {
        if (w * m->height > h * m->width) {
            h = FFMAX(1, av_rescale(h, m->width, w));
            w = m->width;
        } else {
            w = FFMAX(1, av_rescale(w, m->height, h));
            h = m->height;
        }
    }
    if (!m->sws) {
        m->sws = sws_alloc_context();
        if (!m->sws)
            return AVERROR(ENOMEM);
        m->sws->flags = SWS_BILINEAR;
        m->sws->threads = m->threads;
    }
    if (to->width != w || to->height != h || !to->buf[0]) {
        av_frame_unref(to);
        to->width = (int)w;
        to->height = (int)h;
        to->format = AV_PIX_FMT_BGR0;
        if (av_frame_get_buffer(to, 0) < 0)
            return AVERROR(ENOMEM);
    }
    known_colours(from);
    if (sws_scale_frame(m->sws, to, from) < 0)
        return AVERROR_INVALIDDATA;
    if (to->linesize[0] < to->width * 4)
        return AVERROR_INVALIDDATA;
    item->width = to->width;
    item->height = to->height;
    item->stride = to->linesize[0];
    item->data = to->data[0];
    return 0;
}

// Puts the decoded sound into `item`.
static int sound(ky_media *m, ky_item *item) {
    AVFrame *from = m->frame;
    AVChannelLayout stereo = AV_CHANNEL_LAYOUT_STEREO;
    uint8_t *to;
    int frames;
    if (from->ch_layout.nb_channels < 1 || from->sample_rate < 1 || from->nb_samples < 1)
        return AVERROR_INVALIDDATA;
    if (m->swr && (from->format != m->sound_format || from->sample_rate != m->sound_rate ||
                   av_channel_layout_compare(&from->ch_layout, &m->sound_layout) != 0))
        swr_free(&m->swr);
    if (!m->swr) {
        if (swr_alloc_set_opts2(&m->swr, &stereo, AV_SAMPLE_FMT_FLT, KY_RATE, &from->ch_layout,
                                from->format, from->sample_rate, 0, NULL) < 0 ||
            swr_init(m->swr) < 0 ||
            av_channel_layout_copy(&m->sound_layout, &from->ch_layout) < 0) {
            swr_free(&m->swr);
            return AVERROR_INVALIDDATA;
        }
        m->sound_format = from->format;
        m->sound_rate = from->sample_rate;
    }
    frames = swr_get_out_samples(m->swr, from->nb_samples);
    if (frames < 1 || frames > KY_RATE * 10)
        return AVERROR_INVALIDDATA;
    if (frames > m->sound_frames) {
        float *more = av_realloc_array(m->sound, frames, KY_CHANNELS * sizeof(float));
        if (!more)
            return AVERROR(ENOMEM);
        m->sound = more;
        m->sound_frames = frames;
    }
    to = (uint8_t *)m->sound;
    frames = swr_convert(m->swr, &to, frames, (const uint8_t **)from->extended_data,
                         from->nb_samples);
    if (frames < 1)
        return AVERROR(EAGAIN);
    item->frames = frames;
    item->data = to;
    return 0;
}

// The moment of the decoded frame, in microseconds from the file's start.
static int64_t moment(ky_media *m, int which) {
    int64_t at = m->frame->best_effort_timestamp;
    if (at == AV_NOPTS_VALUE)
        return which == 0 && m->last != INT64_MIN ? m->last : 0;
    at = av_rescale_q(at, m->format->streams[m->stream[which]]->time_base, AV_TIME_BASE_Q);
    return at == INT64_MIN ? 0 : av_sat_sub64(at, m->start);
}

// What the decoder `which` has ready: KY_PICTURE or KY_SOUND, KY_END when it
// has nothing now, KY_REFUSED when it has nothing ever.
static int32_t received(ky_media *m, int which, ky_item *item) {
    int status;
    while ((status = avcodec_receive_frame(m->decoder[which], m->frame)) >= 0) {
        int64_t at = moment(m, which);
        int good = 0;
        memset(item, 0, sizeof *item);
        if (which == 0)
            m->last = at;
        // Sound that began a little earlier still reaches into it.
        if (at >= (which == 0 ? m->from : av_sat_sub64(m->from, 50000)))
            good = (which == 0 ? picture(m, item) : sound(m, item)) >= 0;
        av_frame_unref(m->frame);
        if (good) {
            item->at = at;
            m->errors = 0;
            if (which == 0)
                m->seen = 1;
            return which == 0 ? KY_PICTURE : KY_SOUND;
        }
    }
    return status == AVERROR(EAGAIN) ? KY_END : KY_REFUSED;
}

// What a waiting packet counts for.
static int64_t weight(const AVPacket *packet) {
    return (int64_t)sizeof *packet + packet->size;
}

// Throws away the packets that wait.
static void forget(ky_media *m) {
    AVPacket *packet;
    for (int which = 0; which < 2; which++)
        while (m->waiting[which] && av_fifo_read(m->waiting[which], &packet, 1) >= 0)
            av_packet_free(&packet);
    m->waiting_bytes = 0;
}

// Another error in a row: too many end the file.
static void failed(ky_media *m) {
    if (++m->errors >= MOST_ERRORS) {
        forget(m);
        m->ended = 1;
    }
}

// Whose packet is next: the stream that is behind, or -1 when both decoders
// were emptied.
static int behind(const ky_media *m) {
    int pictures = m->decoder[0] && !m->drained[0], sound = m->decoder[1] && !m->drained[1];
    int which;
    if (!pictures || !sound)
        return pictures ? 0 : sound ? 1 : -1;
    which = m->fed[1] <= av_sat_add64(m->fed[0], m->seen ? SOUND_AHEAD : SOUND_AHEAD_AT_FIRST);
    // Its next packet is too far off, or the file's moments are wrong.
    if (m->waiting_bytes > MOST_WAITING && !av_fifo_can_read(m->waiting[which]))
        which = !which;
    return which;
}

// Reads one packet of the file and lets it wait. Returns whether it was
// called off.
static int read_ahead(ky_media *m) {
    int which, status = av_read_frame(m->format, m->packet);
    AVPacket *kept;
    if (m->interrupted) {
        av_packet_unref(m->packet);
        m->interrupted = 0;
        return 1;
    }
    if (status < 0) {
        if (status == AVERROR_EOF)
            m->ended = 1;
        else
            failed(m);
        return 0;
    }
    which = m->decoder[0] && m->packet->stream_index == m->stream[0]   ? 0
            : m->decoder[1] && m->packet->stream_index == m->stream[1] ? 1
                                                                       : -1;
    kept = which >= 0 ? av_packet_alloc() : NULL;
    if (kept) {
        av_packet_move_ref(kept, m->packet);
        if (av_fifo_write(m->waiting[which], &kept, 1) >= 0)
            m->waiting_bytes += weight(kept);
        else
            av_packet_free(&kept);
    }
    av_packet_unref(m->packet);
    return 0;
}

// Gives the decoder `which` its next packet, or tells it that none come.
static void feed(ky_media *m, int which) {
    AVPacket *packet = NULL;
    int64_t at;
    m->pending = which;
    if (av_fifo_read(m->waiting[which], &packet, 1) < 0) {
        m->drained[which] = 1;
        (void)avcodec_send_packet(m->decoder[which], NULL);
        return;
    }
    m->waiting_bytes -= weight(packet);
    at = packet->dts != AV_NOPTS_VALUE ? packet->dts : packet->pts;
    if (at != AV_NOPTS_VALUE)
        m->fed[which] = av_rescale_q(at, m->format->streams[m->stream[which]]->time_base,
                                     AV_TIME_BASE_Q);
    else
        m->fed[which] = FFMAX(m->fed[0], m->fed[1]);
    // The decoder can't be full: it was emptied after the last packet.
    if (avcodec_send_packet(m->decoder[which], packet) < 0)
        failed(m);
    av_packet_free(&packet);
}

int32_t ky_next(ky_media *m, ky_item *item) {
    memset(item, 0, sizeof *item);
    for (;;) {
        int which;
        if (m->pending >= 0) {
            int32_t got = received(m, m->pending, item);
            if (got > 0)
                return got;
            m->pending = -1;
        }
        which = behind(m);
        if (which < 0)
            return KY_END;
        if (m->ended || av_fifo_can_read(m->waiting[which]))
            feed(m, which);
        else if (read_ahead(m))
            return KY_INTERRUPTED;
    }
}

static int is_mpeg_ts(const AVFormatContext *format) {
    return !strcmp(format->iformat->name, "mpegts");
}

int32_t ky_seek(ky_media *m, int64_t at) {
    int64_t to = av_sat_add64(at, m->start);
    int status;
    m->format->pb->eof_reached = 0;
    m->format->pb->error = 0;
    m->interrupted = 0;
    // MPEG-TS has no index, and the search for a moment in them ends
    // behind the first picture, which the ones after it need. Their start is
    // where the file begins.
    if (at <= 0 && is_mpeg_ts(m->format))
        status = avformat_seek_file(m->format, -1, 0, 0, 0, AVSEEK_FLAG_BYTE);
    else
        status = avformat_seek_file(m->format, -1, INT64_MIN, to, to, 0);
    if (m->interrupted) {
        m->interrupted = 0;
        return KY_INTERRUPTED;
    }
    if (status < 0)
        return KY_REFUSED;
    for (int which = 0; which < 2; which++)
        if (m->decoder[which])
            avcodec_flush_buffers(m->decoder[which]);
    swr_free(&m->swr);
    // A millisecond early, for a moment that was rounded.
    m->from = av_sat_sub64(at, 1000);
    m->last = INT64_MIN;
    m->seen = 0;
    forget(m);
    m->fed[0] = m->fed[1] = INT64_MIN;
    m->drained[0] = m->drained[1] = 0;
    m->errors = m->ended = 0;
    m->pending = -1;
    return 0;
}

void ky_close(ky_media *m) {
    AVIOContext *io;
    if (!m)
        return;
    io = m->format ? m->format->pb : NULL;
    forget(m);
    av_fifo_freep2(&m->waiting[0]);
    av_fifo_freep2(&m->waiting[1]);
    avcodec_free_context(&m->decoder[0]);
    avcodec_free_context(&m->decoder[1]);
    avformat_close_input(&m->format);
    if (io) {
        av_freep(&io->buffer);
        avio_context_free(&io);
    }
    sws_free_context(&m->sws);
    swr_free(&m->swr);
    av_channel_layout_uninit(&m->sound_layout);
    av_frame_free(&m->scaled);
    av_frame_free(&m->frame);
    av_packet_free(&m->packet);
    av_free(m->sound);
    av_free(m);
}
