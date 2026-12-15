import sys,os,json,subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
def cmd(action,x,y):
    return "pen %s %s %s 0.55\n"%(action,round(2.5*x),round(2.5*y))
def tap(x,y):
    return cmd("down",x,y)+cmd("up",x,y)
def drag(x,y,u,v):
    return cmd("down",x,y)+cmd("move",(x+u)/2,(y+v)/2)+cmd("up",u,v)
with TemporaryDirectory() as td:
    root=Path(td)
    data="key 49 1\npaste 546f6f6c73\nkey 28 0\n"
    data+=tap(492,900)+tap(521,811)+drag(55,215,220,390)+"state\n"
    data+=tap(116,900)+drag(55,215,155,315)+"state\n"
    data+=tap(312,900)+drag(160,500,263,500)+"state\n"
    data+=tap(372,900)+tap(178,500)+"state\n"
    data+=tap(432,900)+tap(100,600)+"paste 416e2069646561\n"+tap(660,44)+"state\n"
    data+=tap(707,37)+tap(507,178)+"state\n"
    data+=tap(292,965)+"state\n"
    p=subprocess.run([sys.argv[1]],input=data,text=True,capture_output=True,env=dict(os.environ,FOLIO_ROOT=td),timeout=40,check=True)
    states=[json.loads(l) for l in p.stdout.splitlines()]
    assert [s["items"] for s in states]==[1,1,2,1,2,0,2],states
    book=json.loads((root/"books"/((root/"last-book").read_text()+".json")).read_bytes())
    arrow,text=book["pages"][0]["items"]
    assert arrow["kind"]=="arrow" and 154<arrow["rect"]["x"]<156,arrow
    assert text["text"]=="An idea" and len(book["pages"])==2,book
    assert list((root/"notes/Folio").rglob("*.png"))
    print("PASS shape palette, drag-to-move, marker, eraser, text, pages, mixed media mirror")
