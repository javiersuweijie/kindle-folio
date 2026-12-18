"""Observe the live grayscale buffer during drag, including before pen-up."""
import json
import mmap
import os
from pathlib import Path
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory

W, H = 1860, 2480

def event(phase, x, y, tool="pen"):
    return f"{tool} {phase} {round(x*2.5)} {round(y*2.5)} 0.6\n"

def loop():
    return (event("down", 115, 240) + event("move", 290, 240)
            + event("move", 290, 370) + event("move", 115, 370) + event("up", 115, 240))

def point(frame, x, y):
    return frame[round(y*2.5)*W+round(x*2.5)]

def test(root, panel, app, pdf):
    def send(commands=""):
        app.stdin.write(commands+"state\n")
        app.stdin.flush()
        return json.loads(app.stdout.readline())
    def screen():
        seq, w, h = struct.unpack_from("=Iii", panel)
        assert seq and not seq % 2 and (w,h)==(W,H)
        return panel[64:]
    if pdf:
        plan = Path(__file__).with_name("Folio-One-Week.pdf").resolve()
        send(f"import {plan}\nkey 25 0\n")
    else:
        send("key 49 1\npaste 44726167\nkey 28 0\n")
    # A partial stroke, plus stationary ink in the path of the moving piece.
    send(event("down", 70, 300)+event("up", 330, 300)
         +event("down", 432, 220)+event("up", 432, 570)+"key 34 0\n")
    # Dismiss the lasso usage hint before comparing page pixels.
    send(event("down",372,815)+event("up",372,815))
    before = screen()
    state = send(loop())
    assert state["lasso"] and state["items"]==2, state
    file = root/"books"/(state["bookId"]+".json")
    saved = file.read_bytes()
    tool = "touch" if pdf else "pen"
    def move(x,y):
        return event("move",x,y,tool)
    send(event("down",170,300,tool)+move(400,416))
    first = screen()
    assert point(first,390,416)<55 and point(first,432,378)<55
    assert point(first,97,300)<55 and point(first,310,300)<55
    # Compare the complete frame against a second path to the same position.
    # Reverse, cross both screen boundaries and overlap the floating toolbar.
    seq = panel[:4]
    send(move(400,416))
    assert panel[:4]==seq, "identical sample repainted"
    send(move(390,410)+move(102,302)+move(3,128)+move(735,640)+move(445,899))
    at_bar = screen()
    assert at_bar[2170*W:2320*W]==before[2170*W:2320*W], "toolbar covered"
    send(move(400,416))
    assert screen()==first, "preview left a trail after reversing"
    assert file.read_bytes()==saved, "drag changed storage before lift"
    send(move(480,55))
    assert screen()[:180*W]==before[:180*W], "header covered"
    # Commit at a coordinate never previewed. One undo must restore the full
    # unsplit stroke and all stationary PDF or notebook pixels.
    final = send(event("up",306,520,tool))
    assert final["items"]==4 and final["lasso"], final
    assert abs(final["lasso"]["x"]-state["lasso"]["x"]-136)<0.1
    assert abs(final["lasso"]["y"]-state["lasso"]["y"]-220)<0.1
    assert point(screen(),306,520)<55
    send("key 44 1\n")
    restored=screen()
    assert restored[190*W:2150*W]==before[190*W:2150*W], "page did not restore"
    # Return to the exact origin without changing the model or cutting ink.
    send(loop()+event("down",170,300,tool)+move(204,374)+event("up",170,300,tool))
    assert send()["items"]==2
    print("PASS", "PDF touch" if pdf else "notebook pen", "live drag, reversal, clipping, controls, exact drop and undo")

if __name__=="__main__":
    for pdf in (False,True):
        with TemporaryDirectory() as td:
            path=Path(td)/"panel"
            with path.open("w+b") as f:
                f.truncate(64+W*H)
                env=dict(os.environ,FOLIO_ROOT=td,FOLIO_PANEL=str(path))
                with mmap.mmap(f.fileno(),0) as panel, subprocess.Popen(
                    sys.argv[1:],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True
                ) as app:
                    try:
                        test(Path(td),panel,app,pdf)
                    finally:
                        app.stdin.close()
                        assert app.wait(timeout=90)==0
