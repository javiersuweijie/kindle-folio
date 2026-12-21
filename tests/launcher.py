"""Linux simulation. Real shell, supervisor, signals and child exits. No Kindle devices or services."""
import os, signal, sys, shutil, subprocess, tempfile, time
from pathlib import Path
from contextlib import contextmanager
base=Path(__file__).resolve().parents[1]
session=(base/"kindle/session.sh").read_text()
launcher=(base/"kindle/launcher.sh").read_text()
supervisor=(base/"kindle/supervisor.rs").read_text()
bootstrap=(base/"kindle/bootstrap.rs").read_text()
assert all(word not in session+launcher+supervisor+bootstrap for word in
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
    import json, shlex
    build=subprocess.check_output(['cargo','test','--locked','--release','--features','kindle',
        '--bin','folio','--no-run','--message-format=json'],cwd=base,text=True)
    binary=next(obj['executable'] for line in build.splitlines() for obj in [json.loads(line)]
        if obj.get('target',{}).get('name')=='folio' and obj.get('executable'))
    exe(binfile,'#!/bin/sh\nexport FOLIO_TEST_ROLE="$1"\nexec '+shlex.quote(binary)+' --exact fixture::role --nocapture\n')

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
    if [ "$CASE" = wakePreflight ] && [ -s editorpid ]; then exit 2; fi
    [ "$CASE" = otherdevice ] || touch "$FOLIO_SCRIBE_PROBE"
    exit 0 ;;
--bootstrap) exec "$GUARD" "$1" ;;
--runtime-v1) echo $$ >supervisorpid; exec "$GUARD" "$1" ;;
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
        if (case.startswith('card') or case.startswith('burst')) and not P('sleep-card-off').exists():
            assert os.environ.get('FOLIO_SLEEP_CARD')=='1'
            size=1860*2480-(case=='cardShort')
            assert os.pwrite(0,b'Z'*size,0)==size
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
            if case!='badpanel':(s/'panel').unlink()
            sys.exit(0)
    time.sleep(.02)
sys.exit(11)
""")
    exe(d/'bin/lipc-wait-event',"""#!/bin/sh
[ "$*" = "-m -s 0 com.lab126.powerd goingToScreenSaver,outOfScreenSaver" ] || exit 2
echo $$ >watchpid
case "$CASE" in nowatcher|pinnowatcher) exit 1 ;; esac
# Only deliver edges following this subscription. A real multi-event
# listener stays alive throughout both the sleep and the wake transitions.
if [ -s wake-event ];then
    while [ -s wake-event ];do sleep .01;done
fi
while [ ! -s event ] && [ ! -s wake-event ];do sleep .01;done
if [ -s event ];then cat event; echo;fi
echo $$ >wakepid
while [ ! -s wake-event ];do sleep .01;done
cat wake-event
echo
exec sleep 60
""")
    exe(d/'bin/lipc-get-prop',"""#!/bin/sh
case "$*" in
"com.lab126.powerd battLevel") echo 90 ;;
"-s com.lab126.powerd state") [ "$CASE" != unknown ] && cat sys/state ;;
"-s com.lab126.blanket load")
  if [ ! -e session/released ] && [ "$CASE" = card ];then
    echo 'splash screensaver lowbatt'
    exit 0
  fi
  [ -e session/released ] && [ ! -e session/pen-on ] || exit 10
  case "$CASE" in
    cardMissing) exit 1;;
    cardAds) echo 'splash ad_screensaver screensaver';;
    cardPin) touch sys/var/local/system/userpasswdenabled; echo screensaver;;
    cardRace) printf outOfScreenSaver >wake-event; sleep .08; echo screensaver;;
    *) echo 'splash, screensaver, lowbatt';;
  esac ;;
"-s com.lab126.pillow disableEnablePillow")
  case "$CASE" in writeonly|missing|cardNoUI) exit 1;;slow) exec sleep 10;;esac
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
def fixture(d,case,guard,prepare=None):
    env=install(d,case,guard)
    if prepare:prepare(env)
    children={}
    pro=None
    try:
        names=['statusbar','chromebar','awesome','usbstatus','powerchrome']
        if case in ('missing','slow','writeonly','cardNoUI'):names=names[3:]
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

