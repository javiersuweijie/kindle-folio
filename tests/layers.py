"""Native editor, emulated Scribe contacts, private library. Pass an editor command as argv."""
import json,os,subprocess,sys,tempfile,time
from pathlib import Path

def point(phase,x,y,tool="pen"):
    return f"{tool} {phase} {round(x*2.5)} {round(y*2.5)} .64\n"

def tap(x,y):
    return point("down",x,y,"touch")+point("up",x,y,"touch")

def drag(x,y,u,v,kind="pen"):
    return point("down",x,y,kind)+point("move",u,v,kind)+point("up",u,v,kind)

def paste(text):
    return "paste "+text.encode().hex()+"\n"

undo,redo="key 44 1\n","key 44 3\n"
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    def shot(name):
        if "FOLIO_SHOTS" not in os.environ:return ""
        return "shot "+os.environ["FOLIO_SHOTS"]+"/"+name+".png\n"
    def launch():
        return subprocess.Popen(sys.argv[1:],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,env=dict(os.environ,FOLIO_ROOT=tmp))
    def run(script="",**want):
        app.stdin.write(script+"state\n")
        app.stdin.flush()
        s=json.loads(app.stdout.readline())
        for key,val in want.items():assert s[key]==val,(key,val,s)
        return s
    def read():
        return json.loads((root/"books"/((root/"last-book").read_text()+".json")).read_text())["pages"][0]
    def hold(x,y,kind="touch"):
        run(point("down",x,y,kind))
        time.sleep(.64)
        return point("up",x,y,kind)
    def pop(s,dx):
        r=s["lassoPanel"]
        return tap(r["x"]+dx,r["y"]+26)
    def lasso():
        return tap(147,900)+point("down",154,264)+point("move",413,264)+point("move",413,384)+point("move",154,384)+point("up",154,264)
    with launch() as app:
        line=drag(106,302,482,302)
        s=run("key 49 1\n"+paste("Sketch")+"key 28 0\n"+line+tap(707,37)+tap(510,708),menu="layerUpgrade")
        run(tap(490,543)+line+shot("rail"),layers=True,layer=1,items=1)
        run(tap(682,283)+shot("closed")+tap(573,811),layer=1)
        run(hold(682,356)+shot("rename"),menu="edit")
        run(paste("Highlights")+tap(523,438),menu="")
        assert read()['layers'][0]['name']=="Highlights"
        original=read()['items']
        run(drag(226,296,226,316,"rubber"),items=0)
        assert read()['items']==original
        run(tap(682,527)+undo,items=1,layer=1)
        run(tap(682,432)+line,items=1)
        assert read()['layers'][0]['hidden']
        run(tap(682,432),items=1)
        s=run(lasso()+shot("copy"))
        assert s['lasso']
        run(pop(s,45)+tap(682,630),layer=2,items=0)
        run(hold(352,664)+shot("paste"),pasteTarget=[352.,664.],items=0)
        s=run(tap(318,614)+shot("placed"),items=1)
        assert s['lasso'] and s['pasteTarget'] is None
        s=run(drag(352,664,365,745),items=1)
        assert s['lasso']['y']>720
        run(pop(s,142),items=0)
        run(undo,items=1)
        run(redo,items=0)
        run(tap(682,475),layer=1)
        s=run(lasso())
        run(pop(s,145),items=2)
        page=read()
        assert page['items']==original and page['layers'][0]['items'][0]['points'][-1][0]==154
        run(undo,items=1)
        run(hold(682,465,"pen")+tap(211,437)+shot("delete"),menu="layerDelete")
        run(tap(230,543),menu="edit")
        run(tap(211,437)+tap(504,541),menu="",layerCount=2)
        run(undo,layerCount=3)
        assert read()['layers'][0]['name']=='Highlights'
        run(redo+undo,layerCount=3)
        run(tap(682,515),layer=1)
        run(tap(682,606),layer=0)
        run(hold(352,664)+tap(318,614),layer=0,items=2)
        run(tap(707,37)+tap(490,177),page=2,layer=1,items=0)
        run(hold(352,664)+tap(318,614),items=1)
        run("key 1 0\nkey 105 0\n",page=1)
        app.stdin.close()
        assert app.wait(timeout=45)==0
    with launch() as app:
        s=run(layerCount=3,page=1,pasteTarget=None,layers=True)
        assert read()['layers'][0]['hidden']
        assert read()['layers'][0]['name']=='Highlights'
        app.stdin.close()
        assert app.wait(timeout=45)==0
    print("PASS upgrade, rail, rename, hidden layer, rubber, lasso copy/cut, hold, cross-layer/page paste, drag, delete, undo/redo, reopen")
