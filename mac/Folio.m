// Folio for Apple Silicon. GPL-3.0-or-later.
// The AppKit process never shares the pen engine's event loop or its PDF subprocesses.
#if __has_include(<Cocoa/Cocoa.h>)
#import <Cocoa/Cocoa.h>
#else
#import "Darwin.h"
#endif
#include <sys/file.h>
#include <sys/mman.h>
#include <stdatomic.h>
#include <unistd.h>
#include <stdlib.h>
#include <stdint.h>
#include <signal.h>
#include <string.h>
#include <stdio.h>
#include <errno.h>
#include <math.h>

enum { FolioHeader=64, FolioPixels=1860*2480, FolioBytes=FolioHeader+FolioPixels };
static NSString *root;
static NSFileHandle *pipeWriter;
static unsigned char *surface;
static int lockFD=-1;
static NSString *panelPath;

static void message(NSString *title,NSString *detail){
    NSAlert *a=[NSAlert new];
    [a setMessageText:title];
    [a setInformativeText:detail ?: @""];
    [a runModal];
}
static void sendInput(const char *s){
    if (!pipeWriter) return;
    size_t left=strlen(s);
    while(left){
        ssize_t n=write([pipeWriter fileDescriptor],s,left);
        if(n<0 && errno==EINTR) continue;
        if(n<=0) break;
        s+=n;left-=(size_t)n;
    }
}
static void disposeImage(void *info,const void *p,size_t len){(void)info;(void)len;free((void*)p);}
static uint32_t sequence(void){
    return surface ? atomic_load_explicit((_Atomic uint32_t *)surface,memory_order_acquire):0;
}
static NSRect fit(NSRect r,double width,double height){
    double scale=fmin(r.size.width/width,r.size.height/height);
    return NSMakeRect((r.size.width-scale*width)/2,(r.size.height-scale*height)/2,width*scale,height*scale);
}
@interface FolioView : NSView {
    CGImageRef image;
    double pageW,pageH;
    uint32_t last;
    BOOL touching,penDown;
    double wheel,pinch;
    int x,y;
}
-(void)refresh;
-(void)releaseContact;
@end
@implementation FolioView
-(BOOL)acceptsFirstResponder{return YES;}
-(BOOL)isOpaque{return YES;}
-(void)dealloc{if(image)CGImageRelease(image);}
-(void)refresh{
    uint32_t s=sequence();
    if(!s || (s&1) || s==last)return;
    uint32_t w=((uint32_t*)surface)[1], h=((uint32_t*)surface)[2];
    if(!w||!h||(uint64_t)w*h!=FolioPixels)return;
    unsigned char *p=malloc(FolioPixels); if(!p)return;
    memcpy(p,surface+FolioHeader,FolioPixels);
    atomic_thread_fence(memory_order_acquire);
    if(sequence()!=s){free(p);return;}
    CGDataProviderRef provider=CGDataProviderCreateWithData(NULL,p,FolioPixels,disposeImage);
    if(!provider){free(p);return;}
    CGColorSpaceRef gray=CGColorSpaceCreateDeviceGray();
    CGImageRef next=CGImageCreate(w,h,8,8,w,gray,0,provider,NULL,true,0);
    CGColorSpaceRelease(gray);CGDataProviderRelease(provider);
    if(!next)return;
    if(image)CGImageRelease(image);
    image=next; pageW=w;pageH=h;last=s;
    [self setNeedsDisplay:YES];
}
-(void)drawRect:(NSRect)rect{
    (void)rect;
    CGContextRef g=[[NSGraphicsContext currentContext] CGContext];
    NSRect bounds=[self bounds];
    CGContextSetGrayFillColor(g,image?0.9:1.0,1);
    CGContextFillRect(g,bounds);
    if(image) CGContextDrawImage(g,fit(bounds,pageW,pageH),image);
}
-(BOOL)locate:(NSEvent*)event clamp:(BOOL)clamp{
    if(!image)return NO;
    NSPoint p=[self convertPoint:[event locationInWindow] fromView:nil];
    NSRect r=fit([self bounds],pageW,pageH);
    if(r.size.width<=0||r.size.height<=0)return NO;
    double px=(p.x-r.origin.x)*pageW/r.size.width;
    double py=pageH-(p.y-r.origin.y)*pageH/r.size.height;
    if(!clamp && (px<0||px>=pageW||py<0||py>=pageH))return NO;
    x=(int)fmin(pageW-1,fmax(0,px));y=(int)fmin(pageH-1,fmax(0,py));return YES;
}
-(void)contact:(const char*)phase event:(NSEvent*)e{
    char buf[128];
    if(touching) snprintf(buf,sizeof buf,"touch %s %d %d\n",phase,x,y);
    else{
        double pressure=e && [e subtype]==NSEventSubtypeTabletPoint ? fmax(.03,fmin(1,[e pressure])):.58;
        if(e) snprintf(buf,sizeof buf,"pen %s %d %d %.4f %u\n",phase,x,y,pressure,(unsigned)(unsigned long long)([e timestamp]*1000.0));
        else snprintf(buf,sizeof buf,"pen %s %d %d %.4f\n",phase,x,y,pressure);
    }
    sendInput(buf);
}
-(void)start:(NSEvent*)e finger:(BOOL)finger{
    if(penDown||![self locate:e clamp:NO])return;
    penDown=YES;touching=finger;
    [self contact:"down" event:e];
}
-(void)mouseDown:(NSEvent*)e{[self start:e finger:([e modifierFlags]&NSEventModifierFlagControl)!=0];}
-(void)rightMouseDown:(NSEvent*)e{[self start:e finger:YES];}
-(void)mouseDragged:(NSEvent*)e{if(penDown && [self locate:e clamp:YES])[self contact:"move" event:e];}
-(void)rightMouseDragged:(NSEvent*)e{[self mouseDragged:e];}
-(void)releaseContact{
    if(!penDown)return;
    [self contact:"up" event:nil];
    if(!touching)sendInput("pen leave\n");
    penDown=NO;touching=NO;
}
-(void)mouseUp:(NSEvent*)e{if(penDown)[self locate:e clamp:YES];[self releaseContact];}
-(void)rightMouseUp:(NSEvent*)e{[self mouseUp:e];}
-(void)scrollWheel:(NSEvent*)e {
    if (penDown) return;
    wheel += [e scrollingDeltaY] * ([e hasPreciseScrollingDeltas] ? 1.0 : 40.0);
    if (fabs(wheel) >= 90.) {
        sendInput(wheel<0?"key 106 0\n":"key 105 0\n");wheel=0;
    }
}
-(void)magnifyWithEvent:(NSEvent*)e {
    if(penDown)return;
    pinch += [e magnification];
    if(fabs(pinch)>=.16){sendInput(pinch>0?"key 13 0\n":"key 12 0\n");pinch=0;}
}
// Physical key positions map to the engine's keyboard input. It applies the in-app layout.
-(void)keyDown:(NSEvent*)e{
    static const int map[128]={
        [0]=30,[1]=31,[2]=32,[3]=33,[4]=35,[5]=34,[6]=44,[7]=45,[8]=46,[9]=47,
        [11]=48,[12]=16,[13]=17,[14]=18,[15]=19,[16]=21,[17]=20,[18]=2,[19]=3,
        [20]=4,[21]=5,[22]=7,[23]=6,[24]=13,[25]=10,[26]=8,[27]=12,[28]=9,[29]=11,
        [30]=27,[31]=24,[32]=22,[33]=26,[34]=23,[35]=25,[36]=28,[37]=38,[38]=36,
        [39]=40,[40]=37,[41]=39,[42]=43,[43]=51,[44]=53,[45]=49,[46]=50,[47]=52,
        [48]=15,[49]=57,[50]=41,[51]=14,[53]=1,[76]=28,[115]=102,[116]=104,
        [117]=111,[119]=107,[121]=109,[123]=105,[124]=106,[125]=108,[126]=103
    };
    unsigned k=[e keyCode]; if(k>=128||!map[k])return;
    NSUInteger flags=[e modifierFlags];
    int mods=((flags&(NSEventModifierFlagCommand|NSEventModifierFlagControl))?1:0)|
        ((flags&NSEventModifierFlagShift)?2:0)|((flags&NSEventModifierFlagOption)?4:0);
    char b[80];snprintf(b,sizeof b,"key %d %d\nkeyup %d %d\n",map[k],mods,map[k],mods);
    sendInput(b);
}
@end

