"""Render different same-length text samples. Missing glyph boxes yield identical pixels."""
import os,sys,json,subprocess,tempfile
from pathlib import Path
from PIL import Image,ImageChops

def tap(x,y):
    xy=f"{round(2.5*x)} {round(2.5*y)}"
    return f"touch down {xy}\ntouch up {xy}\n"

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    note=root/"notes/阅读.md"
    note.parent.mkdir()
    launch="key 15 0\n"+tap(85,948)+tap(90,156)+tap(70,156)
    def run(cmd):
        p=subprocess.run(sys.argv[1:],env=dict(os.environ,FOLIO_ROOT=tmp),input=cmd+"state\n",
                         timeout=140,capture_output=True,check=True,text=True)
        assert not p.stderr,p.stderr
        return json.loads(p.stdout.splitlines()[-1])
    samples=["学习阅读 繁體中文 日本語 かな カナ 한국어 Русский Ελληνικά Tiếng Łódź",
             "观察思考 書寫筆記 図書館 ゆき ハナ 기록장 Заметки Γράμματα Việt Český"]
    for i,s in enumerate(samples):
        note.write_text("\n\n".join(s.split()))
        r=run(launch+f"shot {root}/{i}.png\n"+tap(664,41)+f"shot {root}/e{i}.png\n")
        assert r["menu"]=="edit" and r["mdFile"]==note.name,r
    for kind,bottom in [("",2180),("e",1280)]:
        imgs=[Image.open(root/f"{kind}{i}.png").convert("L") for i in [0,1]]
        diff=ImageChops.difference(*imgs).crop((42,206,1670,bottom))
        rows=[y for y in range(diff.height) if diff.crop((0,y,diff.width,y+1)).getextrema()[1]>80]
        groups=1+sum(b-a>30 for a,b in zip(rows,rows[1:]))
        assert groups>= (5 if kind else 10),(kind,groups)
    body="# 中文标题\n\n"+"繁體中文和简体中文可以在同一行显示，接着是日本語と한국어。"*95
    note.write_text(body)
    assert run(launch)["mdPages"]>1
    paste="学习笔记。"
    r=run(launch+tap(664,41)+"key 107 0\npaste "+paste.encode().hex()+"\nkey 14 0\n"+tap(664,41))
    assert note.read_text()==body+paste[:-1],r
    print("PASS separate glyphs in reader and editor, mixed-script wrapping, pagination, UTF-8 paste, backspace and save")
