"""Linux simulation. Real shell, supervisor, signals and child exits. No Kindle devices or services."""
import os, signal, sys, shutil, subprocess, tempfile, time
from pathlib import Path
from contextlib import contextmanager
base=Path(__file__).resolve().parents[1]
session=(base/"kindle/session.sh").read_text()
launcher=(base/"kindle/launcher.sh").read_text()
supervisor=(base/"kindle/supervisor.rs").read_text()
assert all(word not in session+launcher+supervisor for word in
    ["killall", "preventScreenSaver", "volumd", "lab126_gui", "/dev/mmc", "mount ", "mkfs"])
assert "trap restore EXIT" in session
assert 'command("initctl", &["status", name]' in supervisor

def exe(path,body):
    path.write_text(body)
    path.chmod(0o755)

def await_condition(check,why,timeout=5):
    start=time.monotonic()
    while not check():
        if time.monotonic()-start > timeout:
            raise AssertionError(why)
        time.sleep(.012)

def state(pid):
    path=Path(f"/proc/{pid}/stat")
    return path.read_text().split(') ')[1][0] if path.exists() else '-'

def build_guard(binfile):
    # Use Cargo's exact locked libc artifact (also works with multiple toolchains).
    import json
    build=subprocess.check_output(['cargo','build','--locked','--release','--message-format=json'],cwd=base,text=True)
    lib=next(f for line in build.splitlines() for obj in [json.loads(line)]
          if obj.get('target',{}).get('name')=='libc' for f in obj['filenames'] if f.endswith('.rlib'))
    subprocess.run(['rustc','--edition=2021','-Cpanic=abort','--cfg','test','--extern','libc='+lib,'-Dwarnings',
                    base/'tests/supervisor_fixture.rs','-o',binfile],check=True)

def put(path,text):
    path.parent.mkdir(parents=True,exist_ok=True)
    path.write_text(text)

def install(d,case,guard):
    for name in ['bin','native-v2','sys/etc/upstart','sys/dev','sys/var/local/system','notes']:
        (d/name).mkdir(parents=True)
    put(d/'sys/dev/fb0','BLANK' if case=='blank' else 'STOCK')
    put(d/'sys/etc/prettyversion.txt','Kindle 5.18.2 (12345)' if case!='future' else 'Kindle 6.0')
    put(d/'sys/pillow','disabled' if case=='prepaused' else 'enabled')
    put(d/'sys/state','screenSaver' if case=='locked' else 'active')
    for f in ['notes/keep.md','notes/Folio/Planner/Original.pdf','books/note.json','folio.json','folio-layout.json']:
        put(d/f,'private '+f)
    if case.startswith('pin') or case=='locked':put(d/'sys/var/local/system/userpasswdenabled','1')
    if case=='fallback':put(d/'ui-suspension-off','')
    if case=='recovery':put(d/'unclean-v2','running')
    shell=d/"session.sh"
    shell.write_text(session.replace("/dev/fb0",str(d/"sys/dev/fb0")).replace("/tmp/folio-v2-session",str(d/"session"))
        .replace("/tmp/grimoire.launcher.pid",str(d/"other")).replace('[ -c "$fb" ]','[ -f "$fb" ]'))
    exe(d/'native-v2/folio',"""#!/bin/sh
case "$1" in
--check-device)
    [ "$CASE" != unsupported ] || exit 2
    [ "$CASE" = otherdevice ] || touch "$FOLIO_SCRIBE_PROBE"
    exit 0 ;;
--supervise) echo $$ >supervisorpid; exec "$GUARD" "$1" ;;
--recover-ui) exec "$GUARD" "$1" ;;
--device) exec python3 editor.py ;;
--reset-pen) echo reset >>resets; [ -f "$FOLIO_PEN_MARKER" ] ;;
*) exit 21 ;;
esac
""")
    put(d/'editor.py',"""import time,os,sys,signal
from pathlib import Path as P
case=os.environ['CASE']
P('editorpid').write_text(str(os.getpid()))
P('sys/dev/fb0').write_text('DRAWN')
if case=='earlycrash':os.kill(os.getpid(),signal.SIGKILL)
if case=='noframe':time.sleep(60)
s=P('session')
for i in range(900):
    (s/'alive').write_text(str(i))
    if (s/'sleep').exists() or (s/'power').exists():
        (s/'released').touch()
        sys.exit(0)
    if P('crash').exists():
        (s/'pen-on').touch()
        os.kill(os.getpid(),signal.SIGKILL)
    if P('hang').exists():
        (s/'pen-on').touch()
        time.sleep(60)
    if P('close').exists():
        (s/'request').touch()
        if (s/'permit').exists():
            P('sys/dev/fb0').write_text('BLANK' if case=='blank' else 'SAVED')
            (s/'released').touch()
            (s/'panel').unlink()
            sys.exit(0)
    time.sleep(.02)
sys.exit(11)
""")
    exe(d/'bin/lipc-wait-event',"""#!/bin/sh
[ "$*" = "-s 0 com.lab126.powerd goingToScreenSaver,outOfScreenSaver" ] || exit 2
echo $$ >watchpid
case "$CASE" in nowatcher|pinnowatcher) exit 1 ;; esac
while [ ! -s event ];do sleep .02;done
cat event
""")
    exe(d/'bin/lipc-get-prop',"""#!/bin/sh
case "$*" in
"-s com.lab126.powerd state") [ "$CASE" != unknown ] && cat sys/state ;;
"-s com.lab126.pillow disableEnablePillow")
  case "$CASE" in writeonly|missing) exit 1;;slow) exec sleep 10;;esac
  cat sys/pillow ;;
*) exit 9 ;;
esac
""")
    exe(d/'bin/lipc-set-prop',"""#!/bin/sh
if [ "$*" = "com.lab126.appmgrd start app://com.lab126.booklet.home" ];then
    echo request >>home-log
    [ -f session/released ] && [ ! -s session/owned ] && [ ! -e session/pen-on ] || exit 12
    case "$CASE" in nohome) exit 1;;hungHome) exec sleep 10;;esac
    printf HOME >sys/dev/fb0
    exit 0
fi
[ "$1 $2" = "com.lab126.pillow disableEnablePillow" ] || exit 9
echo "$3" >>changes
case "$3" in
disable) echo disabled >sys/pillow; [ "$CASE" != partial ] ;;
enable)
 if [ "$CASE" = retry ] && [ ! -e retried ];then touch retried;exit 1;fi
 if [ "$CASE" = lateSleep ];then
    echo screenSaver >sys/state
    printf LOCKED >sys/dev/fb0
 fi
 echo enabled >sys/pillow ;;
*) exit 9 ;;
esac
""")
    exe(d/'bin/initctl',"""#!/bin/sh
echo "$*" >>queries
[ "$1" = status ] || exit 11
[ -e "sys/$2.pid" ] || exit 1
if [ "$CASE" = interrupted ] && [ "$2" = chromebar ];then
  echo goingToScreenSaver >event
  sleep .12
fi
echo "$2 start/running, process $(cat "sys/$2.pid")"
""")
    exe(d/'bin/eips','#!/bin/sh\necho refresh >>eips-log\n')
    return dict(os.environ,FOLIO_ROOT=str(d),CASE=case,GUARD=str(guard),
                PATH=str(d/'bin')+os.pathsep+os.environ['PATH'])

