#include <stdint.h>
typedef struct host {
  void *ctx; int64_t size;
  int64_t (*read)(void *ctx, int64_t off, uint8_t *buf, int64_t n);
  void (*video)(void *ctx, double pts, int w, int h, int stride, const uint8_t *px);
  void (*audio)(void *ctx, double pts, int rate, int ch, int n, const float *s);
  int (*seek)(void *ctx, double *to); /* 1: seek asked, -1: stop */
  void (*say)(void *ctx, const char *line);
} host;
