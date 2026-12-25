#include "host.h"
#include <mpv/client.h>
#include <mpv/render.h>
#include <mpv/stream_cb.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#ifdef _WIN32
#include <windows.h>
#define SEM HANDLE
#define SEMI(s) s=CreateSemaphore(NULL,0,1000000,NULL)
#define SEMP(s) ReleaseSemaphore(s,1,NULL)
#define SEMW(s,ms) (WaitForSingleObject(s,ms)==WAIT_OBJECT_0)
#else
#include <pthread.h>
#include <time.h>
typedef struct { pthread_mutex_t m; pthread_cond_t c; int n; } SEM;
#define SEMI(s) (pthread_mutex_init(&s.m,0),pthread_cond_init(&s.c,0),s.n=0)
#define SEMP(s) (pthread_mutex_lock(&s.m),s.n=1,pthread_cond_signal(&s.c),pthread_mutex_unlock(&s.m))
static int semw(SEM*s,int ms){ struct timespec t; clock_gettime(CLOCK_REALTIME,&t); t.tv_nsec+=ms*1000000L; t.tv_sec+=t.tv_nsec/1000000000L; t.tv_nsec%=1000000000L; pthread_mutex_lock(&s->m); while(!s->n) if(pthread_cond_timedwait(&s->c,&s->m,&t)) break; int r=s->n; s->n=0; pthread_mutex_unlock(&s->m); return r; }
#define SEMW(s,ms) semw(&s,ms)
#endif
static SEM wake;
typedef struct { host *h; int64_t at; } io;
static int64_t rd(void*c,char*b,uint64_t n){ io*i=c; if(i->at>=i->h->size) return 0; int64_t g=i->h->read(i->h->ctx,i->at,(uint8_t*)b,(int64_t)n); if(g>0) i->at+=g; return g<0?-1:g; }
static int64_t sk(void*c,int64_t o){ io*i=c; return i->at=o; }
static int64_t sz(void*c){ return ((io*)c)->h->size; }
static void cl(void*c){ free(c); }
static int op(void*u,char*uri,mpv_stream_cb_info*n){ io*i=calloc(1,sizeof*i); i->h=u; n->cookie=i; n->read_fn=rd; n->seek_fn=sk; n->size_fn=sz; n->close_fn=cl; return 0; }
static void up(void*c){ SEMP(wake); }
static void say(host*h,const char*f,...){ char b[512]; va_list a; va_start(a,f); vsnprintf(b,sizeof b,f,a); va_end(a); h->say(h->ctx,b); }
static mpv_handle *m; static mpv_render_context *r; static int verbose;
/* before the process is confined: what mpv sets up once */
int mpv_prepare(void){
  verbose=getenv("VP_VERBOSE")!=NULL; SEMI(wake); m=mpv_create(); if(!m) return 1;
  const char*o[][2]={{"config","no"},{"terminal","no"},{"load-scripts","no"},{"ytdl","no"},{"osc","no"},{"vo","libmpv"},{"ao","null"},{"hwdec","no"},{"idle","yes"},{"sub-auto","no"},{"audio-file-auto","no"},{"cover-art-auto","no"},{"cache","no"},{"osd-level","0"},{"sw-fast","yes"},{"keep-open","no"},{"hr-seek","yes"},{"access-references","no"},{"autoload-files","no"},{"input-default-bindings","no"},{"sid","no"},{"demuxer-max-bytes","64MiB"},{"demuxer-max-back-bytes","16MiB"},{0,0}};
  for(int i=0;o[i][0];i++) if(mpv_set_option_string(m,o[i][0],o[i][1])<0&&verbose) fprintf(stderr,"option %s\n",o[i][0]);
  if(verbose) mpv_request_log_messages(m,"v"); else mpv_request_log_messages(m,"error");
  if(mpv_initialize(m)<0) return 2;
  mpv_render_param p[]={{MPV_RENDER_PARAM_API_TYPE,MPV_RENDER_API_TYPE_SW},{0}};
  if(mpv_render_context_create(&r,m,p)<0) return 3;
  mpv_render_context_set_update_callback(r,up,NULL); return 0; }