@contextmanager
def fixture(d,case,guard):
    env=install(d,case,guard)
    children={}
    pro=None
    try:
        names=['statusbar','chromebar','awesome','usbstatus','powerchrome']
        if case in ('missing','slow','writeonly'):names=names[3:]
        for name in names:
            dest=d/'bin'/name
            shutil.copyfile(shutil.which('sleep'),dest)
            dest.chmod(0o755)
            p=subprocess.Popen([dest,'90'])
            children[name]=p
            if name!='awesome':
                put(d/f'sys/etc/upstart/{name}.conf','')
                put(d/f'sys/{name}.pid',str(p.pid))
        if case=='wrongpid':
            put(d/'sys/statusbar.pid',str(children['usbstatus'].pid))
        if case=='prepaused':
            children['statusbar'].send_signal(signal.SIGSTOP)
            await_condition(lambda:state(children['statusbar'].pid)=='T','setup pause')
        pro=subprocess.Popen(['sh',d/'session.sh'],env=env,cwd=d)
        yield pro,children
    finally:
        if pro and pro.poll() is None:
            pro.terminate()
            pro.wait(timeout=10)
        for p in children.values():
            p.kill()
            p.wait(timeout=2)

def run(d,case,guard):
    d.mkdir()
    s=d/'session'
    fb=d/'sys/dev/fb0'
    def log():return (d/'folio-v2.log').read_text()
    def read(f):return (d/f).read_text().strip()
    def wait(f):await_condition(lambda:(d/f).exists(),f)
    def stopped(n):return state(children[n].pid)=='T'
    def check_idle():
        for name in children:
            assert stopped(name)==(case=='prepaused' and name=='statusbar'),name
        assert read('sys/pillow')==('disabled' if case=='prepaused' else 'enabled')
    with fixture(d,case,guard) as (proc,children):
        failures={'unsupported','locked','earlycrash','noframe','hang','crash','pinnowatcher','guardcrash','sleephang'}
        no_ui={'recovery','fallback','future','otherdevice','nowatcher','unknown','missing','slow','writeonly'}
        if case in ('unsupported','locked','pinnowatcher','earlycrash','noframe','interrupted'):
            pass
        elif case in no_ui:
            wait('session/alive')
            time.sleep(.72 if case=='slow' else .22)
            assert not (s/'quiet').exists()
            check_idle()
            (d/'close').touch()
        elif case=='partial':
            wait('changes')
            await_condition(lambda:read('sys/pillow')=='enabled','compensating disable')
            check_idle()
            (d/'close').touch()
        else:
            wait('session/quiet')
            assert not stopped('awesome')
            assert stopped('statusbar')==(case!='wrongpid')
            assert stopped('chromebar')
            assert not stopped('usbstatus') and not stopped('powerchrome')
            assert read('sys/pillow')==('enabled' if case.startswith('pin') else 'disabled')
            (s/'damage').touch()
            if case.startswith('pin'):
                time.sleep(.1)
                assert not stopped('awesome')
            else:
                await_condition(lambda:stopped('awesome'),'deferred Awesome')
            if case in ('hang','crash'):(d/case).touch()
            elif case=='guardcrash':
                os.kill(int(read('supervisorpid')),signal.SIGKILL)
            elif case in ('sleep','wake','pin','sleephang','lost','button','pinlate','lockframe'):
                if case=='sleephang':
                    (d/'hang').touch()
                    wait('session/pen-on')
                fb.write_text('LOCKED')
                if case=='lost':
                    os.kill(int(read('watchpid')),signal.SIGKILL)
                elif case=='button':(s/'power').touch()
                elif case=='lockframe':
                    put(d/'sys/state','screenSaver')
                    (s/'verify').touch()
                elif case=='pinlate':
                    put(d/'sys/state','screenSaver')
                    (d/'close').touch()
                else:put(d/'event','outOfScreenSaver' if case=='wake' else 'goingToScreenSaver')
            elif case=='liveoff':
                (d/'ui-suspension-off').touch()
                await_condition(lambda:not (s/'quiet').exists(),'fallback')
                await_condition(lambda:read('sys/pillow')=='enabled','fallback complete')
                check_idle()
                (d/'close').touch()
            else:
                (s/'verify').touch()
                wait('session/approved')
                (d/'close').touch()
        rc=proc.wait(timeout=7)
        assert (rc!=0)==(case in failures),(case,rc)
        check_idle()
        assert not s.exists(),list(s.iterdir())
        assert (d/'unclean-v2').exists()==(case in failures-{'unsupported'})
        if case in ('unsupported','locked','pinnowatcher'):assert not (d/'editorpid').exists()
        if case in ('sleep','wake','pin','sleephang','lost','button','pinlate','lockframe'):assert fb.read_text()=='LOCKED'
        if case in ('earlycrash','crash','hang','noframe'):assert fb.read_text()=='STOCK'
        if case in ('normal','retry','liveoff','fallback','blank'):
            assert fb.read_text()=='HOME' and read('home-log')=='request'
            assert 'requested native Home' in log()
        if case in ('nohome','hungHome'):
            assert fb.read_text()=='SAVED' and 'Home redraw unavailable' in log()
        if case=='lateSleep':assert fb.read_text()=='LOCKED'
        if case in ('sleep','wake','button','pin','pinlate','lockframe','lost','locked','lateSleep',
                    'guardcrash','unknown','interrupted','sleephang','pinnowatcher'):
            assert not (d/'home-log').exists()
        if case in ('hang','crash','sleephang'):assert read('resets')=='reset'
        if case=='retry':assert read('changes').splitlines()==['disable','enable','enable']
        if case=='interrupted':assert 'paused statusbar' in log() and 'paused chromebar' not in log()
        if case in no_ui|{'prepaused','earlycrash','noframe','pin','pinlate'}:assert not (d/'changes').exists()
        if (d/'queries').exists():assert set(read('queries').splitlines())<={'status statusbar','status chromebar'}
        for f in ['editorpid','watchpid']:
            if (d/f).exists():await_condition(lambda:state(int(read(f))) in ('-','Z'),'orphan '+f)
        for f in ['notes/keep.md','notes/Folio/Planner/Original.pdf','books/note.json','folio.json','folio-layout.json']:
            assert read(f)=='private '+f
        print('PASS',case,flush=True)