static NSMenu* submenu(NSMenu *bar,NSString *title){
    NSMenuItem *item=[bar addItemWithTitle:title action:NULL keyEquivalent:@""];
    NSMenu *m=[[NSMenu alloc]initWithTitle:title]; [item setSubmenu:m]; return m;
}
@interface FolioDelegate:NSObject<NSApplicationDelegate,NSWindowDelegate>{
    NSWindow *window;
    FolioView *view;
    NSTask *engine;
    NSTimer *timer;
    BOOL quitting;
}
@end
@implementation FolioDelegate
-(void)menus{
    NSApplication *app=[NSApplication sharedApplication];
    NSMenu *bar=[[NSMenu alloc]initWithTitle:@"Folio"];
    NSMenu *main=submenu(bar,@"Folio");
    [[main addItemWithTitle:@"About Folio" action:@selector(help:) keyEquivalent:@""] setTarget:self];
    [main addItem:[NSMenuItem separatorItem]];
    [[main addItemWithTitle:@"Set Up Sync and Vision…" action:@selector(setup:) keyEquivalent:@","] setTarget:self];
    [main addItem:[NSMenuItem separatorItem]];
    [main addItemWithTitle:@"Hide Folio" action:@selector(hide:) keyEquivalent:@"h"];
    [main addItemWithTitle:@"Quit Folio" action:@selector(terminate:) keyEquivalent:@"q"];
    NSMenu *files=submenu(bar,@"File");
    [[files addItemWithTitle:@"Import PDF…" action:@selector(importDocument:) keyEquivalent:@"o"] setTarget:self];
    [[files addItemWithTitle:@"Show Folio Folder" action:@selector(folder:) keyEquivalent:@"f"] setTarget:self];
    [files addItem:[NSMenuItem separatorItem]];
    [files addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    NSMenu *edit=submenu(bar,@"Edit");
    [[edit addItemWithTitle:@"Undo" action:@selector(undoKey:) keyEquivalent:@"z"] setTarget:self];
    NSMenuItem *redo=[edit addItemWithTitle:@"Redo" action:@selector(redoKey:) keyEquivalent:@"z"];
    [redo setTarget:self];[redo setKeyEquivalentModifierMask:NSEventModifierFlagCommand|NSEventModifierFlagShift];
    [[edit addItemWithTitle:@"Paste" action:@selector(pasteText:) keyEquivalent:@"v"] setTarget:self];
    NSMenu *win=submenu(bar,@"Window");
    [win addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    [win addItemWithTitle:@"Zoom" action:@selector(performZoom:) keyEquivalent:@""];
    [app setMainMenu:bar];[app setWindowsMenu:win];
}
-(void)help:(id)sender{
    NSString *version=[[NSBundle mainBundle] objectForInfoDictionaryKey:@"CFBundleShortVersionString"];
    message([NSString stringWithFormat:@"Folio %@ for Apple Silicon",version],
            @"Drag to write. Click the selected pen to change its style or width.\n\n"
             "Zoom in and right-drag to pan. Click the zoom percentage to reset the page. Click a PDF link to follow it.\n\n"
             "Press Tab to open your library. Use File to import a PDF or reveal your Folio folder.\n\nGPL-3.0-or-later.");
}
-(void)folder:(id)sender{[[NSWorkspace sharedWorkspace] openURL:[NSURL fileURLWithPath:root]];}
-(void)setup:(id)sender{
    NSString *path=[[NSBundle mainBundle] pathForResource:@"Setup" ofType:@"html"];
    message(@"Optional services",@"The local setup page creates folio.json. Move it from Downloads into the Folio folder that opens alongside it. Keep this file private. The app reads your changes on the next sync or vision request.");
    [self folder:sender];
    if(path)[[NSWorkspace sharedWorkspace] openURL:[NSURL fileURLWithPath:path]];
}
-(void)pasteText:(id)sender{
    NSString *text=[[NSPasteboard generalPasteboard] stringForType:@"public.utf8-plain-text"];
    if (!text) return;
    const char *s=[text UTF8String];if(!s||strlen(s)>256000)return;
    const char hex[]="0123456789abcdef";
    size_t n=strlen(s);char *line=malloc(2*n+8);if(!line)return;
    memcpy(line,"paste ",6);
    for(size_t i=0;i<n;i++){unsigned char c=(unsigned char)s[i];line[6+2*i]=hex[c>>4];line[7+2*i]=hex[c&15];}
    line[6+2*n]='\n';line[7+2*n]=0;sendInput(line);free(line);
}
-(void)undoKey:(id)sender{sendInput("key 44 1\nkeyup 44 1\n");}
-(void)redoKey:(id)sender{sendInput("key 44 3\nkeyup 44 3\n");}
-(void)importDocument:(id)sender{
    NSOpenPanel *panel=[NSOpenPanel openPanel];
    [panel setAllowedFileTypes:@[@"pdf"]]; [panel setPrompt:@"Import PDF"];
    if([panel runModal]!=NSModalResponseOK)return;
    NSString *src=[[panel URL] path];
    if(![[[src pathExtension] lowercaseString]isEqualToString:@"pdf"])return;
    const char *path=[src fileSystemRepresentation];
    if(!path||strpbrk(path,"\r\n")){message(@"Cannot read this file name",@"Rename the PDF and try again.");return;}
    sendInput("import ");sendInput(path);sendInput("\n");

}
-(BOOL)prepare{
    root=[NSHomeDirectory() stringByAppendingPathComponent:@"Library/Application Support/Folio"];
    NSFileManager *fm=[NSFileManager defaultManager];NSError *error=nil;
    for(int i=0;i<2;i++){
        NSString *dir=i==0?@"notes":@"import";
        if(![fm createDirectoryAtPath:[root stringByAppendingPathComponent:dir] withIntermediateDirectories:YES attributes:nil error:&error]){
            message(@"Folio needs a writable data folder",[error localizedDescription]);return NO;
        }
    }
    lockFD=open([[root stringByAppendingPathComponent:@".desktop.lock"]fileSystemRepresentation],O_CREAT|O_RDWR|O_CLOEXEC,0600);
    if(lockFD<0||flock(lockFD,LOCK_EX|LOCK_NB)!=0){
        message(@"Couldn’t open the library",@"Make sure another copy of Folio isn’t using your notes.");return NO;
    }
    NSString *helper=[[NSBundle mainBundle] pathForAuxiliaryExecutable:@"folio-engine"];
    if(!helper){
        message(@"Couldn’t find the notebook engine",@"Copy the complete Folio.app to Applications and try again.");return NO;
    }
    char path[4096];
    int len=snprintf(path,sizeof path,"%s/folio-XXXXXX",[NSTemporaryDirectory() fileSystemRepresentation]);
    int fd=len>0 && len<(int)sizeof path ? mkstemp(path):-1;
    if(fd<0 || ftruncate(fd,FolioBytes)!=0){
        if(fd>=0){close(fd);unlink(path);}
        message(@"Couldn’t create the drawing surface",@"Check available disk space.");return NO;
    }
    surface=mmap(NULL,FolioBytes,PROT_READ,MAP_SHARED,fd,0);
    close(fd);
    if(surface==MAP_FAILED){surface=NULL;unlink(path);message(@"Couldn’t map the display",@"Restart Folio and try again.");return NO;}
    panelPath=[NSString stringWithUTF8String:path];
    NSString *logPath=[root stringByAppendingPathComponent:@"desktop.log"];
    int logFD=open([logPath fileSystemRepresentation],O_CREAT|O_TRUNC|O_WRONLY,0600);
    if(logFD<0){message(@"Couldn’t open the log",logPath);return NO;}
    NSFileHandle *log=[[NSFileHandle alloc]initWithFileDescriptor:logFD closeOnDealloc:YES];
    NSMutableDictionary *env=[[[NSProcessInfo processInfo]environment] mutableCopy];
    env[@"FOLIO_ROOT"]=root;
    env[@"FOLIO_PANEL"]=panelPath;
    engine=[NSTask new];
    [engine setExecutableURL:[NSURL fileURLWithPath:helper]];
    [engine setEnvironment:env];
    NSPipe *input=[NSPipe pipe];pipeWriter=[input fileHandleForWriting];
    [engine setStandardInput:input]; [engine setStandardOutput:log]; [engine setStandardError:log];
    if(![engine launchAndReturnError:&error]){
        message(@"Couldn’t start the notebook engine",[error localizedDescription]);
        engine=nil;pipeWriter=nil;return NO;
    }
    return YES;
}
-(void)tick:(NSTimer*)t{
    if(![engine isRunning]){
        [t invalidate];
        int status=[engine terminationStatus];
        engine=nil;pipeWriter=nil;
        if(status!=0) message(@"Folio stopped unexpectedly",@"Your notebooks are in Library/Application Support/Folio in your home folder. Check desktop.log there for details.");
        if(quitting)[[NSApplication sharedApplication] replyToApplicationShouldTerminate:YES];
        else [[NSApplication sharedApplication]terminate:nil];
        return;
    }
    if(panelPath && sequence()){
        unlink([panelPath fileSystemRepresentation]); panelPath=nil;
        [window setTitle:@"Folio"];
    }
    [view refresh];
}
-(void)applicationDidFinishLaunching:(NSNotification*)note{
    (void)note;
    [self menus];
    NSApplication *app=[NSApplication sharedApplication];
    [app activateIgnoringOtherApps:YES];
    if(![self prepare]){[app terminate:nil];return;}
    NSRect screen=[[NSScreen mainScreen]visibleFrame];
    double h=floor(fmin(screen.size.height-84,screen.size.width*1.20)/4)*4;
    if(h<400)h=520;
    NSRect r=NSMakeRect(0,0,h*.75,h);
    window=[[NSWindow alloc]initWithContentRect:r styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable|NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO];
    [window setReleasedWhenClosed:NO];[window setDelegate:self];
    [window setTitle:@"Folio — Opening library…"];
    [window setContentMinSize:NSMakeSize(300,400)];
    [window setContentAspectRatio:NSMakeSize(3,4)];
    view=[[FolioView alloc]initWithFrame:r]; [window setContentView:view];
    [window center]; [window makeKeyAndOrderFront:nil]; [window makeFirstResponder:view];
    timer=[NSTimer timerWithTimeInterval:1./60 target:self selector:@selector(tick:) userInfo:nil repeats:YES];
    [[NSRunLoop mainRunLoop] addTimer:timer forMode:NSRunLoopCommonModes];
}
-(void)windowDidResignKey:(NSNotification*)n{[view releaseContact];}
-(BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)app{return YES;}
-(NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication*)app{
    if(![engine isRunning])return NSTerminateNow;
    if(!quitting){
        quitting=YES;
        [view releaseContact];sendInput("quit\n");
        [pipeWriter closeFile];pipeWriter=nil;
        [window setTitle:@"Folio — Saving…"];
    }
    return NSTerminateLater;
}
-(void)applicationWillTerminate:(NSNotification*)note{
    [timer invalidate];
    if(panelPath)unlink([panelPath fileSystemRepresentation]);
    if(surface)munmap(surface,FolioBytes);
    surface=NULL;
    if(lockFD>=0)close(lockFD);
}
@end
int main(void){
    @autoreleasepool {
        signal(SIGPIPE,SIG_IGN);
        NSApplication *app=[NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        __attribute__((objc_precise_lifetime)) FolioDelegate *delegate=[FolioDelegate new];
        [app setDelegate:delegate];
        [app run];
    }
    return 0;
}