def wake_test(d,case,guard):
    d.mkdir()
    session=d/'session'
    panel=d/'sys/dev/fb0'
    def log():return (d/'folio-v2.log').read_text()
    def pid(name):return int((d/name).read_text())
    def native():
        assert panel.read_text()=='LOCKED' and not (d/'home-log').exists()
        assert (d/'sys/pillow').read_text().strip()=='enabled'
        assert all(state(c.pid)!='T' for c in children.values())
    with fixture(d,case,guard) as (proc,children):
        for cycle in range(2 if case=='resume' else 1):
            await_condition(lambda:(session/'quiet').exists(),'running editor')
            editor=pid('editorpid')
            (session/'damage').touch()
            await_condition(lambda:state(children['awesome'].pid)=='T','paused window manager')
            panel.write_text('LOCKED')
            put(d/'sys/state','screenSaver')
            # Exercise both a raw button arriving before LIPC and idle sleep.
            if not cycle:
                (session/'power').touch()
                await_condition(lambda:(session/'released').exists(),'early button release')
            if case=='wakeOff': (d/'wake-resume-off').touch()
            if case!='wakeState':
                put(d/'event','goingToScreenSaver 2')
            if case=='wakeOff':
                assert proc.wait(timeout=4)==0 and 'wake confirmed' not in log()
                native()
                break
            await_condition(lambda:log().count('screensaver confirmed')>cycle and (case=='wakeState' or (d/'wakepid').exists()),'passive wake listener')
            assert state(editor)=='-' and (session/'released').exists()
            assert not (session/'owned').exists() and not (session/'panel').exists()
            native()
            if case!='wakeState':
                assert pid('wakepid')==pid('watchpid')
                (d/'event').unlink()
            if case=='wakePin':put(d/'sys/var/local/system/userpasswdenabled','1')
            if case=='wakeLost':
                os.kill(pid('wakepid'),signal.SIGKILL)
            else:
                if case in ('resume','wakeDelayed','wakeState','wakeTransient'):
                    panel.write_text('FRESH'+str(cycle))
                if case=='wakeTransient':
                    put(d/'sys/state','unknown')
                    time.sleep(.27)
                    put(d/'sys/state','suspended')
                    assert pid('editorpid')==editor
                if case!='wakeDelayed':
                    put(d/'sys/state','unknown' if case=='wakeUnknown' else 'active')
                if case!='wakeMissed':
                    put(d/'wake-event','garbage' if case=='wakeInvalid' else 'outOfScreenSaver 1')
                if case=='wakeDelayed':
                    time.sleep(1.5)
                    assert pid('editorpid')==editor
                    put(d/'sys/state','"active"')
                if case=='wakeAnotherSleep':
                    await_condition(lambda:not (session/'released').exists(),'listener re-armed')
                    put(d/'sys/state','screenSaver')
                    put(d/'event','goingToScreenSaver')
            if case not in ('resume','wakeDelayed','wakeState','wakeTransient'):
                assert proc.wait(timeout=5)==0 and pid('editorpid')==editor
                assert 'Manual return' in (d/'last-wake.log').read_text()
                native()
                break
            await_condition(lambda:(session/'quiet').exists() and pid('editorpid')!=editor,'resumed editor')
            assert panel.read_text()=='DRAWN' and (session/'panel').read_text()=='FRESH'+str(cycle)
            assert 'first frame' in (d/'last-wake.log').read_text()
            assert not any((session/name).exists() for name in ('power','sleep','released','damage','permit','approved'))
            assert state(children['awesome'].pid)!='T'
            assert not (d/'home-log').exists()
            (d/'wake-event').unlink()
            (d/'wakepid').unlink()
        if case in ('resume','wakeDelayed','wakeState','wakeTransient'):
            (d/'close').touch()
            assert proc.wait(timeout=5)==0 and panel.read_text()=='HOME'
            assert (d/'home-log').read_text().splitlines()==['request']
        assert not session.exists() and not (d/'unclean-v2').exists()
        assert (d/'notes/keep.md').read_text()=='private notes/keep.md'
        print('PASS',case,flush=True)

