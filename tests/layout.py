"""Exercise both historical vault conventions without any real notebooks."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import hashlib


def put(path,data):
    path.parent.mkdir(exist_ok=True,parents=True)
    path.write_bytes(data)


def tap(x,y):
    p=f"{round(x*2.5)} {round(y*2.5)}"
    return f"touch down {p}\ntouch up {p}\n"


with TemporaryDirectory() as td:
    root=Path(td)
    notes=root/'notes'
    env=dict(os.environ,FOLIO_ROOT=td)
    def run(cmd=""):
        p=subprocess.run([sys.argv[1]],env=env,input=cmd+"state\n",text=True,capture_output=True,timeout=20)
        assert p.returncode==0,p.stderr
        return json.loads(p.stdout.splitlines()[-1])

    for ident,sep in [('20260101-000100-bdaa',' - '),('abc-123-c',' · ')]:
        ix=f'Notebooks/Planner{sep}{ident}.md'
        img=f'Ink/HTMD_{ident}_1.svg'
        put(notes/img,ident.encode())
        put(notes/ix,('# Planner\nExtra notes\n![[%s]]\n'%img).encode())
    put(notes/'Notebooks/Personal.md',b'User content')
    put(notes/'Ink/Sketch.svg',b'Manual drawing')
    put(notes/'Archive/Old.md',b'My own archive')
    run()
    def snapshot():
        return {f.relative_to(notes):f.read_bytes() for f in notes.rglob('*') if f.is_file()}
    first=snapshot()
    run()
    assert first==snapshot()
    for name in ['Planner','Planner (2)']:
        folder=notes/'Folio'/name
        ix=folder/(name+'.md')
        assert 'Extra notes\n![](Pages/Page-001.svg)' in ix.read_text()
        assert (folder/'Pages/Page-001.svg').is_file()
    assert (notes/'Ink/Sketch.svg').read_bytes()==b'Manual drawing'
    assert (notes/'Notebooks/Personal.md').read_bytes()==b'User content'
    assert (notes/'Archive/Old.md').is_file()
    # Root folders Archive, Folio, Ink, Notebooks. Then Planner, then its index.
    choose="key 15 0\n"+tap(85,948)+tap(90,156)+tap(70,209)+tap(70,156)+tap(302,41)+tap(70,156)+tap(245,944)+tap(445,590)
    assert run(choose)['pending']==1
    archive=notes/'Archive/Folio/Planner'
    assert not (notes/'Folio/Planner').exists()
    assert (archive/'Pages/Page-001.svg').exists() and (archive/'Planner.md').exists()
    assert (notes/'Folio/Planner (2)').exists()
    run("key 15 0\n"+tap(85,948)+tap(90,262)+tap(60,103)+tap(245,944)+tap(445,590))
    assert first==snapshot()
    run(choose)
    (archive/'Planner.md').write_text("changed in Archive")
    put(archive/'Extra.txt',b'not managed')
    idx=root/'trash-v1.json'
    state=json.loads(idx.read_text())
    for rec in state['records'].values(): rec['deleted']-=31*86400000
    idx.write_text(json.dumps(state))
    run()
    assert (archive/'Extra.txt').read_bytes()==b'not managed'
    assert not (archive/'Pages/Page-001.svg').exists()
    assert next((notes/'Recovered').rglob('Planner.md')).read_text()=='changed in Archive'
    print("PASS duplicate titles, date and modern indexes, relative embeds, archive, restore, non-Folio files and edited expiry")

with TemporaryDirectory() as td:
    root=Path(td)
    notes=root/'notes'
    ident='20260820-212102-ca04'
    ix='Notebooks/Design - '+ident+'.md'
    ink='Ink/HTMD_'+ident+'_1.svg'
    key="f:"+ix
    old=root/'trash'/hashlib.sha256(key.encode()).hexdigest()/'notes'
    put(old/ix,('# Design\n![[%s]]'%ink).encode())
    put(notes/ink,b'legacy-strokes')
    rec=dict(key=key,rev='a'*32,deleted=int(time.time()*1000),title="Design")
    (root/"trash-v1.json").write_text(json.dumps(dict(records={key:rec},outbox=[])))
    env=dict(os.environ,FOLIO_ROOT=td)
    run()
    folder=notes/'Archive/Folio/Design'
    assert (folder/'Design.md').exists() and (folder/'Pages/Page-001.svg').read_bytes()==b'legacy-strokes'
    print("PASS recovery of legacy file-only Trash with remaining page")
