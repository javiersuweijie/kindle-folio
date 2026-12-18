// One UI thread. The Rust editor owns every page pixel and all document state.
#define UNICODE
#define _UNICODE
#define _WIN32_WINNT 0x0A00
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <windowsx.h>
#include <commdlg.h>
#include <shellapi.h>
#include <wininet.h>
#include <stdint.h>
#include <string.h>

enum { W=1860, H=2480 };
enum { TICK, DOWN, MOVE, UP, KEY, TEXT, IMPORT, LIBRARY, SYNC, UPDATES, OPEN_SYNC };
enum { NEW_BOOK=40, OPEN_FOLDER, EXIT_APP, PASTE, UNDO, REDO, ZOOM_IN, ZOOM_OUT, FIT };
typedef struct {
    int kind, x, y;
    unsigned flags, time;
    float pressure;
    const WCHAR *text;
    unsigned len;
} Event;
extern int folio_dispatch(void *app, const Event *e);
static void *editor;
static HWND window;
static const WCHAR *folder;
static int busy, editing, rendered;
static unsigned char pixels[W*H];
static struct { BITMAPINFOHEADER h; RGBQUAD colors[256]; } bitmap;
static struct { int x,y,w,h; } page;
static struct { UINT id; int mouse,tool,x,y; float pressure; } contact;

int folio_available(const WCHAR *dir, uint64_t *bytes) {
    ULARGE_INTEGER n;
    if (!GetDiskFreeSpaceExW(dir,&n,NULL,NULL)) return 0;
    *bytes=n.QuadPart;
    return 1;
}
int folio_online(void) {
    DWORD flags=0;
    return InternetGetConnectedState(&flags,0)!=0;
}
void folio_alert(const WCHAR *text) {
    MessageBoxW(window,text,L"Folio",MB_OK|MB_ICONWARNING);
}
int folio_open(const WCHAR *path) {
    return (INT_PTR)ShellExecuteW(window,L"open",path,NULL,NULL,SW_SHOWNORMAL)>32;
}

static void send_event(Event e) {
    if (!editor || busy) return;
    busy=1;
    int result=folio_dispatch(editor,&e);
    editing=result&1;
    busy=0;
    if (result&2) PostMessageW(window,WM_CLOSE,0,0);
}
static void command(int kind) { Event e={0}; e.kind=kind; send_event(e); }
static void key(int code,int mods) {
    Event e={0}; e.kind=KEY; e.x=code; e.flags=mods; send_event(e);
}
static void text_event(int kind,const WCHAR *text,size_t len) {
    if (len>256000) { folio_alert(L"Please paste a smaller selection."); return; }
    Event e={0}; e.kind=kind; e.text=text; e.len=(unsigned)len; send_event(e);
}

static void fit(HWND win) {
    RECT r;
    GetClientRect(win,&r);
    page.w=min(r.right,r.bottom*3/4);
    page.h=page.w*4/3;
    page.x=(r.right-page.w)/2;
    page.y=(r.bottom-page.h)/2;
    InvalidateRect(win,NULL,FALSE);
}
void folio_present(const unsigned char *src,int x,int y,int w,int h) {
    if (!window || x<0 || y<0 || w<=0 || h<=0 || w>W-x || h>H-y) return;
    for (int j=y;j<y+h;j++) memcpy(pixels+j*W+x,src+j*W+x,(size_t)w);
    RECT r={page.x+x*page.w/W-2,page.y+y*page.h/H-2,
            page.x+(x+w)*page.w/W+3,page.y+(y+h)*page.h/H+3};
    InvalidateRect(window,&r,FALSE);
}
static void paint(HWND win) {
    PAINTSTRUCT ps;
    HDC dc=BeginPaint(win,&ps);
    int saved=SaveDC(dc);
    ExcludeClipRect(dc,page.x,page.y,page.x+page.w,page.y+page.h);
    FillRect(dc,&ps.rcPaint,GetSysColorBrush(COLOR_APPWORKSPACE));
    RestoreDC(dc,saved);
    if (page.w && page.h) {
        SetStretchBltMode(dc,HALFTONE);
        SetBrushOrgEx(dc,0,0,NULL);
        int rows=StretchDIBits(dc,page.x,page.y,page.w,page.h,0,0,W,H,pixels,
                              (BITMAPINFO*)&bitmap,DIB_RGB_COLORS,SRCCOPY);
        if (rows>0) rendered=1;
    }
    EndPaint(win,&ps);
}