def burst_test(d,case,guard):
    d.mkdir()
    with fixture(d,case,guard) as (proc,children):
        s=d/'session'
        await_condition(lambda:(s/'quiet').exists(),'first editor')
        first=(d/'editorpid').read_text()
        # Both edges arrive before the first editor finishes cleanup. The
        # one-shot implementation missed this pair and returned to Home.
        extra='\ngoingToScreenSaver 2' if case=='burstSleep' else ''
        put(d/'event','goingToScreenSaver 4\noutOfScreenSaver 6'+extra)
        await_condition(lambda:(d/'wakepid').exists(),'queued events')
        (d/'event').unlink()
        if case=='burst':
            await_condition(lambda:(s/'quiet').exists() and (d/'editorpid').read_text()!=first,'rapid wake')
            assert not (d/'home-log').exists()
            (d/'close').touch()
        assert proc.wait(timeout=5)==0
        assert not s.exists() and all(state(c.pid)!='T' for c in children.values())
        assert 'submitted Sleeping' not in (d/'folio-v2.log').read_text()
        if case=='burstSleep':
            assert (d/'editorpid').read_text()==first and not (d/'home-log').exists()
        else:
            assert 'received ordered' in (d/'folio-v2.log').read_text()
        print('PASS',case,flush=True)

def firmware_test(d,case,guard,version,reason):
    # A valid hardware probe and unsupported firmware must have distinct logs.
    d.mkdir()
    def setup(env):
        f=d/'sys/etc/prettyversion.txt'
        if version is None:f.unlink()
        else:put(f,'Kindle '+version+' (12345)')
    with fixture(d,case,guard,setup) as (proc,children):
        await_condition(lambda:(d/'session/alive').exists(),'editor without auto return')
        put(d/'sys/dev/fb0','WALLPAPER')
        put(d/'sys/state','screenSaver')
        put(d/'event','goingToScreenSaver 2')
        assert proc.wait(timeout=6)==0
        log=(d/'folio-v2.log').read_text()
        assert f"scribe={str(case!='otherdevice').lower()} firmware={version or 'unreadable'}" in log
        assert 'auto_return=false' in log and 'buffer_ready=false' in log
        assert 'automatic return unavailable ('+reason+')' in log
        assert 'Manual return · '+reason in (d/'last-wake.log').read_text()
        assert (d/'sys/dev/fb0').read_text()=='WALLPAPER'
        assert all(state(c.pid)!='T' for c in children.values())
        if case!='pin':
            assert 'hybrid=false' in log and not (d/'changes').exists()
        print('PASS firmware',version,reason,flush=True)

