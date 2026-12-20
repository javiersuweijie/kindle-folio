"""Test editable notebook upgrades (optional FOLIO_PREVIOUS binary) against Wrangler's isolated local R2 service, with no cloud account."""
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
        def app(lib,script=None,cmd=None):
            exe=cmd or (scribe if lib==a else [desk])
            r=subprocess.run([*exe,*([] if script else ["--worker","sync"])],env=dict(env,FOLIO_ROOT=str(lib)),text=True,input=script,timeout=140,capture_output=True)
            status=(lib/"worker-v2.txt").read_text() if (lib/"worker-v2.txt").exists() else ""
            assert not r.returncode,(r.stderr[:300],status)
            if not script:
                print(lib.name,status,flush=True)
                return status
            return json.loads(r.stdout.splitlines()[-1])
        def tap(x,y):
            xy=f"{round(x*2.5)} {round(y*2.5)}"
            return f"touch down {xy}\ntouch up {xy}\n"
        def ink(y):
            return f"pen down 410 {y} 0.5\npen move 720 {y} 0.6\npen up 880 {y} 0.8\n"
        def paste(t):
            return "paste "+t.encode().hex()+"\n"
        sidebar="key 15 0\n"
        index=sidebar+tap(85,948)+tap(90,156)+tap(330,103)+paste("Workshop.md")+"key 28 0\n"+tap(70,156)
        new="key 49 1\n"+paste("Workshop")+"key 28 0\n"+ink(960)+"key 50 0\n"+ink(1060)
        previous=os.environ.get("FOLIO_PREVIOUS")
        old=[*scribe[:-1],previous] if previous else scribe
        assert app(a,new+"state\n",old)["items"]==2
        uid=(a/"last-book").read_text()
        folder=Path("notes/Folio/Workshop")
        def book(lib):
            return lib/"books"/(uid+".json")
        def read(lib):
            return json.loads(book(lib).read_text())
        app(a,cmd=old)
        if previous:
            app(b)
            assert (b/folder/"Pages/Page-001.svg").exists() and not book(b).exists()
            clone=root/"legacy"
            shutil.copytree(b,clone)
            recovered=app(clone,index+tap(591,949)+"state\n")
            assert recovered["bookId"]!=uid and recovered["items"]==2 and "Ink copy" in recovered["title"],recovered
            assert not book(clone).exists()
            print("PASS old preview-only sync, separate editable SVG recovery and no ID collision")
            app(a)
        # Keep the desktop engine open, start a real sync, open its sidebar
        # while the transfer is in progress and draw on the received notebook.
        with subprocess.Popen([desk],env=dict(env,FOLIO_ROOT=str(b)),stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE,text=True) as client:
            def ask(cmd=""):
                client.stdin.write(cmd+"state\n")
                client.stdin.flush()
                return json.loads(client.stdout.readline())
            ask("key 31 1\n"+sidebar)
            for _ in range(250):
                r=ask()
                if book(b).is_file() and "Received" in r["status"]:
                    break
                time.sleep(.05)
            else:
                raise AssertionError(r)
            assert read(a)==read(b)
            opened=ask(tap(60,435 if (b/"books/loop.json").exists() else 382))
            assert opened["bookId"]==uid and opened["items"]==2,opened
            assert ask(ink(1234))["items"]==3
            client.stdin.close()
            assert client.wait(timeout=15)==0
        print("PASS live desktop sidebar and drawable notebook, pen pressure and highlighter preserved with PDF sync off")
        app(b)
        app(a)
        assert read(a)==read(b) and len(read(a)["pages"][0]["items"])==3
        assert "Sent 0" in app(a)
        assert "Sent 0" in app(b)
        jump=app(b,index+tap(592,949)+"state\n")
        assert jump["bookId"]==uid and jump["menu"]=="",jump
        assert len(list((b/"notes").rglob("*.folio")))==1
        print("PASS editable reverse sync, one-click Markdown to canvas and stable re-sync")
        # Text and mixed-media pages cannot be recovered from an SVG.
        doc=read(a)
        doc["pages"].extend([{"items":[]},{"items":[{"kind":"text","text":"手写笔记","size":20.0}]}])
        doc["star"]=True
        doc["links"]=["test-reference"]
        book(a).write_text(json.dumps(doc))
        app(a)
        app(b)
        assert read(b)["pages"][2]["items"][0]["text"]=="手写笔记"
        assert read(b)["pages"][1]["items"]==[] and read(b)["star"] and read(b)["links"]==doc["links"]
        assert (b/folder/"Pages/Page-003.png").is_file()
        print("PASS mixed pages, blank pages, Chinese text, links and starred state")
        for dev,y in [(a,1250),(b,1320)]:
            (dev/"last-book").write_text(uid)
            assert app(dev,ink(y)+"state\n")["items"]==4
        app(a)
        assert "Review 1" in app(b)
        [review]=list((b/"review").rglob("*.folio"))
        subprocess.run([desk,"--worker","keep-both",str(review.relative_to(b/"review"))],
                       env=dict(env,FOLIO_ROOT=str(b)),check=True)
        assert "Review 0" in app(b)
        assert read(b)["pages"]==read(a)["pages"]
        forks=[json.loads(f.read_text()) for f in (b/"books").glob("*.json")]
        [fork]=[v for v in forks if v["title"].startswith("Recovered")]
        assert fork["pages"]!=read(a)["pages"] and fork["id"]!=uid
        print("PASS simultaneous offline edits keep two independent editable notebooks")
        # Edit a previously mirrored plain-ink page, then make a reverse
        # edit on the received vectors. A preview alone cannot pass this.
        script="key 49 1\n"+paste("Brush study")+"key 28 0\n"+ink(410)
        uid=app(a,script+"state\n")["bookId"]
        folder=Path("notes/Folio/Brush study")
        app(a)
        app(b)
        assert (b/folder/"Pages/Page-001.svg").is_file()
        script="".join(tap(268,900)+tap(215,row)+ink(y) for row,y in [(604,680),(660,900),(716,1200)])
        assert app(a,script+"state\n")["items"]==4
        app(a)
        app(b)
        assert read(a)==read(b)
        assert [o.get("brush") for o in read(b)["pages"][0]["items"]]==[None,"pencil","fountain","felt"]
        preview=folder/"Pages/Page-001.png"
        assert (a/preview).read_bytes()==(b/preview).read_bytes()
        assert "Page-001.png" in next((b/folder).glob("*.md")).read_text()
        (b/"last-book").write_text(uid)
        assert app(b,ink(1450)+"state\n")["items"]==5
        app(b)
        app(a)
        assert read(a)==read(b) and len(read(a)["pages"][0]["items"])==5
        print("PASS editable brush round trip, SVG to PNG preview change and Markdown embed")
        # The base layer is hidden, so a single plain line replaces a complex PNG.
        setup=tap(268,900)+tap(215,548)+tap(707,37)+tap(510,708)+tap(490,543)+tap(682,570)
        assert app(a,setup+ink(770)+"state\n")["layers"]
        app(a)
        app(b)
        for dev in (a,b):
            p=read(dev)["pages"][0]
            assert p["hidden"] and len(p["items"])==5 and len(p["layers"][0]["items"])==1,p
            assert "Page-001.svg" in next((dev/folder).glob("*.md")).read_text()
            assert (dev/folder/"Pages/Page-001.svg").read_text().count("<path")==1
        assert app(b,ink(810)+"state\n")["items"]==2
        app(b)
        app(a)
        assert len(read(a)["pages"][0]["layers"][0]["items"])==2
        print("PASS layered companion round trip, hidden vectors retained, visible Obsidian preview")
    finally:
        if server.poll() is None:
            os.killpg(server.pid,signal.SIGTERM)
            server.wait(timeout=10)
