"""Verify visible ink, local PNG/JPEG images, preview zoom and safe generated-index editing."""
from pathlib import Path
from tempfile import TemporaryDirectory
import os,sys,subprocess,json,shutil
from PIL import Image,ImageChops

def tap(x,y):
    pos=f'{round(x*2.5)} {round(y*2.5)}'
    return f'touch down {pos}\ntouch up {pos}\n'
def paste(t):
    return f'paste {t.encode().hex()}\n'
def run(script):
    p=subprocess.run(sys.argv[1:],env=dict(os.environ,FOLIO_ROOT=str(root)),
        input=script+'state\n',text=True,capture_output=True,timeout=90)
    assert not p.returncode and not p.stderr,(p.returncode,p.stderr[:200])
    return json.loads(p.stdout.splitlines()[-1])
def shot(name):return f'shot {root}/{name}.png\n'
def picture(name):
    return Image.open(root/(name+'.png')).convert('L')
def pixels(name):
    im=picture(name)
    return sum(im.crop((405,560,1440,1880)).histogram()[:110])
def search(s):
    return 'key 15 0\n'+tap(85,948)+tap(90,156)+tap(332,104)+paste(s)+'key 28 0\n'+tap(77,156)

with TemporaryDirectory() as tmp:
    root=Path(tmp)
    run('key 49 1\n'+paste("Ink test")+'key 28 0\npen down 256 1220 0.5\npen move 990 1240 0.6\npen up 1520 1250 0.6\n')
    index=root/'notes/Folio/Ink test/Ink test.md'
    initial=index.read_bytes()
    assert b'Page-001.svg' in initial,initial
    s=search('Ink test.md')
    r=run(s+shot('ink')+tap(370,398)+shot('zoom')+tap(377,399)+shot('back')+tap(660,41)+'key 107 0\n'+paste('From the reader')+tap(660,41))
    assert r['mdFile']=='Folio/Ink test/Ink test notes.md',r
    assert index.read_bytes()==initial and (root/'notes'/r['mdFile']).read_bytes()==initial+b'From the reader'
    assert ImageChops.difference(picture('ink'),picture('back')).getbbox() is None
    assert pixels('zoom')>pixels('ink')*2>500,(pixels('zoom'),pixels('ink'))
    print("PASS generated page preview, handwriting enlargement, exact return and separate editable Markdown copy")
    for ext in ['png','jpg']:
        path=root/'notes'/('sample.'+ext)
        if ext=='png':
            shutil.copy(Path(__file__).resolve().parents[1]/'assets/bulb.png',path)
        else:
            Image.open(root/'ink.png').convert('RGB').save(path,'JPEG')
        note=root/'notes/Media.md'
        note.write_text('![[sample.'+ext+']]\n')
        r=run(search('Media.md')+shot(ext)+tap(365,349)+shot('zoom'+ext))
        assert r['menu']=='reader' and pixels(ext)>50
        assert ImageChops.difference(picture(ext),picture('zoom'+ext)).getbbox()
        assert note.read_text()=='![[sample.'+ext+']]\n'
    print("PASS embedded PNG and JPEG WikiLinks, full-screen view and no writes while reading")
