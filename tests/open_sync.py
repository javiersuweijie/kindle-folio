"""Exercise the live editor and its real background sync worker on loopback."""
from contextlib import contextmanager
from http.server import ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import os
import struct
import subprocess
import sys
import threading
import time
from vault import Mock, directories, remote

class Server(Mock):
    def do_PROPFIND(self):
        if self.path_key() == "":
            self.server.starts += 1
            if self.server.mode == "offline":
                self.close_connection = True
                return
            if self.server.mode == "denied":
                self.body()
                self.reply(401)
                return
            if self.server.mode == "hold":
                self.server.entered.set()
                assert self.server.release.wait(8)
        super().do_PROPFIND()

def until(check):
    deadline = time.monotonic() + 12
    while not check():
        if time.monotonic() > deadline:
            raise AssertionError("Timed out waiting for live sync")
        time.sleep(.04)

@contextmanager
def session(root, safe=False):
    panel = root/"panel"
    with panel.open("wb") as f:
        f.truncate(64+1860*2480)
    env = dict(os.environ, FOLIO_ROOT=str(root), FOLIO_PANEL=str(panel))
    if safe:
        env.update(FOLIO_BOOTSTRAP_PROTOCOL="2", FOLIO_SAFE_MODE="1")
    with subprocess.Popen([sys.argv[1]], env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as app:
        def state(steps=""):
            app.stdin.write(steps+"state\n")
            app.stdin.flush()
            return json.loads(app.stdout.readline())
        def drawn():
            with panel.open("rb") as f:
                seq, w, h = struct.unpack("=Iii", f.read(12))
                return seq and not seq%2 and (w,h)==(1860,2480)
        try:
            until(drawn)
            yield state
        finally:
            app.stdin.close()
            assert app.wait(timeout=10)==0

def test(root, server):
    remote.clear()
    directories.clear()
    directories.add("")
    server.starts = 0
    server.mode = "hold"
    server.entered = threading.Event()
    server.release = threading.Event()
    (root/"books").mkdir()
    (root/"books/.initialized").touch()
    vault = root/"notes"
    vault.mkdir()
    (vault/"Local.md").write_text("Local")
    remote["From Mac.md"] = b"First version"
    def configure(enabled):
        cfg = dict(enabled=enabled, username="demo", password="test",
                   url=f"http://127.0.0.1:{server.server_port}/my%20notes/")
        (root/"folio.json").write_text(json.dumps(dict(webdav=cfg)))
    configure(False)
    with session(root) as state:
        time.sleep(.3)
        assert not state()["syncing"] and server.starts == 0
    configure(True)
    if "--kindle" in sys.argv:
        with session(root,safe=True) as state:
            time.sleep(.3)
            assert not state()["syncing"] and server.starts == 0
        print("PASS safe mode skipped startup sync")
    with session(root) as state:
        # No user action initiated this job. The canvas is responsive while
        # the server is busy, and a manual tap cannot start a second job.
        assert server.entered.wait(8)
        assert state("touch down 1614 91\ntouch up 1614 91\n")["syncing"]
        server.release.set()
        until(lambda:not state()["syncing"])
        assert "Received 1" in state()["status"]
        assert (vault/"From Mac.md").read_bytes() == remote["From Mac.md"]
        assert remote["Local.md"]==b"Local"
        assert server.starts == 1
    server.mode = "online"
    with session(root) as state:
        until(lambda:server.starts==2 and not state()["syncing"])
        time.sleep(.25)
        assert server.starts == 2 and not state()["status"]
    print("PASS one bidirectional sync per live launch, pause, duplicate tap and silent no-op")
    server.mode = "offline"
    remote["From Mac.md"] = b"While asleep"
    with session(root) as state:
        until(lambda:server.starts>=3 and not state()["syncing"])
        assert not state()["status"]
        server.mode = "online"
        until(lambda:(vault/"From Mac.md").read_bytes()==b"While asleep" and not state()["syncing"])
        assert "Received 1" in state()["status"]
    print("PASS offline start and automatic retry when the connection returned")
    server.mode = "denied"
    starts = server.starts
    with session(root) as state:
        until(lambda:"Access denied" in state()["status"])
        time.sleep(3.4)
        assert server.starts == starts+1
    print("PASS login error visible and no startup retry on HTTP 401")

if __name__=="__main__":
    with TemporaryDirectory() as td, ThreadingHTTPServer(("127.0.0.1",0),Server) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        try:
            test(Path(td),server)
        finally:
            server.shutdown()
