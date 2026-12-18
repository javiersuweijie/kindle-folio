"""Run with a release editor binary. Measures host input to published grayscale
frame including command I/O, excluding physical E Ink latency. No timing gate.
"""
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

from lasso_preview import event, W, H

def stroke(x, y):
    points = [[x + .75*j, y + 7*math.sin(j*.5), .6] for j in range(50)]
    return dict(kind="pen", rect=dict(x=x, y=y-7, w=37, h=14), size=2, gray=21, points=points)

def run(case, items, right, bottom):
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        (root/"books").mkdir()
        (root/"books/.initialized").touch()
        book = dict(id="bec119-23-1", title="Drag", folder="Test", paper="dots", pages=[dict(items=items)])
        (root/"last-book").write_text(book["id"])
        (root/"books"/(book["id"]+".json")).write_text(json.dumps(book))
        with (root/"panel").open("wb") as f:
            f.truncate(64+W*H)
        env = dict(os.environ, FOLIO_ROOT=d, FOLIO_PANEL=d+"/panel")
        with subprocess.Popen(sys.argv[1:], env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True) as app:
            def send(commands):
                app.stdin.write(commands+"state\n")
                app.stdin.flush()
                return json.loads(app.stdout.readline())
            send("key 34 0\n")
            start = time.perf_counter()
            s = send(event("down",36,135)+event("move",right,135)+event("move",right,bottom)
                     +event("move",36,bottom)+event("up",36,135))
            assert s["lasso"] and s["items"]==len(items), s
            send(event("down",86,180))
            setup = 1000*(time.perf_counter()-start)
            times = []
            for i in range(41):
                x, y = 92+i*2, 187+i*3
                t = time.perf_counter()
                send(event("move",x,y))
                times.append(1000*(time.perf_counter()-t))
            out = send(event("up",x,y))
            assert out["lasso"] and abs(out["lasso"]["x"]-s["lasso"]["x"]-(x-86))<1, out
            print(f'{case} ({len(items)} strokes) loop + setup {setup:.2f}, first {times[0]:.2f}, '
                  f'median {statistics.median(times[1:]):.2f}, p95 {sorted(times[1:])[37]:.2f} ms', flush=True)
            app.stdin.close()
            assert app.wait(timeout=90)==0

if __name__ == "__main__":
    page = [stroke(40+j*44,155+i*21) for i in range(32) for j in range(15)]
    run("small",[stroke(70,186),stroke(120,186)],170,210)
    run("busy",page,210,228)
    run("large",page,564,558)
