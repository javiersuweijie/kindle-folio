"""Run an unpacked ARM Folio against Wrangler's isolated local R2 service, with no cloud account."""
import os,sys,subprocess,socket,tempfile,shutil,json,time,signal,urllib.request,urllib.error
from pathlib import Path
worker=Path(__file__).resolve().parents[1]/"worker"
wrangler=worker/"node_modules/.bin/wrangler"
emulator=Path(sys.argv[1]).resolve()
binary=Path(sys.argv[2]).resolve()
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
        def executable(name):
            if name=="Desktop" and len(sys.argv)>3:
                return [Path(sys.argv[3]).resolve()]
            return [emulator,"-cpu","cortex-a7",binary]
        def run(name,cmd):
            lib=root/name
            subprocess.run(executable(name)+["--worker",cmd],env=dict(env,FOLIO_ROOT=str(lib)),input=json.dumps(cfg),text=True,check=True,timeout=45)
            print(name,(lib/"worker-v2.txt").read_text())
        run("Scribe","probe")
        a=root/"Scribe/notes/First note.md"
        b=root/"Desktop/notes/First note.md"
        a.write_text("Kindle upload")
        run("Scribe","sync");run("Desktop","sync")
        assert b.read_text()=="Kindle upload"
        b.write_text("Reverse change")
        run("Desktop","sync");run("Scribe","sync")
        assert a.read_text()=="Reverse change"
        def tap(x,y):
            pt=f"{round(x*2.5)} {round(y*2.5)}"
            return f"touch down {pt}\ntouch up {pt}\n"
        def choose(name,actions):
            lib=root/name
            script="key 15 0\n"+actions+tap(246,946)+tap(453,588)+"state\n"
            editor=subprocess.run(executable(name),env=dict(env,FOLIO_ROOT=str(lib)),input=script,
                                  text=True,check=True,timeout=80,stdout=subprocess.PIPE)
            result=json.loads(editor.stdout)
            assert result["pending"]==1,result
        delete=tap(85,948)+tap(90,156)+tap(302,41)+tap(71,156)
        restore=tap(85,948)+tap(90,262)+tap(60,103)
        for origin,peer in [("Scribe","Desktop"),("Desktop","Scribe")]:
            choose(origin,delete)
            run(origin,"sync");run(peer,"sync")
            assert not a.exists() and not b.exists()
            choose(peer,restore)
            run(peer,"sync");run(origin,"sync")
            assert a.read_text()==b.read_text()=="Reverse change"
        print("PASS ARM WebDAV probe, upload, reverse edit, trash and restore in both directions via local Wrangler")
    finally:
        if server.poll() is None:
            os.killpg(server.pid,signal.SIGTERM)
            server.wait(timeout=10)
