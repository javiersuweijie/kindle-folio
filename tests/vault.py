"""Local end-to-end test. Uses a temporary data root, mocked DAV and mocked vision."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import unquote,quote
from xml.sax.saxutils import escape
import os, base64, hashlib, json, subprocess, sys, threading, time, xml.etree.ElementTree as ET

def tag(data):
    return '"' + hashlib.sha256(data).hexdigest() + '"'

remote = {"remote folder/Notes & tasks.md": b"# From desktop\n- [ ] Read", ".obsidian/settings.md": b"ignore"}
directories = {"", "remote folder",".obsidian"}
images = []
class Mock(BaseHTTPRequestHandler):
    def log_message(self,*args):
        pass
    def reply(self, status, body=b"", etag=None):
        self.send_response(status)
        if etag: self.send_header("ETag",etag)
        self.send_header("Content-Length",str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def path_key(self):
        assert self.headers["Authorization"]=="Basic ZGVtbzp0ZXN0"
        assert self.path.startswith("/my%20notes/")
        return unquote(self.path.split("/",2)[2]).rstrip("/")
    def body(self):
        return self.rfile.read(int(self.headers["Content-Length"]))
    def do_PROPFIND(self):
        assert self.headers["Depth"]=="1"
        self.body()
        folder=self.path_key()
        assert folder in directories,folder
        xml=['<d:multistatus xmlns:d="DAV:">']
        for key in directories | remote.keys():
            if key != folder and (not key or key.rpartition("/")[0] != folder): continue
            prop = '<d:collection/>' if key in directories else ""
            etag = "" if prop else tag(remote[key])
            href = "/my%20notes/"+quote(key)+("/" if prop and key else "")
            xml.append(f"<d:response><d:href>{escape(href)}</d:href><d:propstat><d:prop><d:resourcetype>{prop}</d:resourcetype><d:getetag>{etag}</d:getetag></d:prop></d:propstat></d:response>")
        self.reply(207,("".join(xml)+"</d:multistatus>").encode())
    def do_MKCOL(self):
        directories.add(self.path_key())
        self.reply(201)
    def do_GET(self):
        b=remote[self.path_key()]
        self.reply(200,b,tag(b))
    def do_PUT(self):
        key=self.path_key()
        if key in remote:
            assert self.headers.get("If-Match")==tag(remote[key])
        else:
            assert self.headers.get("If-None-Match")=="*"
        remote[key]=self.body()
        self.reply(201,etag=tag(remote[key]))
    def do_POST(self):
        assert self.path=="/vision" and self.headers["Authorization"]=="Bearer local-fixture"
        obj=json.loads(self.body())
        text,image=obj["messages"][1]["content"]
        png=base64.b64decode(image["image_url"]["url"].split(",")[1])
        assert png.startswith(b"\x89PNG") and int.from_bytes(png[16:20],"big")==1860
        images.append(text["text"])
        self.reply(200,json.dumps({"choices":[{"message":{"content":"test draft\n- [ ] review"}}]}).encode())

def live_sync(root):
    with subprocess.Popen([sys.argv[1]],env=dict(os.environ,FOLIO_ROOT=str(root)),
                          stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as client:
        def ask(command=""):
            client.stdin.write(command+"state\n")
            client.stdin.flush()
            return json.loads(client.stdout.readline())
        state=ask("touch down 1614 91\ntouch up 1614 91\n")
        for _ in range(200):
            if not state["syncing"]:
                break
            assert not state["status"],state
            time.sleep(.03)
            state=ask()
        assert not state["syncing"],state
        client.stdin.close()
        assert client.wait(timeout=10)==0
        return state["status"]

def test(root,host):
    def run(*args,ok=True):
        cmd=[sys.argv[1],"--worker",*args]
        res=subprocess.run(cmd,env=dict(os.environ,FOLIO_ROOT=str(root)),capture_output=True,text=True,timeout=50)
        assert (res.returncode==0)==ok, res.stderr
        return (root/"worker-v2.txt").read_text()
    vault=root/"notes"
    vault.mkdir()
    (root/"books").mkdir()
    (root/"books/.initialized").touch()
    local=vault/"Field #1.md"
    local.write_text("Local")
    (vault/".private.md").write_text("Ignored")
    run("sync")
    assert local.name not in remote
    cfg={"webdav":{"url":host+"/my%20notes/","enabled":True,"username":"demo","password":"test"},
         "vision":{"endpoint":host+"/vision","enabled":True,"api_key":"local-fixture","model":"test"}}
    (root/"folio.json").write_text(json.dumps(cfg))
    run("sync")
    path="remote folder/Notes & tasks.md"
    assert remote[local.name]==b"Local" and (vault/path).read_bytes()==remote[path]
    assert not (vault/".obsidian").exists() and ".private.md" not in remote
    assert live_sync(root)==""
    assert (root/"worker-v2.txt").read_text()=="Sent 0 · Received 0 · Review 0 · Skipped 0"
    remote[path]=b"One change"
    assert "Received 1" in live_sync(root)
    assert live_sync(root)==""
    print("PASS unchanged sync is silent, an incoming edit still shows a toast")
    local.write_text("Revised")
    remote[path]=b"Changed"
    run("sync")
    assert remote[local.name]==b"Revised" and (vault/path).read_text()=="Changed"
    remote[path]=b"Desktop edit"
    (vault/path).write_text("Kindle edit")
    assert "Review 1" in live_sync(root)
    assert (vault/path).read_text()=="Kindle edit" and remote[path]==b"Desktop edit"
    assert next((root/"review").rglob("*.md")).read_text()=="Desktop edit"
    conflict=next((root/"review").rglob("*.md"))
    run("keep-both",str(conflict.relative_to(root/"review")))
    assert (vault/path).read_bytes()==remote[path]
    assert next((vault/"Recovered").rglob("*.md")).read_text()=="Kindle edit"
    assert "Review 0" in run("sync")
    svg=vault/"Example.svg"
    svg.write_text('<svg width="1860" height="2480"><desc class="hwm-strokes">[{"points":[{"x":140,"y":110},{"x":400,"y":500}],"color":"#000000","width":6}]</desc></svg>')
    run("import",svg.name)
    run("sync")
    out=next((vault/"Folio").rglob("Page-*.svg"))
    strokes=json.loads(ET.parse(out).find('.//*[@class="hwm-strokes"]').text)
    assert strokes[0]["points"][1]["y"]==200
    assert out.name in next((vault/"Folio").rglob("*.md")).read_text()
    assert any(name.startswith("Ink/HTMD_") and data==out.read_bytes() for name,data in remote.items())
    run("import",str(out.relative_to(vault)))
    assert len(list((root/"books").glob("*.json")))==2
    book=next((root/"books").glob("*.json")).stem
    run("transcribe",book,"0")
    run("ask",book,"0","What did I miss?")
    assert len(images)==2 and "literally" in images[0] and images[1]=="What did I miss?"
    drafts=list((vault/"Drafts").glob("*.md"))
    assert len(drafts)==2 and all("test draft" in p.read_text() for p in drafts)
    cfg["vision"]["enabled"]=False
    (root/"folio.json").write_text(json.dumps(cfg))
    run("transcribe",book,"0",ok=False)
    assert len(images)==2
    run("import","../folio.json",ok=False)
    # Old servers must never cause the deleted file to return or accept its removal.
    original=remote[local.name]
    record={"key":"f:"+local.name,"title":local.name,"rev":"a"*32,"deleted":int(time.time()*1000)}
    index=root/"trash-v1.json"
    index.write_text(json.dumps({"records":{record["key"]:record},"outbox":[dict(record,base="")]}))
    assert "Update the Worker" in run("sync",ok=False)
    assert not local.exists() and remote[local.name]==original
    assert len(json.loads(index.read_text())["outbox"])==1
    print("PASS · local sync, conditional updates, conflict preservation, SVG round trip and mocked vision")
if __name__=="__main__":
    with TemporaryDirectory() as td, ThreadingHTTPServer(("127.0.0.1",0),Mock) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        test(Path(td),"http://127.0.0.1:"+str(server.server_port))
        server.shutdown()
