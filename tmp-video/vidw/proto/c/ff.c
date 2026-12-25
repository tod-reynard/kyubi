#include "host.h"
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libswscale/swscale.h>
#include <libswresample/swresample.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <stdio.h>
#include <stdarg.h>
typedef struct { host *h; int64_t at; } io;
static int rd(void *o, uint8_t *b, int n){ io *i=o; if(i->at>=i->h->size) return AVERROR_EOF; int64_t g=i->h->read(i->h->ctx,i->at,b,n); if(g<=0) return AVERROR_EOF; i->at+=g; return (int)g; }
static int64_t sk(void *o,int64_t off,int wh){ io *i=o; if(wh&AVSEEK_SIZE) return i->h->size; wh&=~AVSEEK_FORCE; if(wh==SEEK_CUR) off+=i->at; else if(wh==SEEK_END) off+=i->h->size; if(off<0) return AVERROR(EINVAL); return i->at=off; }
static void say(host*h,const char*f,...){ char b[512]; va_list a; va_start(a,f); vsnprintf(b,sizeof b,f,a); va_end(a); h->say(h->ctx,b); }
static AVCodecContext *open_dec(AVStream *s,int threads){ const AVCodec *c=avcodec_find_decoder(s->codecpar->codec_id); if(!c) return NULL; AVCodecContext *x=avcodec_alloc_context3(c); if(!x) return NULL; avcodec_parameters_to_context(x,s->codecpar); x->pkt_timebase=s->time_base; x->thread_count=threads; x->max_pixels=8192LL*8192; if(avcodec_open2(x,c,NULL)<0){ avcodec_free_context(&x); return NULL;} return x; }
int ff_play(host *h,int maxw,int maxh,int threads){
  av_log_set_level(AV_LOG_QUIET);
  io i={h,0}; AVFormatContext *f=avformat_alloc_context(); int e;
  f->pb=avio_alloc_context(av_malloc(65536),65536,0,&i,rd,NULL,sk);
  if((e=avformat_open_input(&f,NULL,NULL,NULL))<0){ say(h,"open: %s",av_err2str(e)); return 1; }
  if((e=avformat_find_stream_info(f,NULL))<0) say(h,"info: %s",av_err2str(e));
  int v=av_find_best_stream(f,AVMEDIA_TYPE_VIDEO,-1,-1,NULL,0), a=av_find_best_stream(f,AVMEDIA_TYPE_AUDIO,-1,v,NULL,0);
  AVCodecContext *vc=v>=0?open_dec(f->streams[v],threads):NULL,*ac=a>=0?open_dec(f->streams[a],1):NULL;
  AVRational fr=v>=0?av_guess_frame_rate(f,f->streams[v],NULL):(AVRational){0,1};
  say(h,"open %s video=%s %dx%d audio=%s dur=%.2f fps=%.3f",f->iformat->name,vc?vc->codec->name:"none",vc?vc->width:0,vc?vc->height:0,ac?ac->codec->name:"none",f->duration==AV_NOPTS_VALUE?-1.:f->duration/1e6,fr.den?av_q2d(fr):0.);
  if(!vc&&!ac) return 2;
  double t0=f->start_time==AV_NOPTS_VALUE?0:f->start_time/1e6, drop=-1e9, last=0; int64_t errs=0;
  AVPacket *p=av_packet_alloc(); AVFrame *g=av_frame_alloc(); struct SwsContext *sc=NULL; SwrContext *sr=NULL; AVChannelLayout st=AV_CHANNEL_LAYOUT_STEREO;
  uint8_t *out=NULL; int ow=0,oh=0; int end=0; float *fb=NULL; int fbn=0;
  while(!end){
    double to; int q=h->seek(h->ctx,&to); if(q<0) break;
    if(q>0){ avformat_seek_file(f,-1,INT64_MIN,(int64_t)((to+t0)*1e6),(int64_t)((to+t0)*1e6),0); if(vc) avcodec_flush_buffers(vc); if(ac) avcodec_flush_buffers(ac); drop=to; }
    e=av_read_frame(f,p); if(e<0){ if(e!=AVERROR_EOF){ errs++; if(errs<50) continue; } end=1; }
    for(int s=0;s<2;s++){ AVCodecContext *c=s?ac:vc; int ix=s?a:v; if(!c||(!end&&p->stream_index!=ix)) continue;
      int r=avcodec_send_packet(c,end?NULL:p); if(r<0&&r!=AVERROR_EOF&&r!=AVERROR(EAGAIN)) errs++;
      while((r=avcodec_receive_frame(c,g))>=0){
        double pts=g->best_effort_timestamp==AV_NOPTS_VALUE?last:g->best_effort_timestamp*av_q2d(f->streams[ix]->time_base)-t0;
        if(!s){ last=pts; if(pts<drop-1e-3){ av_frame_unref(g); continue; }
          int w=g->width,hh=g->height; if(w<1||hh<1){ av_frame_unref(g); continue; }
          if(w>maxw||hh>maxh){ if((int64_t)w*maxh>(int64_t)hh*maxw){ hh=FFMAX(1,(int64_t)hh*maxw/w); w=maxw; } else { w=FFMAX(1,(int64_t)w*maxh/hh); hh=maxh; } }
          if(!sc){ sc=sws_alloc_context(); av_opt_set_int(sc,"threads",threads,0); sc->flags=SWS_BILINEAR; }
          if(w!=ow||hh!=oh){ av_free(out); out=av_malloc((size_t)w*hh*4+64); ow=w; oh=hh; }
          AVFrame *d=av_frame_alloc(); d->width=w; d->height=hh; d->format=AV_PIX_FMT_BGR0; d->data[0]=out; d->linesize[0]=w*4; d->buf[0]=av_buffer_create(out,(size_t)w*hh*4,av_buffer_default_free,NULL,0);
          /* keep `out` ours */ out=NULL; ow=0;
          int z=sws_scale_frame(sc,d,g); if(z>=0) h->video(h->ctx,pts,w,hh,d->linesize[0],d->data[0]); else errs++;
          av_frame_free(&d);
        } else { if(pts<drop-0.05){ av_frame_unref(g); continue; }
          if(g->ch_layout.nb_channels<1||g->sample_rate<1){ av_frame_unref(g); continue; }
          if(swr_alloc_set_opts2(&sr,&st,AV_SAMPLE_FMT_FLT,48000,&g->ch_layout,g->format,g->sample_rate,0,NULL)>=0 && (swr_is_initialized(sr)||swr_init(sr)>=0)){
            int n=swr_get_out_samples(sr,g->nb_samples); if(n>fbn){ fb=av_realloc(fb,(size_t)n*8); fbn=n; }
            uint8_t *o=(uint8_t*)fb; n=swr_convert(sr,&o,n,(const uint8_t**)g->extended_data,g->nb_samples); if(n>0) h->audio(h->ctx,pts,48000,2,n,fb);
          } }
        av_frame_unref(g);
      } }
    if(!end) av_packet_unref(p);
  }
  say(h,"end errors=%lld",(long long)errs); return 0;
}
