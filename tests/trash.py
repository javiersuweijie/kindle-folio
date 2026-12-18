"""Exercise the real editor with an isolated data root, including press duration and restarts."""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path

def event(phase, x, y, tool="touch"):
    return f"{tool} {phase} {round(x*2.5)} {round(y*2.5)} 0.6\n"

def tap(x,y):
    return event("down",x,y)+event("up",x,y)

library="key 15 0\n"
select=tap(303,41)
all_rows=tap(58,945)
confirm=tap(245,944)
accept=tap(445,590)
trash=library+tap(85,948)+tap(90,262)
state="state\n"
with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    books=root/"books"
    notes=root/"notes"
    idx=root/"trash-v1.json"
    env=dict(os.environ,FOLIO_ROOT=d)
    def run(script=""):
        p=subprocess.run([sys.argv[1]],input=script+state,text=True,env=env,check=True,capture_output=True,timeout=25)
        return json.loads(p.stdout.splitlines()[-1])
    def hold(tool,moved):
        with subprocess.Popen([sys.argv[1]],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as p:
            def ask(data):
                p.stdin.write(data+state)
                p.stdin.flush()
                return json.loads(p.stdout.readline())
            assert ask(library+event("down",93,382,tool))["menu"]=="library"
            if moved:
                ask(event("move",93,598,tool))
            time.sleep(.64)
            r=ask(event("up",93,598 if moved else 382,tool))
            assert r["selected"]==(0 if moved else 1),r
            if tool=="touch" and not moved:
                assert ask(tap(47,435)+confirm)["confirm"]
                r=ask(tap(219,591))
                assert not r["confirm"] and r["selected"]==2 and not idx.exists(),r
                assert ask(confirm+accept)["pending"]==2
            p.stdin.close()
            assert p.wait(timeout=10)==0
    assert run(tap(707,37)+tap(638,112))["confirm"]
    hold("touch",True)
    hold("pen",False)
    hold("touch",False)
    assert len(list(books.glob("*.json")))==2
    assert len(list((root/"trash").rglob("book.json")))==2
    assert run(trash+select+all_rows+confirm+accept)["pending"]==4
    assert len(list(books.glob("*.json")))==4
    for title in ("First","Second"):
        run("key 49 1\npaste "+title.encode().hex()+"\nkey 28 0\n"+
            event("down",90,215,"pen")+event("move",120,235,"pen")+event("up",155,250,"pen"))
    original={path:path.read_bytes() for path in [*books.glob("*.json"),*notes.rglob("*.md"),*notes.rglob("*.svg")]}
    assert len(original)==10,list(original)
    assert run(library+select+all_rows+confirm+accept)["pending"]==10
    assert not any(p.exists() for p in original)
    assert run()["title"]=="Untitled"
    assert not list(books.glob("*.json"))
    # Repeat an interrupted local move on the next startup.
    first=next((notes/"Archive/Folio").rglob("*.svg"))
    active=notes/"Folio"/first.relative_to(notes/"Archive/Folio")
    active.parent.mkdir(parents=True,exist_ok=True)
    first.rename(active)
    run()
    assert first.exists()
    data=json.loads(idx.read_text())
    for record in data["records"].values():
        record["deleted"]-=29*86400000
    idx.write_text(json.dumps(data))
    assert run(trash+select+all_rows+confirm+accept)["pending"]==16
    assert all(p.read_bytes()==b for p,b in original.items())
    run(library+select+all_rows+confirm+accept)
    data=json.loads(idx.read_text())
    for record in data["records"].values():
        record["deleted"]-=30*86400000
    idx.write_text(json.dumps(data))
    assert run()["title"]=="Untitled"
    assert not any(p.is_file() for p in (root/"trash").rglob("*"))
    assert not any(p.is_file() for p in (notes/"Archive/Folio").rglob("*"))
    assert all(record["expired"] for record in json.loads(idx.read_text())["records"].values())
    # Recreating an expired name outside Folio must preserve the new content.
    name=next(p for p in original if p.suffix==".md")
    name.parent.mkdir(parents=True,exist_ok=True)
    name.write_text("new content")
    run()
    assert next((notes/"Recovered").rglob(name.name)).read_text()=="new content"
    print("PASS hold, movement cancellation, multi-select, cancel, bulk recovery, last notebook, crash replay and 30-day cutoff")
