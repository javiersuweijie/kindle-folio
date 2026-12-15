"""Exercise the real Rust event loop and native-sized frames, including every planner link."""
import json, subprocess, sys,os
from pathlib import Path
from tempfile import TemporaryDirectory
binary=Path(sys.argv[1]).resolve()
doc=Path(__file__).with_name('Folio-One-Week.pdf').resolve()
def tap(x,y,which="pen"):
    return f'{which} down {round(x*2.5)} {round(y*2.5)}\n{which} up {round(x*2.5)} {round(y*2.5)}\n'
def drag(x,y):
    return f'pen down {round(x*2.5)} {round(y*2.5)}\npen move {round(x*2.5+76)} {round(y*2.5+30)}\npen up {round(x*2.5+152)} {round(y*2.5+10)}\n'
def key(k,m=0):
    return f'key {k} {m}\n'
def run(data):
    p=subprocess.run([binary],input=data,capture_output=True,text=True,check=True,timeout=120,env=env)
    assert not p.stderr,p.stderr
    return [json.loads(line) for line in p.stdout.splitlines() if line.startswith('{')]
with TemporaryDirectory() as temp:
    env={**os.environ,'FOLIO_ROOT':temp}
    root=Path(temp)
    a=run('state\n'+tap(98,728)+tap(38,37)+tap(41,102)+key(20,2)+key(18)+key(31)+key(20)+key(28)+'state\n'+drag(120,300)+'state\n'+key(44,1)+'state\n'+key(44,3)+'state\n')
    assert a[0]['title']=='The creative loop' and a[1]['title']=='Test',a
    assert [x['items'] for x in a[1:]]==[0,1,0,1],a
    assert json.loads((root/'books/loop.json').read_bytes())['pages'][0]['items'][-2]['done']
    assert next((root/'notes/Folio').rglob('*.svg')).is_file()
    pages=run(f'import {doc}\nstate\n'+(key(106)+'state\n')*11)
    assert pages[0]['pages']==12 and len(pages[0]['links'])==18
    cmds=key(105)*11; expected=[]
    for i,page in enumerate(pages):
        if i:cmds+=key(106)
        for r,dest in page["links"]:
            x,y=r['x']+r['w']/2,r['y']+r['h']/2
            cmds+=tap(x,y)+'state\n'+tap(199,965)+'state\n'
            expected.extend([dest+1,i+1])
    got=run(cmds)
    for step,e in enumerate(expected):
        assert got[step]['page']==e and got[step]['items']==0,(step,e,got[step])
    print('PASS',len(expected)//2,'planner links and back taps')
    a=run(key(105)*11+drag(205,801)+'state\n'+tap(205,801,'touch')+'state\n'+tap(199,965)+tap(129,965)+tap(372+(155-372)*1.25,496+(414-496)*1.25)+'state\n')
    assert [(s['page'],s['items']) for s in a]==[(1,1),(2,0),(3,0)],a
    print("PASS touch, zoom, drag over link, undo, redo, new notebook and save")
    id=(root/'last-book').read_text()
    subprocess.run([binary,"--worker","export",id],env=env,check=True)
    exported=next((root/'PDFs').glob("*.pdf"))
    test=run(f'import {exported}\nstate\n'+(key(106)+'state\n')*11)
    assert [[l[1] for l in p['links']] for p in test]==[[l[1] for l in p['links']] for p in pages]
    print("PASS exported PDF re-opened with identical destinations")
