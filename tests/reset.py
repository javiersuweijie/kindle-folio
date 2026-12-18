"""Exercise the real editor, sync worker and isolated local R2. Never use live libraries."""
import fcntl, json, os, shutil, signal, socket, subprocess, sys, tempfile, time
import urllib.error, urllib.request
from pathlib import Path

repo = Path(__file__).resolve().parents[1]
worker = repo / "worker"
desk = [Path(sys.argv[1]).resolve()]
arm = [Path(x).resolve() if "/" in x else x for x in sys.argv[2:]] or desk
link = "folio-vault-generation.json"
pdf = repo / "tests/Folio-One-Week.pdf"
ink = "pen down 435 918 0.5\npen move 720 918 0.6\npen up 880 918 0.8\n"

def tap(x, y):
    xy = f"{round(x*2.5)} {round(y*2.5)}"
    return f"touch down {xy}\ntouch up {xy}\n"

def type_text(s):
    return "paste " + s.encode().hex() + "\n"

settings = "key 15 0\n" + tap(85, 948) + tap(90, 209)
local = settings + tap(130, 870)
shared = settings + tap(130, 947)
confirm = tap(503, 535)
erase_device = local + type_text("clear") + confirm
erase_everywhere = shared + type_text("erase all") + confirm

def write(path, content="old"):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)

def read(path):
    return json.loads(path.read_text())

def initialize(lib, cfg):
    write(lib / "folio.json", json.dumps({"webdav":cfg,"sync_pdfs":True,"keep":32}))
    return app(lib)

def engine(lib):
    return arm if lib.name == "Scribe" else desk

def app(lib, script=""):
    args = [] if script is not None else ["--worker","sync"]
    r = subprocess.run([*engine(lib), *args], input=(script+"state\n") if not args else "",
                       text=True, capture_output=True, timeout=120, env=dict(os.environ,FOLIO_ROOT=str(lib)))
    file = lib / "worker-v2.txt"
    status = file.read_text() if file.exists() else ""
    assert not r.returncode, (r.returncode,r.stderr[:400],status)
    if args:
        print(lib.name, status)
        return status
    return json.loads(r.stdout.splitlines()[-1])

def live(lib, action, expected):
    # Exercise completion and replacement of app state without restarting.
    with subprocess.Popen(engine(lib), stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                          text=True, env=dict(os.environ,FOLIO_ROOT=str(lib))) as p:
        def ask(script):
            p.stdin.write(script+"state\n")
            p.stdin.flush()
            return json.loads(p.stdout.readline())
        r = ask(action)
        for _ in range(200):
            if expected in r["status"]:
                break
            time.sleep(.08)
            r = ask("")
        assert expected in r["status"], r
        r = ask("key 44 1\n")
        assert r["items"] == 0 and not r["back"] and not r["pending"], r
        p.stdin.close()
        assert p.wait(timeout=15) == 0

def blank(lib):
    s = app(lib)
    assert s["title"] == "Untitled" and not s["items"] and not s["pending"],s
    assert (lib/"books/.initialized").exists()
    assert not list((lib/"books").glob("*.json"))
    assert not list(lib.glob(".folio-reset-*"))
    assert not list(lib.glob("dav-*.json"))
    assert not list((lib/"notes").rglob("*"))
    assert not list((lib/"documents").rglob("*.pdf"))
    assert not (lib/"trash-v1.json").exists()

