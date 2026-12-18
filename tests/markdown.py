"""Drive the real Folio application in an isolated vault. Pass the full launch command."""
import json,os,subprocess,sys,tempfile,time,shutil
from pathlib import Path

def point(phase,x,y):
    return f"touch {phase} {round(x*2.5)} {round(y*2.5)}\n"
def tap(x,y):
    return point("down",x,y)+point("up",x,y)
def paste(s):
    return "paste "+s.encode().hex()+"\n"

back=tap(37,40)
edit=tap(667,41)
save=tap(667,41)
first=tap(76,156)
enter="key 28 0\n"
sidebar="key 15 0\n"+tap(85,948)+tap(90,156)
with tempfile.TemporaryDirectory() as d:
    root=Path(d)
    v=root/'notes'
    p=v/'Projects'
    p.mkdir(parents=True)
    (v/'Archive/Folio').mkdir(parents=True)
    (v/'Archive/Folio/Gone.md').write_text("Deleted")
    (v/'.obsidian').mkdir()
    (v/'.obsidian/Hidden.md').write_text('private')
    (root/'Outside.md').write_text('outside')
    (v/'A symlink.md').symlink_to(root/'Outside.md')
    (v/'Root.md').write_text('root')
    (p/'A.md').write_bytes(b'- [ ] first task\r\n- [x] done\r\n')
    (p/'Link.md').write_text('[[Target#End|End section]]\n')
    (p/'Target.md').write_text('# Start\n\n'+('Full paragraphs\n\n'*61)+'## End\n\nHello world!')
    (p/'Unsafe.md').write_text('[Escape](../../Outside.md)')
    env=dict(os.environ,FOLIO_ROOT=d)
    with subprocess.Popen(sys.argv[1:],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,env=env) as proc:
        def ask(cmd,menu=None):
            proc.stdin.write(cmd+"state\n")
            proc.stdin.flush()
            raw=proc.stdout.readline()
            assert raw,proc.poll()
            r=json.loads(raw)
            assert menu is None or r['menu']==menu,r
            return r
        assert ask(sidebar+first,'vault')['vault']=='Projects'
        assert ask(first,'reader')['mdFile']=='Projects/A.md'
        ask(tap(60,115),'reader')
        assert (p/'A.md').read_bytes()==b'- [x] first task\r\n- [x] done\r\n'
        ask(tap(60,115),'reader')
        assert (p/'A.md').read_bytes()==b'- [ ] first task\r\n- [x] done\r\n'
        print("PASS folder hierarchy, hidden files and two source-preserving task toggles")
        ask(back+tap(80,209),'reader')
        r=ask(tap(75,116),'reader')
        assert r['mdFile']=='Projects/Target.md' and r['mdPage']==r['mdPages'] and r['mdPages']>=3,r
        ask(tap(65,952)+tap(104,175),'reader')
        assert ask('')['mdPage']==1
        assert ask(point('down',550,350)+point('up',185,350))['mdPage']==2
        assert ask(tap(568,37))['mdPages']>=3
        assert ask(back)['mdFile']=='Projects/Link.md'
        assert ask(back,'vault')['vault']=='Projects'
        ask(tap(50,315),'reader')
        r=ask(tap(70,115),'reader')
        assert r['mdFile']=='Projects/Unsafe.md' and r['status'],r
        assert (root/'Outside.md').read_text()=='outside'
        print("PASS WikiLink alias, heading jump, paging, Contents, font change, back stack and outside-vault refusal")
        assert ask(back+tap(35,35),'vault')['vault']==''
        assert ask(tap(178,103)+paste('Notebook')+enter,'vault')['vault']=='Notebook'
        f=v/'Notebook/Test.md'
        ask(tap(60,103)+paste('Test.md')+enter,'edit')
        ask(tap(456,552)+paste('café')+enter+paste('two')+enter+enter,'edit')
        ask(tap(130,550)+paste("Bold")+tap(130,550)+paste(' ')+tap(696,556)+paste('A')+tap(696,556),'edit')
        ask(tap(545,41),'reader')
        assert not f.exists()
        ask(back,'edit')
        ask(save,'reader')
        assert f.read_text()=='# Test\n\n- [ ] café\n- [ ] two\n**Bold** [[A]]',repr(f.read_text())
        ask(edit+tap(35,101)+paste("oops")+back+tap(176,428),'reader')
        assert f.read_text().startswith('# Test')
        ask(edit+'key 30 1\n'+paste('Hello world')+save,'reader')
        ask(edit+point("down",35,104)+point("move",60,104)+point("up",81,104)+tap(130,551)+tap(380,42)+tap(439,42)+save,'reader')
        assert f.read_text()=="**Hello** world",f.read_text()
        ask(edit+tap(697,615)+tap(155,948)+tap(48,691)+tap(155,948)+paste("!")+save,'reader')
        assert f.read_text()=="**Hello** world#!",f.read_text()
        print("PASS new nested note, smart lists, paired syntax, preview without saving, discard, UTF-8, drag select, symbols, undo/redo")
        r=ask(back+tap(330,103)+paste('target')+enter+first,'reader')
        assert r['mdFile']=='Projects/Target.md',r
        assert ask(tap(709,950),'vault')['vault']=='Projects'
        r=ask(first+edit+tap(697,615)+paste("from Scribe"),'edit')
        f=p/'A.md'
        f.write_text("from Obsidian")
        r=ask(save,'reader')
        assert f.read_text()=="from Obsidian"
        assert r['mdFile'].startswith('Recovered/') and (v/r['mdFile']).read_text().endswith("from Scribe"),r
        print("PASS search and folder jump, stale edits saved separately")
        ask(back+'key 1 0\n','vault')
        # Real PDF link, including a fragment, uses Folio's existing page import.
        shutil.copy(Path(__file__).with_name('Folio-One-Week.pdf'),p/'Plan.pdf')
        (p/'PDF.md').write_text('[Open plan](Plan.pdf#page=3)')
        r=ask(tap(330,103)+paste("PDF.md")+enter+first+tap(60,115),'')
        assert r['page']==3 and r['pages']==12,r
        print('PASS relative Markdown link to planner page 3')
        proc.stdin.close()
        assert proc.wait(timeout=40)==0