with tempfile.TemporaryDirectory() as td:
    root=Path(td)
    guard=root/'guard'
    build_guard(guard)
    for case in ('normal','blank','nohome','hungHome','lateSleep','pin','sleep','wake','button','pinlate','lockframe','lost','prepaused','partial','interrupted',
        'hang','crash','guardcrash','sleephang','noframe','earlycrash','unsupported','locked','pinnowatcher',
        'retry','wrongpid','future','otherdevice','fallback','recovery','liveoff','nowatcher','missing',
        'writeonly','unknown','slow'):
        d=root/case
        try:run(d,case,guard)
        except Exception:
            print(case,(d/'folio-v2.log').read_text() if (d/'folio-v2.log').exists() else '')
            raise
    if len(sys.argv)>1:
        script=Path(sys.argv[1]).resolve()
        assert b"__FOLIO_FILES__\n" in script.read_bytes()
        d=root/'install'
        d.mkdir()
        note=d/'notes/keep.md'
        put(note,'private')
        env=dict(os.environ,FOLIO_ROOT=str(d))
        for i in range(2):
            subprocess.run(["sh",script,"--unpack-only"],env=env,check=True,timeout=10)
            assert (d/"native-v2/session.sh").read_text()==session and note.read_text()=="private"
        shutil.rmtree(d/"native-v2")
        assert note.read_text()=="private"
        print("PASS package install, re-run, removal of runtime and preservation of test notes")