static void point(int phase,int x,int y,float pressure,DWORD time) {
    if (!page.w || !page.h) return;
    x-=page.x; y-=page.y;
    if (phase==DOWN && (x<0 || y<0 || x>=page.w || y>=page.h)) return;
    contact.x=min(W-1,max(0,MulDiv(x,W,page.w)));
    contact.y=min(H-1,max(0,MulDiv(y,H,page.h)));
    contact.pressure=pressure;
    Event e={0};
    e.kind=phase; e.x=contact.x; e.y=contact.y;
    e.pressure=pressure; e.flags=contact.tool; e.time=time;
    send_event(e);
}
static void release_contact(void) {
    if (!contact.id && !contact.mouse) return;
    Event e={0};
    e.kind=UP; e.x=contact.x; e.y=contact.y; e.pressure=contact.pressure;
    e.flags=contact.tool; e.time=GetTickCount();
    contact.mouse=0; contact.id=0;
    send_event(e);
    if (GetCapture()==window) ReleaseCapture();
}
static int on_page(POINT pt) {
    return pt.x>=page.x && pt.y>=page.y && pt.x<page.x+page.w && pt.y<page.y+page.h;
}
// Windows Ink delivers coalesced history newest first. Replay it in writing
// order, keeping each physical timestamp and pressure for the fountain pen.
static void pointer(UINT msg,UINT id) {
    POINTER_INFO pi;
    if (!GetPointerInfo(id,&pi)) { if (id==contact.id) release_contact(); return; }
    if (pi.pointerType!=PT_PEN && pi.pointerType!=PT_TOUCH) return;
    POINT pt=pi.ptPixelLocation;
    ScreenToClient(window,&pt);
    if (msg==WM_POINTERDOWN) {
        if (contact.id || contact.mouse || !on_page(pt)) return;
        contact.id=id;
        contact.tool=pi.pointerType==PT_TOUCH ? 1 : 0;
    }
    if (id!=contact.id) return;
    if (pi.pointerFlags&POINTER_FLAG_CANCELED) { release_contact(); return; }
    int phase=msg==WM_POINTERDOWN ? DOWN : (msg==WM_POINTERUP ? UP : MOVE);
    if (pi.pointerType==PT_PEN) {
        POINTER_PEN_INFO samples[128];
        UINT count=128;
        if (phase!=MOVE || !GetPointerPenInfoHistory(id,&count,samples) || count==0 || count>128) {
            count=1;
            if (!GetPointerPenInfo(id,samples)) {
                point(phase,pt.x,pt.y,0.58f,pi.dwTime);
                if (phase==UP) contact.id=0;
                return;
            }
        }
        while (count) {
            POINTER_PEN_INFO *p=&samples[--count];
            if (phase==DOWN && (p->penFlags&(PEN_FLAG_INVERTED|PEN_FLAG_ERASER))) contact.tool=2;
            pt=p->pointerInfo.ptPixelLocation;
            ScreenToClient(window,&pt);
            float pressure=(p->penMask&PEN_MASK_PRESSURE) ? min(p->pressure,1024u)/1024.f : 0.58f;
            point(phase,pt.x,pt.y,pressure,p->pointerInfo.dwTime);
        }
    } else point(phase,pt.x,pt.y,0.5f,pi.dwTime);
    if (phase==UP) contact.id=0;
}
static void mouse(UINT msg,LPARAM pos,WPARAM buttons) {
    // Filter mouse events Windows synthesizes from pen and touch.
    if (contact.id || ((ULONG_PTR)GetMessageExtraInfo()&0xffffff00u)==0xff515700u) return;
    POINT pt={GET_X_LPARAM(pos),GET_Y_LPARAM(pos)};
    int phase=MOVE;
    if (msg==WM_LBUTTONDOWN || msg==WM_RBUTTONDOWN) {
        if (contact.mouse || !on_page(pt)) return;
        SetFocus(window); SetCapture(window);
        contact.mouse=1;
        contact.tool=(msg==WM_RBUTTONDOWN || (buttons&MK_CONTROL)) ? 1 : 0;
        phase=DOWN;
    } else if (!contact.mouse) return;
    else if (msg!=WM_MOUSEMOVE) phase=UP;
    point(phase,pt.x,pt.y,0.58f,(DWORD)GetMessageTime());
    if (phase==UP) { contact.mouse=0; ReleaseCapture(); }
}

