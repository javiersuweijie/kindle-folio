// Portrait Scribe display and input driver. The only shared rendering interface is a grayscale plane.
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <fcntl.h>
#include <string.h>
#include <poll.h>
#include <errno.h>
#include <sys/stat.h>
#include <sys/ioctl.h>
#include <unistd.h>
#include <linux/input.h>
#include "fbink.h"
#define W 1860
#define H 2480
static int fb=-1;
static unsigned char *mem;
static FBInkConfig cfg;
static FBInkState screen;
typedef struct {
    int fd,event_id,slot,down,sent,near,rubber,x,y,p;
    int has_contact, tool, lost, cursor, count, suppressed;
    struct input_event events[96];
    struct input_absinfo ax,ay,ap;
} Source;
static Source src[4]={{.fd=-1},{.fd=-1},{.fd=-1},{.fd=-1}};
#include "refresh.h"
static int is_down(const unsigned char *bits,int code){return (bits[code/8]>>(code%8))&1;}
static int scale(int value,struct input_absinfo axis,int range){
    if(axis.maximum<=axis.minimum)return 0;
    int u=(int)((int64_t)(value-axis.minimum)*(range-1)/(axis.maximum-axis.minimum));
    return u<0?0:u>=range?range-1:u;
}
// The virtual key proxy advertises unrelated capabilities. Never take the
// system power key, keyboards or indirect pointers as the capacitive panel.
static int classify(const char *name,const unsigned char *keys,const unsigned char *abs,
                    const unsigned char *props){
    if(strstr(name,"kindle-input-pt")||is_down(keys,KEY_A))return -1;
    if(is_down(keys,KEY_POWER))
        return is_down(abs,ABS_X)||is_down(abs,ABS_MT_POSITION_X)?-1:2;
    if(is_down(keys,BTN_TOOL_PEN)&&is_down(abs,ABS_X)&&is_down(abs,ABS_Y))return 0;
    if(is_down(props,INPUT_PROP_POINTER)&&!is_down(props,INPUT_PROP_DIRECT))return -1;
    if(is_down(abs,ABS_MT_POSITION_X)&&is_down(abs,ABS_MT_POSITION_Y)
        &&is_down(abs,ABS_MT_TRACKING_ID))return 1;
    return -1;
}
static int find_inputs(void){
    struct stat panel;
    bool linked=stat("/dev/input/touch",&panel)==0 && S_ISCHR(panel.st_mode);
    int panels=0;

    for(int i=0;i<48;i++){
        char path[64],name[160]={0};
        snprintf(path,sizeof(path),"/dev/input/event%d",i);
        int fd=open(path,O_RDONLY|O_NONBLOCK|O_CLOEXEC);
        if(fd<0)continue;
        ioctl(fd,EVIOCGNAME(sizeof(name)-1),name);
        unsigned char keys[128]={0},abs[16]={0},props[8]={0};
        ioctl(fd,EVIOCGBIT(EV_KEY,sizeof(keys)),keys);
        ioctl(fd,EVIOCGBIT(EV_ABS,sizeof(abs)),abs);
        ioctl(fd,EVIOCGPROP(sizeof(props)),props);
        int id=classify(name,keys,abs,props);
        int ax=id==1?ABS_MT_POSITION_X:ABS_X,ay=id==1?ABS_MT_POSITION_Y:ABS_Y;
        if(id<0){close(fd);continue;}
        Source s={.fd=fd,.event_id=i,.has_contact=is_down(keys,BTN_TOUCH)};
        if(id!=2){
            if(ioctl(fd,EVIOCGABS(ax),&s.ax)<0||ioctl(fd,EVIOCGABS(ay),&s.ay)<0){close(fd);continue;}
            ioctl(fd,EVIOCGABS(ABS_PRESSURE),&s.ap);
        }
        fprintf(stderr,"%s %s %d x %d\n",path,name,s.ax.maximum,s.ay.maximum);
        if(id==1){
            struct stat st;
            if(linked && (fstat(fd,&st)!=0||st.st_rdev!=panel.st_rdev)){close(fd);continue;}
            panels++;
        }
        // Prefer a calibrated pen channel. Leave the underlying pressure channel ungrabbed.
        if(id==0 && src[0].fd>=0){
            if(s.ax.maximum<src[0].ax.maximum){Source t=src[0];src[0]=s;s=t;}
            id=3;
        }
        if(src[id].fd>=0){close(fd);continue;}
        src[id]=s;
    }
    if(panels>1){
        fprintf(stderr,"Multiple touchscreens without a unique /dev/input/touch; refusing capture\n");
        return -4;
    }
    return 0;
}
static int grab_inputs(void){
    for(int i=0;i<2;i++){
        if(ioctl(src[i].fd,EVIOCGRAB,1)<0){
            fprintf(stderr,"Exclusive %s event%d failed: %s\n",i?"touch":"pen",
                    src[i].event_id,strerror(errno));
            // Also closed by the device guard, including partial initialization.
            if(i)ioctl(src[0].fd,EVIOCGRAB,0);
            return -5;
        }
    }
    fprintf(stderr,"Exclusive input: pen event%d, touch event%d; power ungrabbed\n",
            src[0].event_id,src[1].event_id);
    return 0;
}
static const char *backup,*sleep_file;
static bool power_exit;
static uint64_t next_power_check;
static int64_t awake_offset;
static int64_t sleep_offset(void){
    struct timespec boot;
    if(clock_gettime(CLOCK_BOOTTIME,&boot)!=0)return 0;
    return (int64_t)boot.tv_sec*1000+boot.tv_nsec/1000000-(int64_t)ms();
}
// One optional sleep image from the supervisor. Never initialize the editor,
// open input devices or start the handwriting/update machinery here.
static bool still_sleeping(int notice,int64_t boot,int button){
    char buf[512];
    ssize_t n=pread(notice,buf,sizeof buf,0);
    // Rust validated the payload. Reject an appended wake or partial line,
    // including one received while the framebuffer was being mapped.
    if(llabs(sleep_offset()-boot)>200)return false;
    if(button)return n==0;
    return n>=18 && n<(ssize_t)sizeof buf &&
        !memcmp(buf,"goingToScreenSaver",18) && !memchr(buf,'\n',n-1);
}
int folio_sleep_card(const uint8_t *data,size_t len,int notice,int64_t boot,int button,int check){
    if(!data||len!=W*H||!still_sleeping(notice,boot,button))return -1;
    int fd=fbink_open();
    if(fd<0)return -1;
    int rc=-1;
    FBInkConfig card={.is_quiet=true,.is_flashing=true,.wfm_mode=WFM_GC16};
    if(fbink_init(fd,&card)<0)goto done;
    fbink_get_state(&card,&screen);
    size_t stride=screen.scanline_stride,bytes=0;
    if(!supported_pen()||screen.screen_width!=W||screen.screen_height!=H||
       stride<W||stride>9216)goto done;
    unsigned char *dst=fbink_get_fb_pointer(fd,&bytes);
    if(!dst||bytes<stride*H||!still_sleeping(notice,boot,button))goto done;
    // Two bounded checks for a late native frame. A matching buffer
    // requires no panel transaction. Verify again before writing.
    if(check){
        size_t y=0;
        while(y<H && !memcmp(dst+y*stride,data+y*W,W))y++;
        if(y==H){rc=1;goto done;}
    }
    for(size_t y=0;y<H;y++){
        if(y%128==0&&!still_sleeping(notice,boot,button))goto done;
        memcpy(dst+y*stride,data+y*W,W);
    }
    // Do not block the wake listener waiting on a suspended display driver.
    if(still_sleeping(notice,boot,button))rc=fbink_refresh(fd,0,0,W,H,&card);
done:
    fbink_close(fd);
    return rc;
}
static bool power_notice(void){
    char path[256],line[80]={0};
    struct stat st;
    if(!session_path(path,sizeof path,"notice")||stat(path,&st)!=0||st.st_size<=0)return false;
    int fd=open(path,O_RDONLY|O_CLOEXEC);
    if(fd<0)return false;
    ssize_t n=read(fd,line,sizeof line-1);
    close(fd);
    return n>0 && (!strncmp(line,"goingToScreenSaver",18)||!strncmp(line,"outOfScreenSaver",16));
}
static bool sleep_requested(void){
    struct stat st;
    if(!sleep_file||stat(sleep_file,&st)!=0||st.st_size<=0)return false;
    // Some firmware prints help on stdout for an unsupported command.
    // Only a real power notification may end an editing session.
    int fd=open(sleep_file,O_RDONLY|O_CLOEXEC);
    if(fd<0)return false;
    char event[256]={0};
    ssize_t n=read(fd,event,sizeof(event)-1);
    close(fd);
    return n>0 && !strncmp(event,"goingToScreenSaver",18);
}
// Only a real down edge supplies this evidence. A kernel wake, loss
// of a listener, or a status check must never masquerade as KEY_POWER.
static void power_button(void){
    power_exit=true;
    char path[256];
    if(!session_path(path,sizeof path,"power"))return;
    int fd=open(path,O_WRONLY|O_CREAT|O_TRUNC|O_CLOEXEC,0600);
    if(fd>=0){ssize_t n=write(fd,"button",6);(void)n;close(fd);}
}
int folio_yielding(void){
    if(!power_exit && (sleep_requested() || (session && (power_notice() ||
       sleep_offset()-awake_offset>200)))) power_exit=true;
    Source *p=&src[2];
    if(p->fd>=0){
        struct input_event events[16];
        ssize_t n=read(p->fd,events,sizeof events);
        for(int i=0;i<n/(ssize_t)sizeof(events[0]);i++)
            if(events[i].type==EV_KEY&&events[i].code==KEY_POWER&&events[i].value==1)
                power_button();
    }
    if(power_exit && session && !has_marker("power"))mark_session("power");
    return power_exit;
}
int folio_init(int check_only){
    cfg.is_quiet=true;
    fb=fbink_open();
    if(fb<0||fbink_init(fb,&cfg)<0)return -1;
    fbink_get_state(&cfg,&screen);
    fprintf(stderr,"Screen %u x %u, %u bpp\n",screen.screen_width,screen.screen_height,screen.bpp);
    if(screen.screen_width!=W||screen.screen_height!=H||(screen.bpp!=8&&screen.bpp!=32))return -2;
    if(screen.scanline_stride<W*(screen.bpp/8)||screen.scanline_stride>9216)return -3;
    if(find_inputs()<0)return -4;
    if(src[0].fd<0||src[1].fd<0)return -4;
    for(int i=0;i<2;i++){
        if(src[i].ax.maximum<=src[i].ax.minimum||src[i].ay.maximum<=src[i].ay.minimum)return -4;
    }
    if(check_only){
        const char *probe=getenv("FOLIO_SCRIBE_PROBE");
        if(probe && supported_pen() && src[2].fd>=0){
            int fd=open(probe,O_WRONLY|O_CREAT|O_EXCL|O_CLOEXEC,0600);
            if(fd>=0)close(fd);
        }
        return 0;
    }
    size_t bytes=0;
    mem=fbink_get_fb_pointer(fb,&bytes);
    if(!mem||screen.scanline_stride<W*(screen.bpp/8)||bytes<(size_t)screen.scanline_stride*H)return -3;
    session=getenv("FOLIO_SESSION");
    sleep_file=getenv("FOLIO_SLEEP_EVENT");
    awake_offset=sleep_offset();
    can_probe=has_marker("can-probe");
    if(folio_yielding())return -6;
    if(grab_inputs()<0)return -5;
    backup=getenv("FOLIO_PANEL_BACKUP");
    start_updates();
    return 0;
}
// Restore the panel before returning input. A late tap during notebook flush
// or the final refresh must not click something behind the Folio window.
// Keep the supervisor's copy until FBInk confirms a completed handoff.
static void handoff(void){
    if(!backup)return;
    if(folio_yielding()){
        unlink(backup);
        fprintf(stderr,"Power transition: yielding screen to Kindle\n");
        return;
    }
    if(!mem||first||display_failed)return;
    if(session){
        // Keep touch exclusive while the parent checks fresh power state.
        // Never assume a timeout means an unlocked screen.
        if(!mark_session("request"))return;
        uint64_t until=ms()+1600;
        while(!has_marker("permit") && ms()<until && !folio_yielding())usleep(20000);
        if(folio_yielding()||!has_marker("permit"))return;
    }
    size_t size=(size_t)screen.scanline_stride*H;
    int fd=open(backup,O_RDONLY|O_CLOEXEC);
    if(fd<0)return;
    struct stat st;
    size_t n=0;
    if(fstat(fd,&st)==0 && S_ISREG(st.st_mode) && st.st_size>=(off_t)size){
        while(n<size){
            if(folio_yielding())break;
            size_t chunk=size-n;
            if(chunk>262144)chunk=262144;
            ssize_t got=read(fd,mem+n,chunk);
            if(got<0&&errno==EINTR)continue;
            if(got<=0)break;
            n+=(size_t)got;
        }
    }
    close(fd);
    if(n!=size||folio_yielding())return;
    cfg.wfm_mode=WFM_GC16;
    cfg.is_flashing=true;
    if(fbink_refresh(fb,0,0,W,H,&cfg)<0)return;
    uint32_t m=fbink_get_last_marker();
    if(m&&fbink_wait_for_complete(fb,m)==0){
        unlink(backup);
        fprintf(stderr,"Panel restored before releasing input\n");
    }
}
void folio_finish(void){
    end_updates();
    handoff();
    mem=NULL;
    for(int i=0;i<4;i++)if(src[i].fd>=0){
        close(src[i].fd);
        src[i].fd=-1;
    }
    if(session)mark_session("released");
    if(fb>=0)fbink_close(fb);
}

