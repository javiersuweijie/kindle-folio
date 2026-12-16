// Declarations for cross-compiling the small AppKit front end without an SDK.
// macOS builds import Cocoa directly. All interfaces are provided by macOS.
#import <objc/NSObject.h>
#include <stdbool.h>
#include <stddef.h>
typedef double CGFloat;
typedef struct CGPoint { double x,y; } CGPoint, NSPoint;
typedef struct CGSize { double width,height; } CGSize, NSSize;
typedef struct CGRect { CGPoint origin; CGSize size; } CGRect, NSRect;
#define NSMakeRect(x,y,w,h) ((NSRect){{(x),(y)},{(w),(h)}})
#define NSMakeSize(w,h) ((NSSize){(w),(h)})
typedef NSUInteger NSApplicationTerminateReply;
enum { NSBackingStoreBuffered=2, NSApplicationActivationPolicyRegular=0,
 NSWindowStyleMaskTitled=1, NSWindowStyleMaskClosable=2, NSWindowStyleMaskMiniaturizable=4,
 NSWindowStyleMaskResizable=8, NSEventModifierFlagShift=1<<17, NSEventModifierFlagControl=1<<18,
 NSEventModifierFlagOption=1<<19, NSEventModifierFlagCommand=1<<20, NSModalResponseOK=1,
 NSTerminateNow=1,NSTerminateLater=2,NSEventSubtypeTabletPoint=1,NSUTF8StringEncoding=4 };
