// Scribe output. The desired image stays grayscale. Only the live preview
// is quantized to black/white; DU can leave gray target pixels untouched.
#include <time.h>
#include <stdlib.h>
#include <pthread.h>
typedef struct { int x0,y0,x1,y1; } Box;
static const Box full={0,0,W,H};
static int empty(Box b){return b.x1<=b.x0 || b.y1<=b.y0;}
static Box merge(Box a, Box b){
    if(empty(a))return b;
    if(empty(b))return a;
    return (Box){a.x0<b.x0?a.x0:b.x0,a.y0<b.y0?a.y0:b.y0,
                 a.x1>b.x1?a.x1:b.x1,a.y1>b.y1?a.y1:b.y1};
}
static uint64_t ms(void){
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC,&now);
    return (uint64_t)now.tv_sec*1000+now.tv_nsec/1000000;
}
static uint8_t target[H*W];
// The clock and Home search box are tiny or thin. Remember what we actually
// submitted here, including DU previews and deferred toolbar changes. Reading
// the desired gray image instead would mistake our own live ink for a redraw.
#define HEADER_ROWS 416
static uint8_t header[HEADER_ROWS*W];
static uint64_t next_body, retry_after, last_repair;
static unsigned header_repairs,header_scans,body_scans;
static uint64_t fast_until,verify_at,next_check;
static bool economy,reported_damage,can_probe;
static const char *session;
static bool session_path(char *out,size_t n,const char *name){
    if(!session)return false;
    int len=snprintf(out,n,"%s/%s",session,name);
    return len>0 && (size_t)len<n;
}
static bool has_marker(const char *name){
    char p[256];
    return session_path(p,sizeof p,name)&&access(p,F_OK)==0;
}
static bool mark_session(const char *name){
    char p[256];
    if(!session_path(p,sizeof p,name))return false;
    int fd=open(p,O_CREAT|O_WRONLY|O_CLOEXEC,0600);
    if(fd<0)return false;
    close(fd);
    return true;
}

// A page-wide overwrite can be the PIN screen. Ask the parent for
// permission asynchronously and discard stale answers after a long stroke.
static bool authorized_repair(uint64_t now){
    if(!can_probe)return true;
    char path[256];
    if(!session_path(path,sizeof path,"approved"))return false;
    if(verify_at && now-verify_at<=1500 && unlink(path)==0){
        verify_at=0;
        return true;
    }
    if(!verify_at || now-verify_at>1500){
        unlink(path);
        if(mark_session("verify"))verify_at=now;
    }
    next_body=next_check=now+150;
    return false;
}
static Box pending, settle, buttons;
static bool drag_pending;
static uint64_t launched, activity, next_preview, clean_at;
static int first=1, display_failed, startup_done, repairs, repeated, previews, samples, drops, ink_frames;
static bool in_pen,refresh_requested;
static uint32_t pen_marker;
static const char *pen_file;

