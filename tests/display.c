// Host-only FBInk stand-in. No framebuffer or input devices are opened.
// cc -O2 -pthread -ffunction-sections -fdata-sections -Wl,--gc-sections -Ikindle/FBInk tests/display.c -o /tmp/test-display
#define FBINK_FOR_KINDLE
#define FBINK_MINIMAL
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <stdatomic.h>
#include <sys/ioctl.h>
#include <linux/input.h>
#include <stdarg.h>
#include <errno.h>
// Simulate exclusive grabs only. Other input queries on fake fds fail.
static int grabs[4],ngrab,deny_touch;
static int test_ioctl(int fd,unsigned long req,...){
    if(req==EVIOCGRAB){
        va_list ap;
        va_start(ap,req);
        int on=va_arg(ap,int);
        va_end(ap);
        assert(ngrab<4);
        grabs[ngrab++]=on?fd:-fd;
        if(fd==16&&deny_touch){errno=EBUSY;return -1;}
        return 0;
    }
    errno=ENOTTY;return -1;
}
#define ioctl test_ioctl
#include "../kindle/display.c"
#undef ioctl

static uint8_t canvas[W*H], framebuffer[W*H*4];
static unsigned marker, flashes;
static bool stylus;
static atomic_bool busy;
static Box region;
int fbink_refresh(int fd,uint32_t top,uint32_t left,uint32_t width,uint32_t height,const FBInkConfig *restrict c){
    (void)fd;
    assert(!stylus || c->wfm_mode==WFM_DU);
    assert(left+width<=W && top+height<=H && width && height);
    region=(Box){left,top,left+width,top+height};
    if(c->is_flashing)flashes++;
    marker++;
    return 0;
}
uint32_t fbink_get_last_marker(void){return marker;}
int fbink_mtk_toggle_pen_mode(int fd,bool on){
    (void)fd;
    if(on)assert(!busy);
    stylus=on;return 0;
}
int fbink_wait_for_complete(int fd,uint32_t m){
    (void)fd;assert(m);
    while(busy)usleep(1000);
    return 0;
}
static void ready(void){
    for(int i=0;i<500;i++){
        pthread_mutex_lock(&fence.lock);
        unsigned n=fence.count;
        pthread_mutex_unlock(&fence.lock);
        if(!n)return;
        usleep(1000);
    }
    assert(!"update fence stalled");
}
static int point(int type,int code,int value){
    int out[6];
    return consume(&src[0],0,(struct input_event){.type=type,.code=code,.value=value},out);
}
static void events(void){
    Source *s=&src[0]; s->has_contact=1;
    point(EV_KEY,BTN_TOUCH,1);
    point(EV_KEY,BTN_TOOL_PEN,1);
    point(EV_KEY,BTN_TOOL_RUBBER,0);
    assert(point(EV_SYN,SYN_REPORT,0)==1);
    for(int i=0;i<500;i++){
        point(EV_ABS,ABS_X,i);
        assert(point(EV_SYN,SYN_REPORT,0)==2);
    }
    point(EV_KEY,BTN_TOUCH,0);
    assert(point(EV_SYN,SYN_REPORT,0)==3);
    s->has_contact=0;
    point(EV_ABS,ABS_PRESSURE,200);
    assert(point(EV_SYN,SYN_REPORT,0)==1);
    point(EV_SYN,SYN_DROPPED,0);
    point(EV_ABS,ABS_X,100);
    assert(point(EV_SYN,SYN_REPORT,0)==3 && !s->sent && s->x==499);
    int fds[2];assert(pipe(fds)==0);
    s->fd=fds[0]; s->has_contact=1; s->ax.maximum=W-1;
    struct input_event curve[164]={0};
    curve[0]=(struct input_event){.type=EV_KEY,.code=BTN_TOUCH,.value=1};
    curve[1]=(struct input_event){.type=EV_SYN};
    curve[1].time.tv_sec=5;curve[1].time.tv_usec=342000;
    for(int i=1;i<=80;i++)
        curve[i*2]=(struct input_event){.type=EV_ABS,.code=ABS_X,.value=i*2};
    curve[162]=(struct input_event){.type=EV_KEY,.code=BTN_TOUCH,.value=0};
    assert(write(fds[1],curve,sizeof curve)==sizeof curve);
    int out[6];
    assert(folio_input(out,1)==1 && out[5]==5342);
    for(int i=1;i<=80;i++)assert(folio_input(out,1)==2 && out[0]==i*2);
    assert(folio_input(out,1)==3);
    close(fds[0]);close(fds[1]);s->fd=-1;
}
#define SETBIT(a,k) ((a)[(k)/8]|=(1U<<((k)%8)))
static void input_routing(void){
    unsigned char keys[128]={0},abs[16]={0},props[8]={0};
    SETBIT(abs,ABS_MT_POSITION_X);SETBIT(abs,ABS_MT_POSITION_Y);
    SETBIT(abs,ABS_MT_TRACKING_ID);
    assert(classify("touch",keys,abs,props)==1);
    assert(classify("kindle-input-pt",keys,abs,props)==-1);
    SETBIT(props,INPUT_PROP_POINTER);
    assert(classify("mouse",keys,abs,props)==-1);
    SETBIT(props,INPUT_PROP_DIRECT);
    assert(classify("touch",keys,abs,props)==1);
    SETBIT(keys,KEY_POWER);
    assert(classify("proxy",keys,abs,props)==-1);
    memset(abs,0,sizeof abs);
    assert(classify("power",keys,abs,props)==2);
    memset(keys,0,sizeof keys);
    SETBIT(keys,BTN_TOOL_PEN);SETBIT(abs,ABS_X);SETBIT(abs,ABS_Y);
    assert(classify("stylus-custom",keys,abs,props)==0);
    src[0].fd=15;src[1].fd=16;src[2].fd=17;src[3].fd=18;
    deny_touch=1;
    assert(grab_inputs()==-5&&ngrab==3&&grabs[0]==15&&grabs[1]==16&&grabs[2]==-15);
    deny_touch=ngrab=0;
    assert(grab_inputs()==0&&ngrab==2&&grabs[0]==15&&grabs[1]==16);
    for(int i=0;i<4;i++)src[i]=(Source){.fd=-1};
    // Launch contacts do not become actions on the newly loaded page.
    src[0].suppressed=src[0].has_contact=1;
    point(EV_KEY,BTN_TOUCH,1);
    assert(!point(EV_SYN,SYN_REPORT,0));
    point(EV_KEY,BTN_TOUCH,0);
    assert(!point(EV_SYN,SYN_REPORT,0));
    int out[6];
    src[1].suppressed=1;
    struct input_event syn={.type=EV_SYN,.code=SYN_REPORT};
    struct input_event contact={.type=EV_ABS,.code=ABS_MT_TRACKING_ID,.value=1};
    consume(&src[1],1,contact,out);
    assert(!consume(&src[1],1,syn,out));
    contact.value=-1;
    consume(&src[1],1,contact,out);
    assert(!consume(&src[1],1,syn,out));
    contact.value=2;
    consume(&src[1],1,contact,out);
    assert(consume(&src[1],1,syn,out)==1&&out[3]);
    contact.value=-1;
    consume(&src[1],1,contact,out);
    assert(consume(&src[1],1,syn,out)==3);
}
static void test_handoff(void){
    char saved[]="/tmp/folio-handoff-XXXXXX";
    int fd=mkstemp(saved);assert(fd>=0);
    assert(write(fd,canvas,sizeof canvas)==sizeof canvas);
    close(fd);
    memset(mem,110,sizeof canvas);
    backup=saved;
    unsigned before=marker;
    handoff();
    assert(marker==before+1 && !memcmp(mem,canvas,sizeof canvas) && access(saved,F_OK)!=0);
    fd=open(saved,O_CREAT|O_WRONLY,0600);assert(fd>=0);
    assert(write(fd,canvas,sizeof canvas)==sizeof canvas);
    close(fd);
    memset(mem,26,sizeof canvas);
    int out[6];
    assert(consume(&src[2],2,(struct input_event){.type=EV_KEY,.code=KEY_POWER,.value=1},out)==6);
    handoff();
    assert(marker==before+1 && mem[0]==26 && access(saved,F_OK)!=0);
    power_exit=false;
    backup=NULL;
    char sleep[]="/tmp/folio-sleep-XXXXXX";
    fd=mkstemp(sleep);assert(fd>=0);
    sleep_file=sleep;
    assert(!sleep_requested());
    assert(write(fd,"usage: lipc",11)==11 && !sleep_requested());
    assert(lseek(fd,0,SEEK_SET)==0);
    assert(write(fd,"goingToScreenSaver",18)==18);close(fd);
    next_power_check=0;
    assert(folio_input(out,0)==6 && marker==before+1);
    unlink(sleep);sleep_file=NULL;power_exit=false;
}
// Ten simulated quiet minutes at each cadence, then intermittent damage
// while suppressed. Neither a clean scan nor a change of cadence may flash.
static void adaptive(void){
    char temp[]="/tmp/folio-guard-XXXXXX",path[256];
    assert(mkdtemp(temp));
    session=temp;
    unsigned initial=marker,original_flashes=flashes;
    uint64_t start=launched+10000000;
    for(int mode=0;mode<2;mode++){
        if(mode)assert(mark_session("quiet"));
        fast_until=next_check=next_body=retry_after=last_repair=0;
        activity=launched;
        header_scans=body_scans=0;
        clock_t cpu=clock();
        for(uint64_t t=0;t<600000;t+=10)check_screen(start+t);
        printf("10 minute quiet replay %s: %u header scans, %u body scans, %u refreshes, %.1f host CPU ms\n",
               mode?"suppressed":"compatibility",header_scans,body_scans,marker-initial,
               (double)(clock()-cpu)*1000/CLOCKS_PER_SEC);
        assert(marker==initial && header_scans==(mode?400u:1200u));
        // The 5-second body deadline is evaluated on a 1.5-second header tick.
        assert(body_scans==(mode?100u:240u));
        start+=600000;
    }
    assert(economy);
    for(int n=0;n<12;n++){
        uint64_t now=start+60000*n;
        // Time, a battery glyph, and the thin search underline.
        memset(mem+18*W+1450,77,87);
        memset(mem+6*W+1810,49,40);
        memset(mem+265*W+82,110,1630);
        check_screen(now);
        assert(!economy && next_check==now+500 && has_marker("damage"));
        assert(!memcmp(mem,canvas,W*HEADER_ROWS) && flashes==original_flashes);
        assert(region.y0==0 && region.y1==272);
        check_screen(now+500);
        ready();
    }
    assert(marker==initial+12);
    check_screen(start+800000);
    assert(economy && next_check==start+801500);
    assert(session_path(path,sizeof path,"quiet") && unlink(path)==0);
    check_screen(start+801500);
    assert(!economy && next_check==start+802000);
    assert(session_path(path,sizeof path,"damage") && unlink(path)==0);
    assert(session_path(path,sizeof path,"notice"));
    int fd=open(path,O_CREAT|O_WRONLY,0600);assert(fd>=0);
    assert(write(fd,"outOfScreenSaver",16)==16);
    close(fd);
    assert(power_notice() && unlink(path)==0);
    // A possible PIN screen is left completely alone while powerd is checked.
    can_probe=true;
    memset(mem,17,sizeof canvas);
    unsigned old=marker;
    next_check=next_body=0;
    check_screen(start+810000);
    assert(has_marker("verify") && marker==old && mem[0]==17);
    assert(session_path(path,sizeof path,"verify") && unlink(path)==0);
    assert(mark_session("approved"));
    check_screen(start+810200);
    assert(marker==old+1 && !has_marker("approved") && !memcmp(mem,canvas,sizeof canvas));
    ready();
    can_probe=false;
    assert(rmdir(temp)==0);
    session=NULL;
    puts("PASS clean adaptive schedule, clock, battery and search leaks, fast fallback, resume notice");
}
static int sleep_fd,card_closed,wake_during_map;
static size_t card_bytes;
int fbink_open(void){return 77;}
int fbink_init(int fd,const FBInkConfig *restrict conf){
    assert(fd==77&&conf->is_flashing&&conf->wfm_mode==WFM_GC16);return 0;
}
void fbink_get_state(const FBInkConfig *restrict conf,FBInkState *restrict out){
    (void)conf;assert(out==&screen);
}
unsigned char *fbink_get_fb_pointer(int fd,size_t *size){
    assert(fd==77);*size=card_bytes;
    if(wake_during_map)assert(write(sleep_fd,"outOfScreenSaver\n",17)==17);
    return framebuffer;
}
int fbink_close(int fd){assert(fd==77);card_closed++;return 0;}
static void test_sleep_card(void){
    FILE *f=tmpfile();assert(f);
    sleep_fd=fileno(f);
    assert(write(sleep_fd,"goingToScreenSaver 2\n",21)==21);
    const int64_t boot=sleep_offset();
    screen.screen_width=W;screen.screen_height=H;
    screen.scanline_stride=W+12;screen.bpp=8;screen.inverted_grayscale=false;
    memset(framebuffer,89,sizeof framebuffer);
    memset(canvas,244,sizeof canvas);
    canvas[W*H-1]=18;
    unsigned prior=marker;
    card_bytes=(W+12)*H-1;
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,0,0)<0);
    card_bytes++;
    assert(folio_sleep_card(canvas,sizeof canvas-1,sleep_fd,boot,0,0)<0);
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot-500,0,0)<0);
    screen.bpp=32;
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,0,0)<0);
    screen.bpp=8;
    assert(framebuffer[0]==89&&marker==prior);
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,0,0)==0);
    assert(marker==prior+1&&framebuffer[0]==244&&framebuffer[W]==89);
    assert(framebuffer[card_bytes-13]==18&&card_closed==3);
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,0,1)==1);
    assert(marker==prior+1);
    wake_during_map=1;framebuffer[0]=42;
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,0,0)<0);
    assert(framebuffer[0]==42&&marker==prior+1&&card_closed==5);
    wake_during_map=0;
    assert(ftruncate(sleep_fd,0)==0);
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,0,0)<0);
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,1,0)==0);
    assert(pwrite(sleep_fd,"outOfScreenSaver 1\n",19,0)==19);
    assert(folio_sleep_card(canvas,sizeof canvas,sleep_fd,boot,1,1)<0);
    fclose(f);
    puts("PASS sleep card, padded framebuffer, short buffer, suspend gap and wake during FBInk setup");
}
int main(void){
    input_routing();
    events();
    mem=framebuffer;
    screen.bpp=8;screen.scanline_stride=W;screen.is_mtk=1;
    strcpy(screen.device_name,"Scribe");strcpy(screen.device_platform,"Bellatrix3");
    char path[]="/tmp/test-folio-mode-XXXXXX";
    int fd=mkstemp(path);assert(fd>=0);close(fd);
    setenv("FOLIO_PEN_MARKER",path,1);
    start_updates();
    memset(canvas,252,sizeof canvas);
    busy=true;
    folio_display(canvas,0,0,W,H,0);
    assert(marker==1 && flashes==1 && !memcmp(canvas,mem,sizeof canvas));
    startup_done=1;try_pen();assert(!stylus);
    busy=false;ready();
    // Simulate the library writing its complete image on top after launch.
    memset(mem,33,sizeof canvas);
    check_screen(launched+900);
    assert(repairs==1 && !memcmp(canvas,mem,sizeof canvas) && flashes==2);
    memset(mem,99,110*W);
    check_screen(launched+2600);
    assert(repairs==2 && region.y1==112 && flashes==2 && !memcmp(canvas,mem,sizeof canvas));
    // One pixel and a two-row search line, both between old samples.
    // Check 40 minutes of occasional rewrites beyond the old lifetime cap.
    uint64_t t=launched+16000;
    for(int i=0;i<40;i++,t+=60000){
        mem[9*W+W-1]=33;
        check_screen(t);
        assert(region.x1==W && region.y1==16 && region.y0==8 && mem[9*W+W-1]==252);
        memset(mem+263*W+117,13,1510);
        check_screen(t+510);
        assert(region.y0==256 && region.y1==264 && mem[263*W+117]==252);
        check_screen(t+3000);
        ready();
    }
    assert(repairs==82 && flashes==2);
    // Sustained damage slows retries but heals after the writer stops.
    int before=repairs;
    for(int i=0;i<60;i++){
        mem[0]=32;
        check_screen(t+i*100);
    }
    assert(repairs>before && repairs-before<10);
    check_screen(t+14000);
    assert(mem[0]==252 && flashes==2);
    next_check=retry_after=last_repair=0;
    repeated=0;
    ready();
    // A queued move burst with no lost samples and a gray pen core.
    for(int x=300;x<680;x++){
        canvas[500*W+x]=20;
        folio_display(canvas,x,500,1,1,1);
        next_preview=ms()+16;
        assert(mem[500*W+x]==0);
    }
    assert(in_pen && stylus && previews==1 && !empty(pending));
    drain_preview(ms());
    assert(previews==2 && region.x1>=680);
    clean_at=1;service_display();
    assert(!stylus && !memcmp(canvas,mem,sizeof canvas) && access(path,F_OK)!=0);
    for(int x=20;x<82;x++)canvas[230*W+x]=21;
    next_preview=0;
    folio_display(canvas,0,230,1700,72,2);
    assert(!stylus && cfg.wfm_mode==WFM_DU && region.x1-region.x0<=80 && region.y1-region.y0<=8);
    // No false positives while waiting for DU to settle. A real overlay
    // during a long typing burst is still caught. Never interrupt a stroke.
    next_check=retry_after=0;
    before=repairs;
    service_display();
    assert(repairs==before);
    mem[8*W+3]=4;
    src[0].sent=1;
    next_check=0;service_display();assert(repairs==before);
    src[0].sent=0;
    service_display();assert(repairs==before+1 && mem[8*W+3]==252);
    clean_at=1;service_display();
    assert(!memcmp(canvas,mem,sizeof canvas));
    // The old toolbar path deferred every lasso frame until lift. A move
    // must be visible before lift and restore its trail in grayscale on lift.
    ready();
    busy=true;
    unsigned start_drag = marker;
    next_preview=0;
    src[0].sent=1;
    canvas[720*W+97]=21;
    folio_display(canvas,80,700,80,42,4);
    assert(marker==start_drag+1 && !stylus && cfg.wfm_mode==WFM_DU);
    assert(mem[720*W+97]==0 && !empty(settle) && empty(buttons));
    next_preview=ms()+500;
    canvas[720*W+97]=252;
    canvas[720*W+123]=21;
    folio_display(canvas,80,700,80,42,4);
    canvas[720*W+123]=252;
    canvas[720*W+133]=21;
    folio_display(canvas,80,700,80,42,4);
    assert(marker==start_drag+1 && !empty(pending));
    next_preview=0; service_display();
    assert(folio_drag_busy());
    assert(marker==start_drag+2 && region.x0<=97 && region.x1>133);
    assert(mem[720*W+97]==255 && mem[720*W+123]==255 && mem[720*W+133]==0);
    // Queue an unsubmitted last motion, then cancel back to the original.
    next_preview=0;
    canvas[720*W+133]=252;
    canvas[720*W+199]=21;
    folio_display(canvas,100,700,125,42,4);
    canvas[720*W+199]=252;
    assert(marker==start_drag+2 && drag_pending && !empty(pending));
    busy=false;
    ready();
    assert(!folio_drag_busy());
    src[0].sent=0;
    folio_display(canvas,0,0,W,H,0);
    assert(marker==start_drag+3 && !stylus && cfg.wfm_mode==WFM_GL16 && !cfg.is_flashing);
    assert(region.x0<=97 && region.x1>199 && region.y1-region.y0<=8);
    assert(empty(pending) && empty(settle) && !memcmp(canvas,mem,sizeof canvas));
    puts("PASS lasso DU before lift, coalesced frames, final grayscale cleanup");
    unsigned old=flashes;
    folio_request_refresh();
    folio_display(canvas,0,0,W,H,0);
    assert(flashes==old+1&&region.x1==W&&region.y1==H);
    ready();
    adaptive();
    end_updates();
    test_handoff();
    // Exercise both supported byte layouts and clipping at the bottom right.
    fence.running=false;
    screen.bpp=32;screen.scanline_stride=4*W;screen.inverted_grayscale=true;
    first=1;folio_display(canvas,0,0,W,H,0);
    startup_done=1;
    mem[4*W+2]=147;
    check_screen(launched+1000);
    assert(mem[4*W+2]==3 && region.y1==8);
    int b=4*W*H-4;
    assert(mem[b]==3 && mem[b+3]==255);
    canvas[W*H-1]=0;
    folio_display(canvas,W-1,H-1,1,1,0);
    assert(mem[b]==255 && region.x1==W && region.y1==H);
    test_sleep_card();
    puts("PASS exclusive input, startup contacts, 40 clock changes, top strip recovery, sleep, handoff, batched input, tool transitions, dropped report, pressure, DU, fences, grayscale settle and launcher overwrites");
}