@class NSURL, NSApplication, NSNotification,NSError,NSMenuItem,NSMenu,NSEvent,NSDictionary,NSMutableDictionary,NSWindow,NSView,NSColor,NSArray,NSFileHandle, NSRunLoop,NSData;
@protocol NSApplicationDelegate @end
@protocol NSWindowDelegate @end
@interface NSString:NSObject
+(instancetype)stringWithUTF8String:(const char*)s;
+(instancetype)stringWithFormat:(NSString*)fmt,...;
-(NSString*)stringByAppendingPathComponent:(NSString*)part;
-(NSString*)lastPathComponent;
-(NSString*)pathExtension;
-(NSString*)lowercaseString;
-(BOOL)isEqualToString:(NSString*)s;
-(const char*)fileSystemRepresentation;
-(const char*)UTF8String;
@end
extern NSString *NSHomeDirectory(void);
extern NSString *NSTemporaryDirectory(void);
extern NSString * const NSRunLoopCommonModes;
@interface NSRunLoop:NSObject
+(instancetype)mainRunLoop;
-(void)addTimer:(id)t forMode:(NSString*)mode;
@end
@interface NSArray:NSObject
+(instancetype)arrayWithObjects:(const id[])objects count:(NSUInteger)count;
@end
@interface NSURL:NSObject
+(instancetype)fileURLWithPath:(NSString*)s;
-(NSString*)path;
@end
@interface NSError:NSObject
-(NSString*)localizedDescription;
@end
@interface NSBundle:NSObject
+(instancetype)mainBundle;
-(id)objectForInfoDictionaryKey:(NSString*)key;
-(NSString*)pathForAuxiliaryExecutable:(NSString*)s;
-(NSString*)pathForResource:(NSString*)s ofType:(NSString*)type;
-(NSString*)executablePath;
@end
@interface NSFileManager:NSObject
+(instancetype)defaultManager;
-(BOOL)createDirectoryAtPath:(NSString*)path withIntermediateDirectories:(BOOL)ok attributes:(NSDictionary*)attrs error:(NSError**)err;
-(BOOL)copyItemAtPath:(NSString*)a toPath:(NSString*)b error:(NSError**)err;
-(BOOL)moveItemAtPath:(NSString*)a toPath:(NSString*)b error:(NSError**)err;
-(BOOL)removeItemAtPath:(NSString*)a error:(NSError**)err;
-(BOOL)fileExistsAtPath:(NSString*)s;
@end
@interface NSDictionary:NSObject
-(id)mutableCopy;
@end
@interface NSMutableDictionary:NSDictionary
-(void)setObject:(id)o forKeyedSubscript:(id)key;
@end
@interface NSProcessInfo:NSObject
+(instancetype)processInfo;
-(NSDictionary*)environment;
@end
@interface NSFileHandle:NSObject
-(int)fileDescriptor;
-(instancetype)initWithFileDescriptor:(int)fd closeOnDealloc:(BOOL)close;
-(void)closeFile;
@end
@interface NSPipe:NSObject
+(instancetype)pipe;
-(NSFileHandle*)fileHandleForWriting;
@end
@interface NSTask:NSObject
-(void)setExecutableURL:(NSURL*)url;
-(void)setEnvironment:(NSDictionary*)d;
-(void)setStandardInput:(id)x;
-(void)setStandardOutput:(id)x;
-(void)setStandardError:(id)x;
-(BOOL)launchAndReturnError:(NSError**)err;
-(BOOL)isRunning;
-(int)terminationStatus;
@end
@interface NSTimer:NSObject
+(instancetype)timerWithTimeInterval:(double)seconds target:(id)target selector:(SEL)sel userInfo:(id)info repeats:(BOOL)repeat;
-(void)invalidate;
@end
@interface NSAlert:NSObject
-(void)setMessageText:(NSString*)text;
-(void)setInformativeText:(NSString*)text;
-(NSInteger)runModal;
@end
@interface NSWorkspace:NSObject
+(instancetype)sharedWorkspace;
-(BOOL)openURL:(NSURL*)u;
@end
@interface NSOpenPanel:NSObject
+(instancetype)openPanel;
-(void)setAllowedFileTypes:(NSArray*)t;
-(void)setPrompt:(NSString*)s;
-(NSInteger)runModal;
-(NSURL*)URL;
@end
@interface NSResponder:NSObject @end
@interface NSApplication:NSResponder
+(instancetype)sharedApplication;
-(void)setDelegate:(id)d;
-(BOOL)setActivationPolicy:(NSInteger)policy;
-(void)activateIgnoringOtherApps:(BOOL)ignore;
-(void)setMainMenu:(NSMenu*)m;
-(void)setWindowsMenu:(NSMenu*)m;
-(void)run;
-(void)terminate:(id)sender;
-(void)replyToApplicationShouldTerminate:(BOOL)ok;
@end
@interface NSMenu:NSObject
-(instancetype)initWithTitle:(NSString*)s;
-(void)addItem:(NSMenuItem*)item;
-(NSMenuItem*)addItemWithTitle:(NSString*)s action:(SEL)sel keyEquivalent:(NSString*)key;
@end
@interface NSMenuItem:NSObject
+(instancetype)separatorItem;
-(void)setTarget:(id)v;
-(void)setSubmenu:(NSMenu*)s;
-(void)setKeyEquivalentModifierMask:(NSUInteger)m;
@end
@interface NSScreen:NSObject
+(instancetype)mainScreen;
-(NSRect)visibleFrame;
@end
@interface NSWindow:NSResponder
-(instancetype)initWithContentRect:(NSRect)r styleMask:(NSUInteger)style backing:(NSUInteger)b defer:(BOOL)flag;
-(void)setReleasedWhenClosed:(BOOL)v;
-(void)setContentView:(NSView*)v;
-(void)setContentAspectRatio:(NSSize)s;
-(void)setContentMinSize:(NSSize)s;
-(void)setTitle:(NSString*)s;
-(void)setDelegate:(id)o;
-(void)setAcceptsMouseMovedEvents:(BOOL)flag;
-(void)center;
-(void)makeKeyAndOrderFront:(id)o;
-(BOOL)makeFirstResponder:(NSResponder*)r;
@end
@interface NSPasteboard:NSObject
+(instancetype)generalPasteboard;
-(NSString*)stringForType:(NSString*)t;
@end
@interface NSEvent:NSObject
-(double)timestamp;
-(double)scrollingDeltaY;
-(BOOL)hasPreciseScrollingDeltas;
-(double)magnification;
-(NSPoint)locationInWindow;
-(NSUInteger)modifierFlags;
-(unsigned short)keyCode;
-(float)pressure;
-(short)subtype;
@end
@interface NSView:NSResponder
-(instancetype)initWithFrame:(NSRect)r;
-(NSRect)bounds;
-(NSPoint)convertPoint:(NSPoint)p fromView:(NSView*)v;
-(void)setNeedsDisplay:(BOOL)b;
@end
typedef struct CGContext *CGContextRef;
typedef struct CGColorSpace *CGColorSpaceRef;
typedef struct CGDataProvider *CGDataProviderRef;
typedef struct CGImage *CGImageRef;
typedef const struct __CFData *CFDataRef;
extern CGColorSpaceRef CGColorSpaceCreateDeviceGray(void);
extern void CGColorSpaceRelease(CGColorSpaceRef);
extern CGDataProviderRef CGDataProviderCreateWithData(void*,const void*,size_t,void(*)(void*,const void*,size_t));
extern void CGDataProviderRelease(CGDataProviderRef);
extern CGImageRef CGImageCreate(size_t,size_t,size_t,size_t,size_t,CGColorSpaceRef,unsigned,CGDataProviderRef,const CGFloat*,bool,int);
extern void CGImageRelease(CGImageRef);
extern void CGContextDrawImage(CGContextRef,CGRect,CGImageRef);
extern void CGContextSetGrayFillColor(CGContextRef,CGFloat,CGFloat);
extern void CGContextFillRect(CGContextRef,CGRect);
@interface NSGraphicsContext:NSObject
+(instancetype)currentContext;
-(CGContextRef)CGContext;
@end