// A dropped evdev frame is incomplete. Skip to the boundary, then read
// current contact and axes rather than replaying stale button transitions.
static void resync(Source *s,int j){
    struct input_absinfo v;
    unsigned char keys[128]={0};
    s->cursor=s->count;
    if(ioctl(s->fd,EVIOCGABS(j==1?ABS_MT_POSITION_X:ABS_X),&v)==0)s->x=v.value;
    if(ioctl(s->fd,EVIOCGABS(j==1?ABS_MT_POSITION_Y:ABS_Y),&v)==0)s->y=v.value;
    if(ioctl(s->fd,EVIOCGABS(ABS_PRESSURE),&v)==0)s->p=v.value;
    if(ioctl(s->fd,EVIOCGKEY(sizeof keys),keys)<0)s->p=0;
    s->down=is_down(keys,BTN_TOUCH);
    s->tool=is_down(keys,BTN_TOOL_PEN);
    s->rubber=is_down(keys,BTN_TOOL_RUBBER);
    if(j==1){s->slot=0;s->suppressed=1;}
}
// May have received a Library tap or another contact while loading books.
// Discard those packets and ignore any held tip/finger up to its first lift.
void folio_ready(void){
    for(int j=0;j<4;j++){
        Source *s=&src[j];
        if(s->fd<0||j==2)continue;
        for(int k=0;k<32;k++)if(read(s->fd,s->events,sizeof s->events)<=0)break;
        resync(s,j);
        s->near=s->tool||s->rubber;
        if(j==1&&!s->has_contact){
            struct input_absinfo v;
            if(ioctl(s->fd,EVIOCGABS(ABS_MT_TRACKING_ID),&v)==0)s->down=v.value>=0;
        }else if(j==0&&!s->has_contact)s->down=s->near&&s->p>s->ap.minimum;
        s->suppressed=s->down;
    }
}
static int consume(Source *s, int j,struct input_event e,int *out){
    if(j==2){
        if(e.type!=EV_KEY||e.code!=KEY_POWER||e.value!=1)return 0;
        power_button();
        return 6;
    }
    if(e.type==EV_SYN && e.code==SYN_DROPPED){s->lost=1; drops++; return 0;}
    if(s->lost){
        if(e.type!=EV_SYN||e.code!=SYN_REPORT)return 0;
        s->lost=0;
        resync(s,j);
    }
    if(e.type==EV_ABS){
        if(e.code==ABS_MT_SLOT)s->slot=e.value;
        if(j==1&&s->slot!=0)return 0;
        if(e.code==(j==1?ABS_MT_POSITION_X:ABS_X))s->x=e.value;
        if(e.code==(j==1?ABS_MT_POSITION_Y:ABS_Y))s->y=e.value;
        if(e.code==ABS_PRESSURE)s->p=e.value;
        if(j==1&&e.code==ABS_MT_TRACKING_ID)s->down=e.value>=0;
    }
    if(e.type==EV_KEY){
        if(e.code==BTN_TOUCH&&(j!=1||!e.value))s->down=!!e.value;
        if(e.code==BTN_TOOL_PEN)s->tool=!!e.value;
        if(e.code==BTN_TOOL_RUBBER)s->rubber=!!e.value;
    }
    if(e.type!=EV_SYN||e.code!=SYN_REPORT)return 0;
    int previously_near=s->near;
    s->near=s->tool||s->rubber;
    if(j!=1){
        if(!s->has_contact)s->down=s->near && s->p>s->ap.minimum;
        else if(previously_near && !s->near)s->down=0;
    }
    if(j==3)return 0;
    if(j==0&&s->suppressed){s->suppressed=s->down;return 0;}
    if(j==1){
        if(src[0].near||src[0].down||src[3].near||s->suppressed){
            s->suppressed=s->down;
            if(s->sent){s->sent=0;return 5;}
            return 0;
        }
    }else if(s->near || s->down){
        src[1].suppressed=src[1].down;
        if(src[1].sent && !s->down){src[1].sent=0;return 5;}
        src[1].sent=0;
    }
    int phase=s->down?(s->sent?2:1):(s->sent?3:0);
    s->sent=s->down;
    if(!phase)return 0;
    out[0]=scale(s->x,s->ax,W);
    out[1]=scale(s->y,s->ay,H);
    Source *raw=src[3].fd>=0?&src[3]:s;
    out[2]=raw->p>raw->ap.minimum&&raw->ap.maximum>raw->ap.minimum?scale(raw->p,raw->ap,1001):500;
    out[3]=j==1;
    out[4]=j==0&&(s->rubber||raw->rubber);
    // Use the packet timestamp even when motion is buffered during a refresh.
#ifdef input_event_sec
    out[5]=(int)((uint32_t)e.input_event_sec*1000u+(uint32_t)e.input_event_usec/1000u);
#else
    out[5]=(int)((uint32_t)e.time.tv_sec*1000u+(uint32_t)e.time.tv_usec/1000u);
#endif
    activity=ms();
    return phase;
}
// Read evdev packets in blocks. Keep all SYN_REPORT coordinates in order;
// the display can combine refreshes without decimating handwriting.
// 0 idle, 1 down, 2 motion, 3 up, 4 quit, 5 cancel palm contact, 6 sleep.
int folio_input(int *out,int max_wait_ms){
    if(ms()>=next_power_check){
        next_power_check=ms()+100;
        if(folio_yielding())return 6;
    }
    int timeout=service_display();
    if(timeout>max_wait_ms)timeout=max_wait_ms;
    if(display_failed)return 4;
    struct pollfd fds[4];
    for(int i=0;i<4;i++){
        fds[i]=(struct pollfd){.fd=src[i].fd,.events=POLLIN};
        if(src[i].cursor<src[i].count)timeout=0;
    }
    if(poll(fds,4,timeout)<0)return 0;
    const int order[]={2,3,0,1};
    for(int k=0;k<4;k++){
        int j=order[k];
        if(fds[j].revents&(POLLHUP|POLLERR|POLLNVAL))return 4;
        Source *s=&src[j];
        if(s->cursor==s->count&&(fds[j].revents&POLLIN)){
            ssize_t n=read(s->fd,s->events,sizeof s->events);
            if(n<0&&(errno==EAGAIN||errno==EINTR))continue;
            if(n<=0)return 4;
            s->count=n/sizeof s->events[0];
            s->cursor=0;
        }
        while(s->cursor<s->count){
            int phase=consume(s,j,s->events[s->cursor++],out);
            if(phase)return phase;
        }
    }
    return 0;
}
