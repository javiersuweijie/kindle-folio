"""Drive Folio against a private loopback vision fixture. No model or user data."""
from pathlib import Path
import base64,io,json,os,subprocess,sys,tempfile,time,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from PIL import Image,ImageChops

arrived=threading.Event()
release=threading.Event()
completed=threading.Event()
requests=[]
answer="Two lines, verbatim.\n第二行"
finish="stop"
class Fixture(BaseHTTPRequestHandler):
    def log_message(self,*args):pass
    def do_POST(self):
        body=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert self.headers.get("Authorization")=="Bearer mock-only" and body['model']=="handwriting"
        prompt,attachment=body['messages'][1]['content']
        assert 'exactly' in prompt['text'] and 'original language' in prompt['text']
        assert "Secret" not in json.dumps(body)
        data=attachment["image_url"]["url"]
        assert data.startswith("data:image/png;base64,")
        im=Image.open(io.BytesIO(base64.b64decode(data.split(",",1)[1]))).convert('L')
        requests.append(im)
        arrived.set()
        assert release.wait(150)
        reply=json.dumps({"choices":[{"message":{"content":answer},"finish_reason":finish}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type","application/json")
        self.send_header("Content-Length",str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)
        completed.set()

def pen(phase,x,y,pressure=.55,tool="pen"):
    return f"{tool} {phase} {round(x*2.5)} {round(y*2.5)} {pressure}\n"
def tap(x,y):
    return pen("down",x,y)+pen("up",x,y)
def box(x,y,w,h):
    return pen("down",x,y)+pen("move",x+w,y)+pen("move",x+w,y+h)+pen("move",x,y+h)+pen("up",x,y)
def popup(state,dx):
    b=state["lassoPanel"]
    assert b,state
    return tap(b["x"]+187+dx,b["y"]+28)
def paste(s):return f"paste {s.encode().hex()}\n"
def shot(name):return f"shot {root}/{name}.png\n"
def image(name):return Image.open(root/(name+".png")).convert('L')
def items():
    return json.loads((root/"books"/((root/"last-book").read_text()+".json")).read_text())['pages'][0]['items']
def ask(script=""):
    app.stdin.write(script+"state\n")
    app.stdin.flush()
    line=app.stdout.readline()
    assert line,app.poll()
    return json.loads(line)
def wait_for(menu):
    deadline=time.monotonic()+140
    while time.monotonic()<deadline:
        state=ask()
        if state["menu"]==menu:return state
        assert state["menu"]=="inkWait",state
        time.sleep(.05)
    raise AssertionError(state)

with tempfile.TemporaryDirectory() as d, ThreadingHTTPServer(("127.0.0.1",0),Fixture) as server:
    root=Path(d)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    cfg={"vision":{"enabled":True,"api_key":"mock-only","model":"handwriting",
                   "endpoint":f"http://127.0.0.1:{server.server_port}/vision"}}
    (root/"folio.json").write_text(json.dumps(cfg))
    env=dict(os.environ,FOLIO_ROOT=d)
    with subprocess.Popen(sys.argv[1:],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as app:
        new="key 49 1\n"+paste("Secret")+"key 28 0\n"
        # The crossing stroke has no sampled point inside the polygon.
        cross=pen("down",80,300,.2)+pen("up",520,300,.8)
        # A dot inside the bounding box but outside the L-shaped selection.
        other=tap(330,380)
        upright=pen("down",182,208)+pen("up",182,404)
        loop=pen("down",140,180)+pen("move",420,180)+pen("move",420,338)+pen("move",230,338)+pen("move",230,438)+pen("up",140,438)
        state=ask(new+cross+other+upright+tap(147,900)+loop)
        assert state["items"]==3 and state["lasso"],state
        original=items()
        assert 282<state["lasso"]["w"]<286 and 197<state["lasso"]["h"]<202
        undo="key 44 1\n";redo="key 44 3\n"
        move=pen("down",184,296)+pen("move",215,360)+pen("up",284,446)
        moved=ask(move)
        assert moved["items"]==5 and moved['lasso'],moved
        pieces=items()
        assert pieces[0]["points"][0]==original[0]["points"][0] and pieces[1]["points"][-1]==original[0]["points"][-1]
        assert abs(pieces[0]["points"][-1][0]-140)<.01
        assert abs(pieces[0]["points"][-1][2]-(.2+.6*60/440))<.001
        assert pieces[3]==original[1] and pieces[2]["points"][0][:2]==[240,450],pieces
        assert ask(popup(moved,204))['items']==3
        assert ask(undo)['items']==5 and items()==pieces
        assert ask(undo)['items']==3 and items()==original
        assert ask(redo)['items']==5 and items()==pieces
        assert ask(undo)['items']==3 and items()==original
        print("PASS concave loop, partial cuts, pressure interpolation, drag, delete, exact undo and redo")
        state=ask(loop)
        waiting=ask(popup(state,56)+shot("spin1"))
        assert waiting["menu"]=="inkWait" and arrived.wait(120),waiting
        time.sleep(.43)
        ask()
        ask(shot("spin2"))
        diff=ImageChops.difference(image("spin1"),image("spin2")).getbbox()
        assert diff and diff[0]>=844 and diff[1]>=957 and diff[2]<=1016 and diff[3]<=1129,diff
        crop=requests[-1]
        assert 1450<crop.width<1550 and 1000<crop.height<1120,crop.size
        assert crop.crop((950,890,1110,1010)).getextrema()==(255,255)
        assert crop.crop((110,100,310,1000)).getextrema()[0]<80
        assert crop.crop((450,487,1070,583)).getextrema()[0]<80
        assert items()==original
        release.set()
        wait_for("inkReview")
        assert ask(tap(19,300)+tap(519,36))["menu"]=="inkReview" and items()==original
        assert ask(tap(372,800))["menu"]=="edit"
        # Insert at a tapped caret, then drag across the inserted text
        # and delete it. The original UTF-8 transcript must be intact.
        edit = tap(35,114)+paste("Hello")+pen("down",35,114)+pen("move",81,115)+pen("up",81,115)
        assert ask(edit+tap(503,950)+tap(658,144)+paste("。")+tap(665,40))["menu"]=="inkReview"
        assert ask(tap(550,800))["items"]==4
        changed=items()
        assert changed[-1]["kind"]=="text" and changed[-1]["text"]==answer+"。",changed
        assert changed[2]==original[1] and not (root/"notes/Drafts").exists()
        assert ask(undo)["items"]==3 and items()==original
        assert ask(redo)["items"]==4 and items()==changed
        print("PASS isolated PNG, spinner-only update, locked modal, correction, replacement with editable UTF-8 text, undo and redo")
        if len(sys.argv)==2:
            state=ask(undo+tap(147,900)+loop)
            finish="length"
            ask(popup(state,55))
            r=wait_for("")
            assert "Incomplete" in r["status"] and items()==original,r
            finish="stop";answer=" "
            ask(popup(r,55))
            r=wait_for("")
            assert "No text" in r["status"] and items()==original,r
            answer="\n".join(str(i) for i in range(20))
            ask(popup(r,55));wait_for("inkReview")
            assert ask(tap(467,710)+tap(277,710)+tap(143,800))["menu"]=="" and items()==original
            arrived.clear();release.clear();completed.clear()
            ask(popup(r,55))
            assert arrived.wait(10)
            r=ask(tap(375,577)+"key 49 1\n"+paste("Different")+"key 28 0\n")
            release.set()
            assert completed.wait(10)
            time.sleep(.2)
            r=ask()
            assert r["title"]=="Different" and r["items"]==0 and r["menu"]=="" and not r["lasso"],r
            print("PASS empty and truncated replies, paged draft, cancel review and ignore late reply after book switch")
            # Draw over printed planner content. The uploaded PNG must
            # contain the two dots, with nothing from the PDF between them.
            plan=Path(__file__).with_name("Folio-One-Week.pdf").resolve()
            state=ask(f"import {plan}\nkey 25 0\n"+tap(118,130)+tap(510,384)+"key 34 0\n"+box(95,99,450,320))
            assert state["lasso"] and state["items"]==2,state
            cfg["vision"]["enabled"]=False
            (root/"folio.json").write_text(json.dumps(cfg))
            before=len(requests)
            failed=ask(popup(state,48))
            assert "Enable vision" in failed["status"] and len(requests)==before,failed
            cfg["vision"]["enabled"]=True
            (root/"folio.json").write_text(json.dumps(cfg))
            answer="Two dots"
            ask(popup(state,48));wait_for("inkReview")
            uploaded=requests[-1]
            assert uploaded.getextrema()[0]<50 and uploaded.crop((80,80,uploaded.width-80,uploaded.height-80)).getextrema()==(255,255)
            assert ask(tap(527,795))["items"]==1 and items()[0]["text"]=="Two dots"
            assert ask(undo)["items"]==2
            assert ask("key 106 0\n")["page"]==2
            print("PASS disabled vision sends nothing, PDF background excluded, undo and page navigation")
            # A freehand loop may enclose an ellipse without the empty corners
            # of its box. Test drag by finger in a zoomed canvas.
            import math
            oval=tap(500,900)+tap(459,811)+pen("down",228,296)+pen("move",350,390)+pen("up",428,496)
            ring=[(328+113*math.cos(i*math.pi/12),396+113*math.sin(i*math.pi/12)) for i in range(25)]
            gesture="".join(pen("down" if i==0 else "up" if i==24 else "move",x,y) for i,(x,y) in enumerate(ring))
            state=ask(new+oval+"key 34 0\n"+gesture)
            assert state["lasso"] and state["items"]==1,state
            assert ask("key 14 0\n")["items"]==0
            state=ask(undo+"key 13 0\n"+box(170,222,300,300))
            assert state["lasso"] and state["zoom"]==1.25,state
            state=ask(pen("down",300,370,tool="touch")+pen("move",320,380,tool="touch")+pen("up",400,420,tool="touch"))
            assert items()[0]["rect"]==dict(x=308,y=336,w=200,h=200) and state["lasso"],state
            assert ask("key 1 0\n")["lasso"] is None
            print("PASS freehand oval outline, whole shape deletion, zoomed finger drag, deselect")
        app.stdin.close()
        assert app.wait(timeout=90)==0
    server.shutdown()
    if len(sys.argv)>2:
        out=subprocess.run(sys.argv[1:],env=env,text=True,input="state\n",capture_output=True,timeout=100,check=True)
        assert json.loads(out.stdout)["items"]==4 and items()==changed
        print("PASS replaced text survived ARM restart")
