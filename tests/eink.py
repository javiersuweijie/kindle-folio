"""Check real 1860 x 2480 renderer output. Uses Pillow for pixel assertions only."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from PIL import Image, ImageChops

def tap(x,y):
    point=f"{round(x*2.5)} {round(y*2.5)}"
    return f"touch down {point}\ntouch up {point}\n"

with TemporaryDirectory() as d:
    root=Path(d)
    def drive(commands):
        p=subprocess.run([sys.argv[1]],input=commands+"state\n",env=dict(os.environ,FOLIO_ROOT=d),
                         text=True,capture_output=True,timeout=45,check=True)
        assert not p.stderr,p.stderr
        return json.loads(p.stdout.splitlines()[-1])
    def shot(name): return f"shot {d}/{name}.png\n"
    def screen(name): return Image.open(root/(name+".png")).convert("L")
    def compare(a,b):
        return ImageChops.difference(screen(a),screen(b)).getbbox()
    twice=tap(62,944)*2
    text="ideas café | " * 62
    drive("key 49 1\n"+shot("blank")+tap(48,756)+shot("q")+twice+shot("qfull")+
          "paste "+text.encode().hex()+"\n"+shot("text")+twice+shot("fresh")+
          tap(688,615)+shot("clear"))
    assert compare("q","qfull") is None,compare("q","qfull")
    assert compare("text","fresh") is None,compare("text","fresh")
    assert compare("blank","clear") is None,compare("blank","clear")
    x,y,xx,yy=compare("blank","q")
    assert yy-y<73 and xx-x<150 and yy<350
    file=root/"notes/Check.md"
    file.write_text("")
    open_note="key 15 0\n"+tap(85,948)+tap(90,156)+tap(71,156)+tap(661,41)
    drive(open_note+tap(55,945)+tap(48,756)+tap(48,756)+"paste "+text.encode().hex()+"\n"+shot("partial")+tap(665,43))
    assert file.read_text()=="Qq"+text
    drive(open_note+tap(694,615)+shot("again"))
    assert compare("partial","again") is None,compare("partial","again")
    print("PASS partial typing, wrapping, shift and clearing match a fresh redraw. Key bounds",xx-x,yy-y)
    commands="key 49 1\npaste 536372696265\nkey 28 0\n"
    # Widely spaced, nearly horizontal samples: even at 120px intervals
    # each column in the stroke must have a contiguous near-black core.
    commands+="pen down 100 500 0.50\n"
    for i in range(1,14): commands+=f"pen move {100+120*i} {500+18*(i%2)} 0.50\n"
    commands+="pen up 1660 518 0.50\n"+shot("live")
    commands+="key 44 1\nkey 44 3\n"+shot("redo")
    for i in range(200):
        y=600+i*7
        commands+=f"pen down 200 {y} 0.6\npen move 210 {y+1} 0.6\npen up 260 {y} 0.6\n"
    commands+="key 44 1\n"*40+"key 44 3\n"*40
    r=drive(commands)
    assert r["items"]==201,r
    live=screen("live")
    assert all(min(live.getpixel((i,j)) for j in range(492,527))<40 for i in range(100,1661))
    assert compare("live","redo") is None, compare("live","redo")
    assert drive("")["items"]==201
    stored=json.loads((root/"books"/((root/"last-book").read_text()+".json")).read_text())
    objects=stored["pages"][0]["items"]
    assert [obj["points"][0][1] for obj in objects[1:]]==[(600+i*7)/2.5 for i in range(200)]
    print("PASS no gaps across 1,561 columns, exact redo, 200 stroke burst, undo/redo and restart")
