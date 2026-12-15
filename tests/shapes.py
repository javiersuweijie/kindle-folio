"""Replay the box/oval crash, including direction reversals, zoom and saves."""
import json, os, subprocess, sys, tempfile
from pathlib import Path

def point(phase,x,y):
    return f"pen {phase} {round(x*2.5)} {round(y*2.5)} 0.65\n"

def tap(x,y):
    return point("down",x,y)+point("up",x,y)

with tempfile.TemporaryDirectory() as tmp:
    script="key 49 1\npaste 536861706573\nkey 28 0\n"
    expected=[]
    for shape,kind in enumerate(("box","circle","arrow","line")):
        script+=tap(492,900)+tap(397+62*shape,811)
        for dx,dy in [(156,104),(-156,104),(-156,-104),(156,-104)]:
            x,y=360,400
            script+=point("down",x,y)+point("move",420,400)+point("move",360,454)
            script+=point("move",320,356)+point("up",x+dx,y+dy)
            expected.append((kind,dict(x=min(x,x+dx),y=min(y,y+dy),w=156,h=104)))
    script+=tap(492,900)+tap(459,811)+point("down",360,400)+point("move",432,420)+point("up",500,400)
    script+="key 13 0\n"+point("down",372,496)+point("move",397,546)+point("up",272,396)
    script+="key 44 1\nstate\nkey 44 3\nstate\n"
    env=dict(os.environ,FOLIO_ROOT=tmp)
    def run(cmd):
        p=subprocess.run(sys.argv[1:],input=cmd,env=env,text=True,capture_output=True,timeout=360)
        assert p.returncode==0 and not p.stderr,p.stderr
        return [json.loads(l)['items'] for l in p.stdout.splitlines()]
    assert run(script)==[16,17]
    root=Path(tmp)
    items=json.loads((root/'books'/((root/'last-book').read_text()+'.json')).read_text())["pages"][0]["items"]
    for (kind,rect),o in zip(expected,items):
        assert (o["kind"],o["rect"])==(kind,rect),o
        assert len(o["points"])==(0 if kind in ["box","circle"] else 2)
    assert items[-1]["rect"]==dict(x=292,y=416,w=80,h=80)
    assert run("state\n")==[17]
    print("PASS 4 shapes in four directions, zero-area release, zoom, undo, redo and reopen")