// FBInk requires that no standard update be in flight when entering the
// MTK handwriting mode. Track their completion away from the input loop.
// A missing marker, failed wait or backlog turns off this optional path.
#define WAIT_CAP 64
static struct {
    pthread_mutex_t lock;
    pthread_cond_t ready;
    pthread_t thread;
    uint32_t queue[WAIT_CAP];
    unsigned head, count;
    bool running, stop, failed;
} fence={.lock=PTHREAD_MUTEX_INITIALIZER,.ready=PTHREAD_COND_INITIALIZER};
static void *watch_updates(void *unused){
    (void)unused;
    pthread_mutex_lock(&fence.lock);
    while(!fence.stop){
        if(!fence.count){ pthread_cond_wait(&fence.ready,&fence.lock); continue; }
        uint32_t mark=fence.queue[fence.head];
        pthread_mutex_unlock(&fence.lock);
        int rc=fbink_wait_for_complete(fb,mark);
        pthread_mutex_lock(&fence.lock);
        fence.head=(fence.head+1)%WAIT_CAP;
        fence.count--;
        if(rc!=0){ fence.failed=true; break; }
    }
    pthread_mutex_unlock(&fence.lock);
    return NULL;
}
static int supported_pen(void){
    return screen.is_mtk && !screen.inverted_grayscale && screen.bpp==8 &&
        !strcmp(screen.device_platform,"Bellatrix3") && !strcmp(screen.device_name,"Scribe");
}
static void start_updates(void){
    pen_file=getenv("FOLIO_PEN_MARKER");
    if(supported_pen() && pen_file && !getenv("FOLIO_SAFE_MODE") && access("pen-mode-off",F_OK)!=0)
        fence.running=pthread_create(&fence.thread,NULL,watch_updates,NULL)==0;
    fprintf(stderr,"Folio Kindle: %s %s, handwriting mode %s\n",screen.device_name,
            screen.device_platform,fence.running?"available":"standard DU");
}
static void track_standard(uint32_t m){
    if(!fence.running)return;
    pthread_mutex_lock(&fence.lock);
    if(!m||fence.count>=WAIT_CAP)fence.failed=true;
    if(!fence.failed){
        fence.queue[(fence.head+fence.count)%WAIT_CAP]=m;
        fence.count++;
        pthread_cond_signal(&fence.ready);
    }
    pthread_mutex_unlock(&fence.lock);
}
static void try_pen(void){
    if(!fence.running||in_pen||!startup_done||display_failed)return;
    pthread_mutex_lock(&fence.lock);
    if(!fence.failed && !fence.count){
        // Record the mode before switching, so the supervisor can undo it
        // even if the process exits without running its normal cleanup.
        int f=open(pen_file,O_CREAT|O_WRONLY|O_CLOEXEC,0600);
        if(f>=0)close(f);
        if(f>=0 && fbink_mtk_toggle_pen_mode(fb,true)==0)in_pen=true;
        else { fence.failed=true; if(f>=0)unlink(pen_file); }
    }
    pthread_mutex_unlock(&fence.lock);
}
static void leave_pen(void){
    if(!in_pen)return;
    if(pen_marker && fbink_wait_for_complete(fb,pen_marker)!=0){
        pthread_mutex_lock(&fence.lock);
        fence.failed=true;
        pthread_mutex_unlock(&fence.lock);
    }
    if(fbink_mtk_toggle_pen_mode(fb,false)!=0)display_failed=1;
    else unlink(pen_file);
    pen_marker=0;
    in_pen=false;
}
static void end_updates(void){
    leave_pen();
    if(fence.running){
        pthread_mutex_lock(&fence.lock);
        fence.stop=true;
        pthread_cond_signal(&fence.ready);
        pthread_mutex_unlock(&fence.lock);
        pthread_join(fence.thread,NULL);
    }
    if(!first)fprintf(stderr,"Screen guard: %u header scans, %u body scans, %u header repairs\n",
                      header_scans,body_scans,header_repairs);
    if(!first)fprintf(stderr,"Folio frames: %d segments, %d DU (%d pen), %d overruns, %d screen repairs, fence error %d\n",
                      samples,previews,ink_frames,drops,repairs,(int)fence.failed);
}
// Emergency cleanup of a known interrupted pen session, before the stock
// framebuffer is restored. No grabbing input or changing system services.
int folio_reset_pen(void){
    if(!getenv("FOLIO_PEN_MARKER"))return -1;
    cfg.is_quiet=true;
    fb=fbink_open();
    if(fb<0)return -1;
    int rc=-1;
    if(fbink_init(fb,&cfg)>=0){
        fbink_get_state(&cfg,&screen);
        if(supported_pen())rc=fbink_mtk_toggle_pen_mode(fb,false);
    }
    fbink_close(fb);
    return rc;
}
static void pixel(uint8_t *p, uint8_t g){
    if(screen.inverted_grayscale)g=255-g;
    p[0]=g;
    if(screen.bpp==32){p[1]=p[2]=g;p[3]=255;}
}
static void copy_gray(Box b){
    int step=screen.bpp/8;
    for(int y=b.y0;y<b.y1;y++){
        uint8_t *line=mem+y*screen.scanline_stride;
        const uint8_t *src=target+y*W;
        if(y<HEADER_ROWS)memcpy(header+y*W+b.x0,src+b.x0,b.x1-b.x0);
        if(step==1 && !screen.inverted_grayscale)
            memcpy(line+b.x0,src+b.x0,b.x1-b.x0);
        else for(int x=b.x0;x<b.x1;x++)pixel(line+x*step,src[x]);
    }
}
static void update(Box b,int fast,int flash){
    if(empty(b)||display_failed)return;
    if(!fast){leave_pen(); if(display_failed)return; copy_gray(b);}
    int x=b.x0&~7, y=b.y0&~7, r=(b.x1+7)&~7, d=(b.y1+7)&~7;
    if(r>W)r=W;
    if(d>H)d=H;
    cfg.wfm_mode=flash?WFM_GC16:fast?WFM_DU:WFM_GL16;
    cfg.is_flashing=flash;
    if(fbink_refresh(fb,y,x,r-x,d-y,&cfg)<0){
        display_failed=1;
        return;
    }
    if(fast)previews++;
    uint32_t m=fbink_get_last_marker();
    if(in_pen){
        ink_frames++;
        pen_marker=m;
        if(!m)display_failed=1;
    }else track_standard(m);
}
// A pan moves several million pixels. Let the input loop skip preparing
// a frame while the panel is busy, without ever throttling ink or lift.
int folio_drag_busy(void){
    if(!fence.running||(!src[0].sent&&!src[1].sent))return 0;
    pthread_mutex_lock(&fence.lock);
    bool behind=!fence.failed && fence.count>=2;
    pthread_mutex_unlock(&fence.lock);
    return behind;
}
static void drain_preview(uint64_t now){
    if(empty(pending))return;
    // Large moves can take longer than a frame. Keep the newest pixels in
    // the pending region instead of queuing a trail of stale positions.
    if(drag_pending&&folio_drag_busy()){next_preview=now+8;return;}
    update(pending,1,0);
    drag_pending=false;
    pending=(Box){0};
    next_preview=now+(in_pen?8:16);
}
static uint8_t bw(uint8_t gray,int x,int y,int mode){
    // Solid cores even with antialiased edges. Dither the lighter tools.
    static const unsigned char pattern[16]={0,8,2,10,12,4,14,6,3,11,1,9,15,7,13,5};
    if(mode==2||gray<128||gray>=245)return gray<150?0:255;
    return gray<=pattern[(y&3)*4+(x&3)]*16+8?0:255;
}
// Wait for the menu to close so a forced cleanup shows the notebook.
void folio_request_refresh(void){refresh_requested=true;}
// 0 regular UI, 1 live ink, 2 text row, 3 deferred undo/redo indicators,
// 4 lasso or navigation. Live DU without switching on MTK pen mode.
// Its final mode-0 frame settles the entire path, even after a reversal.
void folio_display(const uint8_t *data,int x,int y,int w,int h,int mode){
    if(!mem||x<0||y<0||w<=0||h<=0||w>W-x||h>H-y||display_failed)return;
    uint64_t now=ms();
    if(first){
        memcpy(target,data,sizeof target);
        update(full,0,1);
        first=0;
        launched=activity=now;
        next_check=next_body=now+250;
        retry_after=last_repair=0;
        repeated=startup_done=0;
        fast_until=header_scans=body_scans=0;
        economy=reported_damage=false;
        return;
    }
    if(mode==1)samples++;
    Box diff={0};
    int step=screen.bpp/8;
    for(int j=y;j<y+h;j++){
        const uint8_t *line=data+j*W;
        uint8_t *old=target+j*W;
        if(!memcmp(old+x,line+x,w))continue;
        int l=x, r=x+w;
        while(l<r&&old[l]==line[l])l++;
        while(r>l&&old[r-1]==line[r-1])r--;
        if(mode==1||mode==2||mode==4){
            uint8_t *dst=mem+j*screen.scanline_stride;
            for(int k=l;k<r;k++)if(line[k]!=old[k]){
                uint8_t g=bw(line[k],k,j,mode);
                if(j<HEADER_ROWS)header[j*W+k]=g;
                pixel(dst+k*step,g);
            }
        }
        memcpy(old+l,line+l,r-l);
        diff=merge(diff,(Box){l,j,r,j+1});
    }
    if(mode==3){buttons=merge(buttons,diff);return;}
    if(mode==0){
        Box b=merge(diff,merge(settle,buttons));
        pending=settle=buttons=(Box){0};
        drag_pending=false;
        clean_at=0;
        if(refresh_requested){
            refresh_requested=false;
            startup_done=1;
            retry_after=0;
            update(full,0,1);
        }else update(b,0,0);
        return;
    }
    if(empty(diff))return;
    if(mode==1)try_pen();
    else leave_pen();
    drag_pending=mode==4;
    pending=merge(pending,diff);
    settle=merge(settle,diff);
    clean_at=now+(mode==1?1300:750);
    if(now>=next_preview)drain_preview(now);
}
// A minute change can rewrite just a few pixels between the old grid
// samples. Check the entire header, including the rightmost column. A clean
// Scribe scan is 416 small memcmps, with no panel refresh or extra drawing.
static bool changed_pixel(const uint8_t *src,uint8_t gray,int step){
    if(screen.inverted_grayscale)gray=255-gray;
    return src[0]!=gray||(step==4&&(src[1]!=gray||src[2]!=gray));
}
static Box header_damage(void){
    int step=screen.bpp/8;
    Box damage={0};
    for(int y=0;y<HEADER_ROWS;y++){
        const uint8_t *line=mem+y*screen.scanline_stride,*ref=header+y*W;
        if(step==1&&!screen.inverted_grayscale&&!memcmp(line,ref,W))continue;
        int l=0,r=W;
        while(l<r&&!changed_pixel(line+l*step,ref[l],step))l++;
        if(l==r)continue;
        while(r>l+1&&!changed_pixel(line+(r-1)*step,ref[r-1],step))r--;
        damage=merge(damage,(Box){l,y,r,y+1});
    }
    return damage;
}
static void check_screen(uint64_t now){
    if(first||display_failed||now<next_check||now<retry_after)return;
    bool quiet=!clean_at && empty(buttons) && empty(settle) && now-activity>=450;
    bool early=now-launched<12000;
    // Retain the short launch interval and the full header comparison.
    // A single leak restores the fast schedule for longer than a clock tick.
    bool slow=!early && quiet && now>=fast_until && has_marker("quiet");
    if(slow!=economy){
        economy=slow;
        if(!slow && next_body>now+2500)next_body=now+2500;
    }
    next_check=now+(early?250:economy?1500:500);
    header_scans++;
    Box damage=header_damage();
    bool body=false;
    if(quiet && (now>=next_body || !empty(damage))){
        body_scans++;
        next_body=now+(early?750:economy?5000:2500);
        int step=screen.bpp/8;
        for(int y=HEADER_ROWS;y<H&&!body;y+=24){
            const uint8_t *line=mem+y*screen.scanline_stride;
            for(int x=4;x<W;x+=24){
                if(changed_pixel(line+x*step,target[y*W+x],step)){body=true;break;}
            }
        }
    }
    if(verify_at && !quiet)return;
    if(body && !authorized_repair(now))return;
    if(!body)verify_at=0;
    // A late launcher waveform can leave a visible image even when memory
    // already matches. Settle once, after the Library has had time to close.
    bool startup=!startup_done && quiet && now-launched>=2400;
    if(!body&&empty(damage)){
        repeated=0;
        if(startup){startup_done=1;update(full,0,1);}
        return;
    }
    if(economy)fprintf(stderr,"Screen guard: damage during quiet mode, resuming fast checks\n");
    economy=false;
    fast_until=now+90000;
    next_check=now+(early?250:500);
    if(next_body>now+2500)next_body=now+2500;
    // A late Library frame alone is not a reason to pause a window manager.
    if(!reported_damage && now-launched>=2400 && !empty(damage))
        reported_damage=mark_session("damage");
    // Intermittent clock updates must never exhaust a session-wide budget.
    // Back off a continuously competing writer, then recheck automatically.
    if(!last_repair||now-last_repair>6000)repeated=0;
    if(repeated<6)repeated++;
    last_repair=now;
    retry_after=now+((uint64_t)(body?1500:250)<<(repeated-1));
    if(retry_after>now+5000)retry_after=now+5000;
    repairs++;
    if(body||startup){
        // Avoid repeated flashes on a panel that reads back incorrectly.
        // A quiet read resets the burst counter, even on a long session.
        if(repeated>=3 && startup_done){
            update(full,0,0);
            return;
        }
        if(now-launched>=1200)startup_done=1;
        fprintf(stderr,"Screen overwritten: page repair %d\n",repairs);
        update(full,0,1);
    }else{
        // Stay in grayscale and refresh only the damaged region, padded for
        // the update controller. Never do this in the middle of a stroke.
        damage.x0 &= ~7; damage.y0 &= ~7;
        damage.x1=(damage.x1+7)&~7; damage.y1=(damage.y1+7)&~7;
        if(damage.x1>W)damage.x1=W;
        header_repairs++;
        if(header_repairs<=3||header_repairs%30==0)
            fprintf(stderr,"Screen overwritten: header repair %u, rows %d-%d\n",
                    header_repairs,damage.y0,damage.y1-1);
        update(damage,0,0);
    }
}
static int service_display(void){
    uint64_t now=ms();
    if(!empty(pending)&&now>=next_preview)drain_preview(now);
    if(!src[0].sent&&!src[1].sent){
        if(clean_at && now>=clean_at){
            update(settle,0,0);
            update(buttons,0,0);
            settle=buttons=(Box){0};
            clean_at=0;
        }
        // A typing burst should not suppress clock repair until typing stops.
        if(empty(pending))check_screen(now);
    }
    if(!empty(pending))return next_preview<=now?0:(int)(next_preview-now);
    return 35;
}