static void paste(void) {
    if (!editing || !OpenClipboard(window)) return;
    HANDLE data=GetClipboardData(CF_UNICODETEXT);
    if (data) {
        const WCHAR *text=GlobalLock(data);
        if (text) {
            size_t n=0,limit=GlobalSize(data)/sizeof(WCHAR);
            while (n<limit && text[n]) ++n;
            if (n<limit) text_event(TEXT,text,n);
            GlobalUnlock(data);
        }
    }
    CloseClipboard();
}
static void import_pdf(void) {
    WCHAR name[32768]={0};
    OPENFILENAMEW file={0};
    file.lStructSize=sizeof(file);
    file.hwndOwner=window;
    file.lpstrFilter=L"PDF documents\0*.pdf\0\0";
    file.lpstrFile=name;
    file.nMaxFile=32768;
    file.Flags=OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR;
    if (GetOpenFileNameW(&file)) text_event(IMPORT,name,wcslen(name));
}
static HMENU menu(void) {
    HMENU bar=CreateMenu(), file=CreatePopupMenu(), edit=CreatePopupMenu(), view=CreatePopupMenu();
    AppendMenuW(file,MF_STRING,NEW_BOOK,L"&New notebook\tCtrl+N");
    AppendMenuW(file,MF_STRING,IMPORT,L"&Import PDF...\tCtrl+O");
    AppendMenuW(file,MF_STRING,OPEN_FOLDER,L"Open Folio &folder");
    AppendMenuW(file,MF_SEPARATOR,0,NULL);
    AppendMenuW(file,MF_STRING,SYNC,L"&Sync now\tCtrl+S");
    AppendMenuW(file,MF_STRING,UPDATES,L"Software &updates...");
    AppendMenuW(file,MF_SEPARATOR,0,NULL);
    AppendMenuW(file,MF_STRING,EXIT_APP,L"E&xit\tAlt+F4");
    AppendMenuW(edit,MF_STRING,UNDO,L"&Undo\tCtrl+Z");
    AppendMenuW(edit,MF_STRING,REDO,L"&Redo\tCtrl+Y");
    AppendMenuW(edit,MF_STRING,PASTE,L"&Paste\tCtrl+V");
    AppendMenuW(view,MF_STRING,LIBRARY,L"&Library\tTab");
    AppendMenuW(view,MF_STRING,ZOOM_IN,L"Zoom &in\tCtrl++");
    AppendMenuW(view,MF_STRING,ZOOM_OUT,L"Zoom &out\tCtrl+-");
    AppendMenuW(view,MF_STRING,FIT,L"&Reset view\tCtrl+0");
    AppendMenuW(bar,MF_POPUP,(UINT_PTR)file,L"&File");
    AppendMenuW(bar,MF_POPUP,(UINT_PTR)edit,L"&Edit");
    AppendMenuW(bar,MF_POPUP,(UINT_PTR)view,L"&View");
    return bar;
}
static void action(int id) {
    if (id==OPEN_FOLDER) { folio_open(folder); return; }
    if (id==EXIT_APP) { PostMessageW(window,WM_CLOSE,0,0); return; }
    if (id==PASTE) { paste(); return; }
    if (id==UNDO || id==REDO) { key(44,id==UNDO?1:3); return; }
    if (editing || contact.id || contact.mouse) return;
    switch (id) {
        case NEW_BOOK: key(49,1); break;
        case IMPORT: import_pdf(); break;
        case UPDATES: case LIBRARY: case SYNC: command(id); break;
        case ZOOM_IN: key(13,0); break;
        case ZOOM_OUT: key(12,0); break;
        case FIT: key(11,0); break;
    }
}
static int key_code(WPARAM vk) {
    switch (vk) {
        case VK_ESCAPE: return 1;
        case VK_BACK: return 14;
        case VK_TAB: return 15;
        case VK_RETURN: return 28;
        case VK_HOME: return 102;
        case VK_UP: return 103;
        case VK_PRIOR: return 104;
        case VK_LEFT: return 105;
        case VK_RIGHT: return 106;
        case VK_END: return 107;
        case VK_DOWN: return 108;
        case VK_NEXT: return 109;
        case VK_DELETE: return 111;
    }
    return 0;
}
static void keyboard(WPARAM vk) {
    int mods=(GetKeyState(VK_CONTROL)<0) | ((GetKeyState(VK_SHIFT)<0)<<1);
    int code=key_code(vk);
    if (code) { key(code,mods); return; }
    if ((mods&1) && GetKeyState(VK_RMENU)>=0) {
        switch(vk) {
            case 'O': action(IMPORT); return;
            case 'V': action(PASTE); return;
            case 'Y': action(REDO); return;
            case '0': action(FIT); return;
            case VK_OEM_PLUS: case VK_ADD: action(ZOOM_IN); return;
            case VK_OEM_MINUS: case VK_SUBTRACT: action(ZOOM_OUT); return;
        }
    } else if (editing) return; // WM_CHAR handles the current keyboard layout.
    if (vk=='0') code=11;
    else if (vk==VK_OEM_PLUS || vk==VK_ADD) code=13;
    else if (vk==VK_OEM_MINUS || vk==VK_SUBTRACT) code=12;
    else if (vk==VK_SPACE) code=57;
    else if (vk>='A' && vk<='Z') {
        const int codes[]={30,48,46,32,18,33,34,35,23,36,37,38,50,49,24,25,16,19,31,20,22,47,17,45,21,44};
        code=codes[vk-'A'];
    }
    if (code) key(code,mods);
}
static LRESULT CALLBACK procedure(HWND win,UINT msg,WPARAM wp,LPARAM lp) {
    static int wheel;
    static WCHAR high;
    switch(msg) {
        case WM_ERASEBKGND: return 1;
        case WM_PAINT: paint(win); return 0;
        case WM_SIZE: fit(win); return 0;
        case WM_DPICHANGED: {
            RECT *r=(RECT*)lp;
            SetWindowPos(win,NULL,r->left,r->top,r->right-r->left,r->bottom-r->top,
                         SWP_NOACTIVATE|SWP_NOZORDER);
            return 0;
        }
        case WM_TIMER: command(TICK); return 0;
        case WM_POWERBROADCAST:
            if (wp == PBT_APMRESUMESUSPEND) command(OPEN_SYNC);
            return TRUE;
        case WM_COMMAND: action(LOWORD(wp)); return 0;
        case WM_KEYDOWN: keyboard(wp); return 0;
        case WM_CHAR:
            if (editing && wp>=32 && wp!=127) {
                WCHAR text[2]; size_t n=0;
                if (IS_HIGH_SURROGATE(wp)) { high=(WCHAR)wp; return 0; }
                if (IS_LOW_SURROGATE(wp) && high) text[n++]=high;
                text[n++]=(WCHAR)wp; high=0;
                text_event(TEXT,text,n);
            }
            return 0;
        case WM_POINTERDOWN: case WM_POINTERUPDATE: case WM_POINTERUP:
            pointer(msg,GET_POINTERID_WPARAM(wp)); return 0;
        case WM_POINTERCAPTURECHANGED:
            if (contact.id==GET_POINTERID_WPARAM(wp)) release_contact();
            return 0;
        case WM_LBUTTONDOWN: case WM_LBUTTONUP: case WM_RBUTTONDOWN:
        case WM_RBUTTONUP: case WM_MOUSEMOVE: mouse(msg,lp,wp); return 0;
        case WM_KILLFOCUS: high=0; release_contact(); return 0;
        case WM_CAPTURECHANGED: if(contact.mouse) release_contact(); return 0;
        case WM_MOUSEWHEEL:
            if (!contact.id && !contact.mouse) {
                wheel+=GET_WHEEL_DELTA_WPARAM(wp);
                if (abs(wheel)>=WHEEL_DELTA) {
                    if (GET_KEYSTATE_WPARAM(wp)&MK_CONTROL) action(wheel>0?ZOOM_IN:ZOOM_OUT);
                    else key(wheel>0?104:109,0);
                    wheel=0;
                }
            }
            return 0;
        case WM_CLOSE:
            release_contact(); DestroyWindow(win); return 0;
        case WM_DESTROY:
            KillTimer(win,1); PostQuitMessage(0); return 0;
    }
    return DefWindowProcW(win,msg,wp,lp);
}

