"""Test PDF sync against Wrangler's isolated local R2 service, with no cloud account."""
import os,sys,subprocess,socket,tempfile,shutil,json,time,signal,urllib.request,urllib.error
from pathlib import Path
worker=Path(__file__).resolve().parents[1]/"worker"
wrangler=worker/"node_modules/.bin/wrangler"
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    shutil.copytree(worker/"src",root/"src")
    shutil.copy(worker/"wrangler.toml",root)
    (root/".dev.vars").write_text("DAV_PASSWORD=local-transport-fixture\n")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        port=sock.getsockname()[1]
    url=f"http://127.0.0.1:{port}/dav/"
    cfg={"enabled":True,"url":url,"username":"folio","password":"local-transport-fixture"}
    env=dict(os.environ,WRANGLER_SEND_METRICS="false",WRANGLER_HIDE_BANNER="true",XDG_CONFIG_HOME=tmp)
    server=subprocess.Popen([wrangler,"dev","--local","--ip","127.0.0.1","--port",str(port)],env=env,cwd=root,start_new_session=True)
    try:
        http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
        for _ in range(150):
            try: http.open(url,timeout=1)
            except urllib.error.HTTPError as e:
                if e.code==401:break
            except OSError:pass
            time.sleep(.1)
        else:raise AssertionError("Timed out starting local Worker")
        for name in ("Scribe","Desktop"):
            lib=root/name
            (lib/"notes").mkdir(parents=True)
            (lib/"books").mkdir()
            (lib/"folio.json").write_text(json.dumps({"webdav":cfg}))
        desk=Path(sys.argv[1]).resolve()
        scribe=[Path(x).resolve() if '/' in x else x for x in sys.argv[2:]] or [desk]
        a,b=root/"Scribe",root/"Desktop"
        def app(lib,script=None):
            exe=scribe if lib==a else [desk]
            r=subprocess.run([*exe,*([] if script else ["--worker","sync"])],env=dict(env,FOLIO_ROOT=str(lib)),text=True,input=script,timeout=140,capture_output=True)
            status=(lib/"worker-v2.txt").read_text() if (lib/"worker-v2.txt").exists() else ""
            assert not r.returncode,(r.stderr[:300],status)
            if not script:
                print(lib.name,status,flush=True)
                return status
            return json.loads(r.stdout.splitlines()[-1])
        def enable(lib):
            (lib/"folio.json").write_text(json.dumps({"webdav":cfg,"sync_pdfs":True}))
        def tap(x,y):
            xy=f"{round(x*2.5)} {round(y*2.5)}"
            return f"touch down {xy}\ntouch up {xy}\n"
        plan=worker.parent/"tests/Folio-One-Week.pdf"
        # Pad a valid planner past the ordinary 16 MiB DAV ceiling.
        test=root/"Field Notes.pdf"
        test.write_bytes(plan.read_bytes() if len(scribe)>1 else plan.read_bytes()+b' '*(16*1024*1024))
        def ink(y):
            return f'pen down 435 {y} 0.5\npen move 720 {y} 0.6\npen up 880 {y} 0.8\n'
        edit=app(a,f'import {test}\n'+ink(918)+'state\n')
        assert edit["items"]==1 and edit["pages"]==12,edit
        uid=(a/"last-book").read_text()
        source=Path("Folio/Field Notes")
        md=source/"Field Notes.md"
        page=source/"Pages/Page-001.png"
        file=source/"Original.pdf"
        layer=source/"Pages/Annotations.folio"
        assert not (a/"notes"/file).exists()
        enable(a)
        app(a)
        app(b)
        assert not (b/"notes"/file).exists()
        enable(b)
        app(b)
        for rel in [md,file,page,layer]:
            assert (a/"notes"/rel).read_bytes()==(b/"notes"/rel).read_bytes(),rel
        assert (b/"notes"/file).read_bytes()==test.read_bytes()
        assert (b/"notes"/page).read_bytes().startswith(b'\x89PNG')
        assert 'Original.pdf#page=1' in (b/"notes"/md).read_text()
        def book(lib):return lib/"books"/(uid+".json")
        def count(lib):return len(json.loads(book(lib).read_text())['pages'][0]['items'])
        assert count(b)==1
        assert "Sent 0" in app(b)
        opened=app(b,'state\n')
        assert opened["links"] and opened["items"]==1,opened
        assert app(b,ink(952)+'state\n')["items"]==2
        app(b)
        app(a)
        assert count(a)==2
        assert "Sent 0" in app(a)
        print('PASS original PDF, annotated previews, private by default, active links, reverse editable ink and stable resync')
        confirm=tap(245,944)+tap(445,590)
        lib="key 15 0\n"
        assert app(b,lib+tap(85,948)+tap(90,156)+tap(70,156)*2+tap(302,41)+tap(70,156)+confirm+"state\n")["pending"]==1
        app(b);app(a)
        for device in (a,b):
            assert not book(device).exists()
            assert not (device/"notes"/source).exists()
            for rel in [md,file,page,layer]:
                assert (device/"notes/Archive"/rel).exists(),rel
        assert app(b,lib+tap(85,948)+tap(90,262)+tap(65,103)+confirm+"state\n")["pending"]==1
        app(b);app(a)
        for device in (a,b):
            assert count(device)==2
            assert (device/"notes"/file).read_bytes()==test.read_bytes()
            assert not (device/"notes/Archive"/source).exists()
        print('PASS PDF group trash and restore across both devices')
        if len(scribe)==1:
            # Two offline edits to the same page go to one review action.
            for dev,y in [(a,1021),(b,1099)]:
                (dev/'last-book').write_text(uid)
                assert app(dev,ink(y)+'state\n')["items"]==3
            app(a)
            assert "Review 1" in app(b)
            [review]=list((b/"review").rglob("*.folio"))
            subprocess.run([desk,'--worker','keep-both',str(review.relative_to(b/'review'))],
                           env=dict(env,FOLIO_ROOT=str(b)),check=True)
            assert "Review 0" in app(b)
            versions=[json.loads(f.read_text()) for f in (b/"books").glob("*.json")]
            assert len([v for v in versions if v.get("pdf")])==2
            assert json.loads(book(b).read_text())["pages"]==json.loads(book(a).read_text())["pages"]
            recovered=next(v for v in versions if v["title"].startswith("Recovered"))
            assert recovered["pages"]!=json.loads(book(a).read_text())["pages"]
            print("PASS simultaneous PDF edits retained as two editable notebooks")
    finally:
        if server.poll() is None:
            os.killpg(server.pid,signal.SIGTERM)
            server.wait(timeout=10)