int mpv_play(host*h,int maxw,int maxh,int threads){
  char th[16]; snprintf(th,sizeof th,"%d",threads); mpv_set_option_string(m,"vd-lavc-threads",th);
  if(mpv_stream_cb_add_ro(m,"kyubi",h,op)<0) return 4;
  const char*cmd[]={"loadfile","kyubi://x",NULL}; mpv_command(m,cmd);
  int64_t w=0,hh=0; uint8_t*buf=NULL; int open=0,rc=0,firsterr=0;
  for(;;){ double to; int q=h->seek(h->ctx,&to); if(q<0) break;
    if(q>0){ char t[32]; snprintf(t,sizeof t,"%f",to); const char*c[]={"seek",t,"absolute+exact",NULL}; mpv_command_async(m,1,c); }
    int woke=SEMW(wake,5);
    for(;;){ mpv_event*e=mpv_wait_event(m,0); if(e->event_id==MPV_EVENT_NONE) break;
      if(e->event_id==MPV_EVENT_LOG_MESSAGE){ mpv_event_log_message*l=e->data; if(verbose||firsterr++<6) say(h,"mpv %s: %.300s",l->prefix,l->text); }
      if(e->event_id==MPV_EVENT_FILE_LOADED){ char*a=mpv_get_property_string(m,"video-format"),*b=mpv_get_property_string(m,"audio-codec-name"),*d=mpv_get_property_string(m,"duration"),*f=mpv_get_property_string(m,"file-format"); say(h,"open %s video=%s audio=%s dur=%s",f?f:"?",a?a:"none",b?b:"none",d?d:"-1"); mpv_free(a);mpv_free(b);mpv_free(d);mpv_free(f); open=1; }
      if(e->event_id==MPV_EVENT_VIDEO_RECONFIG){ int64_t dw=0,dh=0; mpv_get_property(m,"dwidth",MPV_FORMAT_INT64,&dw); mpv_get_property(m,"dheight",MPV_FORMAT_INT64,&dh); if(dw>0&&dh>0){ if(dw>maxw||dh>maxh){ if(dw*maxh>dh*maxw){ dh=dh*maxw/dw; dw=maxw; } else { dw=dw*maxh/dh; dh=maxh; } if(dw<1)dw=1; if(dh<1)dh=1; } if(dw!=w||dh!=hh){ w=dw; hh=dh; free(buf); buf=malloc((size_t)w*hh*4+64); } } }
      if(e->event_id==MPV_EVENT_END_FILE){ mpv_event_end_file*x=e->data; if(x->reason==MPV_END_FILE_REASON_ERROR){ say(h,"error: %s",mpv_error_string(x->error)); rc=5; } goto out; } }
    if(woke&&(mpv_render_context_update(r)&MPV_RENDER_UPDATE_FRAME)){ if(!w){ int one[2]={16,16}; size_t st=64; static uint8_t b[64*16]; int skip=1; mpv_render_param p[]={{MPV_RENDER_PARAM_SW_SIZE,one},{MPV_RENDER_PARAM_SW_FORMAT,"bgr0"},{MPV_RENDER_PARAM_SW_STRIDE,&st},{MPV_RENDER_PARAM_SW_POINTER,b},{MPV_RENDER_PARAM_SKIP_RENDERING,&skip},{0}}; mpv_render_context_render(r,p); continue; }
      int s[2]={(int)w,(int)hh}; size_t st=w*4; int block=0; mpv_render_param p[]={{MPV_RENDER_PARAM_SW_SIZE,s},{MPV_RENDER_PARAM_SW_FORMAT,"bgr0"},{MPV_RENDER_PARAM_SW_STRIDE,&st},{MPV_RENDER_PARAM_SW_POINTER,buf},{MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,&block},{0}};
      mpv_render_context_render(r,p); double pts=0; mpv_get_property(m,"time-pos/full",MPV_FORMAT_DOUBLE,&pts); h->video(h->ctx,pts,(int)w,(int)hh,(int)st,buf); mpv_render_context_report_swap(r); } }
out: { int64_t a=0,b=0; mpv_get_property(m,"frame-drop-count",MPV_FORMAT_INT64,&a); mpv_get_property(m,"decoder-frame-drop-count",MPV_FORMAT_INT64,&b); say(h,"end drops=%lld decoder_drops=%lld",(long long)a,(long long)b); }
  return rc; }