int folio_window(void *app,const WCHAR *dir,int smoke) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    WNDCLASSW cls={0};
    cls.hInstance=GetModuleHandleW(NULL);
    cls.lpfnWndProc=procedure;
    cls.hCursor=LoadCursorW(NULL,IDC_ARROW);
    cls.hIcon=LoadIconW(cls.hInstance,MAKEINTRESOURCEW(1));
    if (!cls.hIcon) cls.hIcon=LoadIconW(NULL,IDI_APPLICATION);
    cls.lpszClassName=L"FolioNotebook";
    if (!RegisterClassW(&cls)) return 0;
    bitmap.h.biSize=sizeof(BITMAPINFOHEADER);
    bitmap.h.biWidth=W; bitmap.h.biHeight=-H; bitmap.h.biPlanes=1;
    bitmap.h.biBitCount=8; bitmap.h.biCompression=BI_RGB; bitmap.h.biClrUsed=256;
    for(int i=0;i<256;i++)
        bitmap.colors[i].rgbRed=bitmap.colors[i].rgbGreen=bitmap.colors[i].rgbBlue=(BYTE)i;
    RECT r={0,0,1000,900};
    SystemParametersInfoW(SPI_GETWORKAREA,0,&r,0);
    int h=(r.bottom-r.top)*9/10, w=min(h*3/4,(r.right-r.left)*9/10);
    folder=dir;
    window=CreateWindowExW(0,cls.lpszClassName,L"Folio",WS_OVERLAPPEDWINDOW,
        r.left+(r.right-r.left-w)/2,r.top+(r.bottom-r.top-h)/2,w,h,NULL,menu(),cls.hInstance,NULL);
    if (!window) return 0;
    editor=app;
    fit(window);
    command(TICK);
    ShowWindow(window,SW_SHOW);
    UpdateWindow(window);
    if (!smoke) command(OPEN_SYNC);
    SetTimer(window,1,35,NULL);
    if (smoke) PostMessageW(window,WM_CLOSE,0,0);
    MSG msg;
    int result;
    while ((result=GetMessageW(&msg,NULL,0,0))>0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    editor=NULL; window=NULL; folder=NULL;
    return result==0 && rendered;
}
