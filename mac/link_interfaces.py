"""Minimal Darwin linker declarations for cross builds. Native builds use Xcode."""
from pathlib import Path
import sys
out=Path(sys.argv[1])
out.mkdir(exist_ok=True,parents=True)
def lib(name,path,syms,classes=""):
    symbols=syms.split()
    for c in classes.split():
        symbols.extend(["_OBJC_CLASS_$_"+c,"_OBJC_METACLASS_$_"+c])
    symbols=", ".join("'"+s+"'" for s in symbols)
    (out/f"lib{name}.tbd").write_text(f"""--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '{path}'
current-version: 1
compatibility-version: 1
exports:
  - targets: [ arm64-macos ]
    symbols: [ {symbols} ]
...
""")
def framework(name,syms,classes=""):
    version="C" if name=="AppKit" or name=="Foundation" else "A"
    lib(name,f"/System/Library/Frameworks/{name}.framework/Versions/{version}/{name}",syms,classes)
framework("CoreGraphics","""_CGColorSpaceCreateDeviceGray _CGColorSpaceRelease _CGContextDrawImage
_CGContextFillRect _CGContextSetGrayFillColor _CGDataProviderCreateWithData _CGDataProviderRelease
_CGImageCreate _CGImageRelease""")
framework("CoreFoundation","___CFConstantStringClassReference")
framework("Foundation","_NSHomeDirectory _NSRunLoopCommonModes _NSTemporaryDirectory",
          "NSArray NSBundle NSFileHandle NSFileManager NSPipe NSProcessInfo NSRunLoop NSString NSTask NSTimer NSURL")
framework("AppKit","","NSAlert NSApplication NSPasteboard NSGraphicsContext NSMenu NSMenuItem NSOpenPanel NSScreen NSView NSWindow NSWorkspace")
lib("objc","/usr/lib/libobjc.A.dylib","""__objc_empty_cache _objc_alloc _objc_autoreleasePoolPop
_objc_autoreleasePoolPush _objc_msgSend _objc_msgSendSuper2 _objc_release _objc_retain
_objc_retainAutoreleasedReturnValue _objc_storeStrong _objc_unsafeClaimAutoreleasedReturnValue""","NSObject")