def card_test(d,case,guard,version='5.18.2'):
    d.mkdir()
    panel=d/'sys/dev/fb0'
    session=d/'session'
    def log():return (d/'folio-v2.log').read_text()
    def setup(env):
        put(d/'sys/etc/prettyversion.txt','Kindle '+version+' (12345)')
        if case=='cardOff':(d/'sleep-card-off').touch()
    def ready():
        if case=='cardNoUI':return (session/'alive').exists() and 'no reliable Pillow' in log()
        return (session/'quiet').exists()
    with fixture(d,case,guard,setup) as (proc,children):
        for cycle in range(2 if case=='card' else 1):
            await_condition(ready,'card editor')
            assert f'scribe=true firmware={version} supported=true' in log()
            assert 'hybrid=true auto_return=true' in log()
            editor=(d/'editorpid').read_text()
            if case=='card':
                assert state(children['awesome'].pid)=='T' and 'guarded sleep display armed' in log()
            if case=='cardOff':assert 'card_enabled=false' in log()
            panel.write_text('WALLPAPER')
            put(d/'sys/state','readyToSuspend' if case=='cardDeep' else 'screenSaver')
            if not cycle:put(session/'power','button' if case=='cardButton' else '')
            if case=='cardDelayed':put(d/'sys/state','active')
            if case not in ('cardButton','cardUnverified'):
                put(d/'event','goingToScreenSaver 4' if cycle else 'goingToScreenSaver 2')
            if case=='cardDelayed':
                await_condition(lambda:'screensaver confirmed' in log(),'first event before power state')
                time.sleep(.09)
                assert panel.read_text()=='WALLPAPER'
                put(d/'sys/state','screenSaver')
            await_condition(lambda:log().count('Sleep: submitted')+log().count('Sleep: keeping')>cycle,'card decision')
            assert (session/'released').exists() and not (d/'home-log').exists()
            if case in ('card','cardButton','cardLatePin','cardCrash','cardLateWake','cardDelayed','cardNoUI'):
                assert log().count('submitted Sleeping')==cycle+1
                assert panel.read_bytes()==b'Z'*(1860*2480)
                if case=='cardNoUI':assert not (session/'owned').exists()
                else:assert (session/'owned').exists() and state(children['statusbar'].pid)=='T'
                if case=='cardLateWake':
                    # Native power can change before the corresponding event.
                    put(d/'sys/state','active')
                    panel.write_text('AWAKE')
                    await_condition(lambda:not (session/'owned').exists(),'power changed before repair')
                    assert panel.read_text()=='AWAKE'
                if case=='cardCrash':
                    os.kill(int((d/'supervisorpid').read_text()),signal.SIGKILL)
                    assert proc.wait(timeout=8)!=0
                    assert not session.exists() and all(state(c.pid)!='T' for c in children.values())
                    assert (d/'sys/pillow').read_text().strip()=='enabled'
                    print("PASS",case,flush=True)
                    return
                if case=='cardLatePin':
                    put(d/'sys/var/local/system/userpasswdenabled','1')
                    panel.write_text('PIN')
                    await_condition(lambda:not (session/'owned').exists(),'PIN recovery')
                    assert panel.read_text()=='PIN'
                if case=='card':
                    for repair in range(2):
                        panel.write_text('NATIVE')
                        await_condition(lambda:log().count('repaired Sleeping')==2*cycle+repair+1,'repair')
                        assert panel.read_bytes()==b'Z'*(1860*2480)
                    panel.write_text('AFTER WINDOW')
                    time.sleep(.26)
                    assert panel.read_text()=='AFTER WINDOW'
            else:
                assert not (session/'owned').exists()
                assert all(state(c.pid)!='T' for c in children.values())
                assert panel.read_text()=='WALLPAPER' and 'submitted Sleeping' not in log()
            if case not in ('cardButton','cardUnverified'):(d/'event').unlink()
            panel.write_text('UNLOCK')
            put(d/'sys/state','active')
            if case=='cardMissing':assert 'keeping native screen (Blanket unavailable)' in log()
            if case=='cardOff':assert 'keeping native screen (sleep card disabled)' in log()
            if case!='cardRace':put(d/'wake-event','outOfScreenSaver 6' if cycle else 'outOfScreenSaver')
            if case in ('cardPin','cardLatePin'):
                assert proc.wait(timeout=5)==0 and panel.read_text()=='UNLOCK'
                assert not (d/'home-log').exists()
                break
            await_condition(lambda:ready() and (d/'editorpid').read_text()!=editor,'card wake')
            await_condition(lambda:log().count('Resumed editor reached its first frame')>cycle,'resumed frame')
            assert panel.read_text()=='DRAWN' and (session/'panel').read_text()=='UNLOCK'
            (d/'wake-event').unlink()
        if case not in ('cardPin','cardLatePin'):
            (d/'close').touch()
            assert proc.wait(timeout=5)==0 and panel.read_text()=='HOME'
        assert not session.exists() and not (d/'unclean-v2').exists()
        print('PASS',case,version,flush=True)

if __name__=="__main__":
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
        for case in ('resume','wakeDelayed','wakeState','wakeTransient','wakePin','wakeOff','wakeLost','wakeMissed','wakeUnknown','wakeInvalid','wakePreflight','wakeAnotherSleep'):
            d=root/case
            try:wake_test(d,case,guard)
            except Exception:
                print(case,(d/'folio-v2.log').read_text())
                raise
        for case in ('burst','burstSleep'):
            burst_test(root/case,case,guard)
        for case in ('card','cardMissing','cardAds','cardPin','cardRace','cardOff','cardDeep','cardShort','cardButton','cardUnverified','cardLatePin','cardCrash','cardLateWake','cardDelayed'):
            try:card_test(root/case,case,guard)
            except Exception:
                print(case,(root/case/'folio-v2.log').read_text())
                raise
        # Repeat the real supervisor paths on the first 5.20 Scribe beta.
        fw='5.20.2.0.1'
        for case in ('card','cardButton','cardMissing','cardOff','cardNoUI','cardLatePin','cardCrash'):
            card_test(root/('scribe-'+case),case,guard,fw)
        for idx,(case,version,reason) in enumerate([
                ('normal','5.20.2.0.2','unsupported firmware'),
                ('normal',None,'unsupported firmware'),
                ('otherdevice',fw,'missing Scribe hardware probe'),
                ('pin',fw,'PIN enabled or policy unreadable'),
                ('fallback',fw,'compatibility, safe or recovery mode')]):
            firmware_test(root/f'policy-{idx}',case,guard,version,reason)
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
