"""Check a packaged update and downgrade against disposable 0.5.0 data under QEMU."""
from pathlib import Path
import tempfile, os, subprocess, sys, hashlib, json, zipfile

old, new, qemu = sys.argv[1:]
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    lib=root/"folio"
    env=dict(os.environ,FOLIO_ROOT=str(lib))
    editor=lib/"native-v2/folio"
    def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
    def install(version):
        launcher=root/"Folio 2.sh"
        path=Path(version)
        if path.suffix=='.zip':
            launcher.write_bytes(zipfile.ZipFile(path).read("documents/Folio 2.sh"))
        else:launcher.write_bytes(path.read_bytes())
        subprocess.run(["sh",launcher,"--unpack-only"],env=env,check=True)
        return digest(editor)
    def run(script):
        result=subprocess.run([qemu,'-cpu','cortex-a7',editor],input=script+'state\n',text=True,
                        capture_output=True,check=True,env=env,timeout=100)
        return json.loads(result.stdout.splitlines()[-1])
    def data():
        return {str(p.relative_to(lib)):digest(p) for p in lib.rglob('*')
                if p.is_file() and 'native-v2' not in p.parts}
    v0=install(old)
    (lib/'folio.json').write_text(json.dumps(dict(sync_pdfs=True,webdav={'enabled':False},custom='preserve')))
    (lib/'notes/Personal.md').write_text('Local Obsidian content')
    (lib/'ui-suspension-off').touch()
    planner=Path(__file__).with_name("Folio-One-Week.pdf").resolve()
    book=run(f"import {planner}\npen down 435 918 0.5\npen move 720 918 0.6\npen up 880 918 0.8\n")
    assert book['items']==1 and book['pages']==12
    assert (lib/'notes/Folio/Folio-One-Week/Original.pdf').read_bytes()==planner.read_bytes()
    initial=data()
    v1=install(new)
    assert v0!=v1 and data()==initial
    after=run('')
    for key in ('title','items','pages','links'):assert after[key]==book[key]
    assert all(data()[k]==v for k,v in initial.items() if k.startswith(('books/','notes/','documents/','folio.json','folio-layout.json')))
    current=data()
    assert install(old)==v0 and current==data()
    assert run('')['items']==1
    print('PASS previous installation, marked PDF, settings and vault retained on upgrade, old launcher restored and reopened notebook')