def sync(lib):
    return app(lib, None)

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    scribe = root/"Scribe"
    peer = root/"Mac"
    stale = root/"Legacy"
    fresh = root/"New"
    outside = root/"original.pdf"
    write(outside,"outside")
    cfg = dict(enabled=True,url="http://127.0.0.1:1/dav/",username="folio",password="local-transport-fixture")
    initialize(scribe,cfg)
    private = scribe/"notes/private.md"
    write(private)
    # Enter, keyboard modifiers, wrong and absent confirmations, Cancel and Escape.
    for action in (local+confirm,local+type_text("erase all")+confirm,
                   shared+type_text("clear")+confirm, shared+type_text("erase all")+"key 28 1\n"):
        assert app(scribe,action)["menu"]=="edit"
    assert app(scribe,local+type_text("clear")+"key 28 0\n"+tap(136,533))["menu"]=="services"
    assert app(scribe,shared+"key 1 0\n")["menu"]=="services"
    app(scribe,erase_everywhere)
    assert private.exists() and read(scribe/"folio.json")["webdav"]["enabled"]
    with (scribe/".folio-worker.lock").open("a") as busy:
        fcntl.flock(busy,fcntl.LOCK_EX)
        app(scribe,erase_device)
        assert private.exists()
    (scribe/"history").symlink_to(root)
    app(scribe,erase_device)
    assert private.exists() and outside.exists()
    (scribe/"history").unlink()
    print("PASS exact phrases, no Enter submission, Cancel, Escape, offline server, lock and symlink refusal")
    for rel in ["notebooks/old.json","notes/.obsidian/app.json","notes/Archive/Folio/deleted.svg",
                "review/pending.md","history/old","trash/old","pdf-reload/book","import/input.PDF",
                "documents/book.pdf","PDFs/sub/export.pdf","dav-1234567890abcdef.json"]:
        write(scribe/rel)
    (scribe/"notes/external").symlink_to(outside)
    keep = ["ui-suspension-off","pen-mode-off","native-v2/test","import/keep.txt","PDFs/keep.txt"]
    for rel in keep:
        write(scribe/rel)
    live(scribe,ink+erase_device, "Device cleared")
    blank(scribe)
    assert outside.read_text()=="outside"
    assert all((scribe/k).exists() for k in keep)
    for rel in ("notebooks","review","history","trash","pdf-reload","PDFs/sub/export.pdf","import/input.PDF",link):
        assert not (scribe/rel).exists(),rel
    assert read(scribe/"folio.json")==dict(webdav=dict(cfg,enabled=False),sync_pdfs=True,keep=32)
    print("PASS real local reset, blank restart, no undo, settings and unrelated files retained, sync paused")
    stage = scribe/".folio-reset-staging/data"
    stage.mkdir(parents=True)
    write(private)
    (scribe/"notes").rename(stage/"notes")
    (scribe/"notes").mkdir()
    (scribe/"books").rename(stage/"books")
    app(scribe)
    assert private.exists() and not stage.exists()
    retired = scribe/".folio-reset-committed/data"
    retired.mkdir(parents=True)
    (scribe/"notes").rename(retired/"notes")
    (scribe/"books").rename(retired/"books")
    blank(scribe)
    print("PASS startup restores pre-commit moves and finishes committed removal")
    shutil.copytree(worker/"src",root/"src")
    shutil.copy(worker/"wrangler.toml",root)
    write(root/".dev.vars","DAV_PASSWORD=local-transport-fixture\n")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        port=sock.getsockname()[1]
    cfg["url"]=f"http://127.0.0.1:{port}/dav/"
    env=dict(os.environ,WRANGLER_SEND_METRICS="false",WRANGLER_HIDE_BANNER="true",XDG_CONFIG_HOME=tmp)
    server=subprocess.Popen([worker/"node_modules/.bin/wrangler","dev","--local","--ip","127.0.0.1","--port",str(port)],
                            env=env,cwd=root,start_new_session=True,stdout=subprocess.DEVNULL)
    try:
        http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
        for _ in range(150):
            try:
                http.open(cfg["url"],timeout=1)
            except urllib.error.HTTPError as e:
                if e.code==401:
                    break
            except OSError:
                pass
            time.sleep(.1)
        else:
            raise AssertionError("Timed out starting isolated Worker")
        for lib in (scribe,peer,stale):
            initialize(lib,cfg)
        assert app(scribe,f"import {pdf}\n"+ink)["items"]==1
        write(private)
        sync(scribe)
        sync(peer)
        sync(stale)
        assert list((peer/"notes").rglob("Original.pdf"))
        assert (peer/"notes/private.md").exists()
        (stale/link).unlink() # 0.5.x only has a hashed sync index
        assert list(stale.glob("dav-*.json"))
        write(peer/"notes/offline.md")
        write(peer/"notes/.obsidian/unsynced")
        write(peer/"import/private.pdf")
        write(peer/"PDFs/local.pdf")
        app(peer,"key 49 1\n"+ink)
        # Leave a queued, unsent trash change.
        trash="key 15 0\n"+tap(302,41)+tap(71,435)+tap(246,946)+tap(453,588)
        assert app(peer,trash)["pending"]>0
        before=read(scribe/link)
        live(scribe,erase_everywhere,"Shared vault and this device cleared")
        blank(scribe)
        assert read(scribe/"folio.json")["webdav"]==cfg
        assert read(scribe/link)["generation"]!=before["generation"]
        assert (peer/"notes/offline.md").exists()
        write(scribe/"notes/New.md","fresh")
        sync(scribe)
        live(peer,"key 31 1\n","Shared reset applied")
        blank(peer)
        assert not (peer/"import/private.pdf").exists() and not (peer/"PDFs/local.pdf").exists()
        assert read(peer/link)==read(scribe/link)
        assert "device cleared" in sync(stale)
        blank(stale)
        sync(peer)
        assert (peer/"notes/New.md").read_text()=="fresh"
        assert not (peer/"notes/offline.md").exists() and not list((peer/"notes").rglob("Original.pdf"))
        print("PASS shared wipe, offline private files, PDFs, ink, stale Trash, live editor, legacy peer and clean resync")
        initialize(fresh,cfg)
        write(fresh/"notes/First.md")
        sync(fresh)
        assert (fresh/"notes/First.md").exists() and (fresh/"notes/New.md").exists()
        app(fresh,erase_device)
        blank(fresh)
        sync(scribe)
        assert (scribe/"notes/First.md").exists()
        print("PASS first-time connection retained, local reset preserved shared vault")
        write(scribe/"notes/unsynced-again.md")
        app(peer,erase_everywhere)
        blank(peer)
        assert "device cleared" in sync(scribe)
        blank(scribe)
        assert read(peer/link)==read(scribe/link)
        print("PASS second reset in reverse direction")
    finally:
        if server.poll() is None:
            os.killpg(server.pid,signal.SIGTERM)
            server.wait(timeout=10)
