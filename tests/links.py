"""Generate an independent PDF with a crop box, rotation, named destination and an HTTPS link."""
from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess, json, os, sys
def fixture():
    data=bytearray(b"%PDF-1.7\n"); positions=[]
    objects=[
      "<< /Type /Catalog /Pages 2 0 R /Names << /Dests 7 0 R >> >>",
      "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
      "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 640 840] /CropBox [20 20 620 820] /Rotate 90 /Annots [5 0 R 6 0 R] >>",
      "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] >>",
      "<< /Type /Annot /Subtype /Link /Rect [100 180 200 240] /A << /S /GoTo /D (ChapterTwo) >> >>",
      "<< /Type /Annot /Subtype /Link /Rect [300 480 400 540] /A << /S /URI /URI (https://example.org/notes) >> >>",
      "<< /Kids [8 0 R] >>",
      "<< /Names [(ChapterTwo) << /D [4 0 R /Fit] >>] >>"]
    for i,s in enumerate(objects,1):
        positions.append(len(data))
        data.extend(f"{i} 0 obj\n{s}\nendobj\n".encode())
    start=len(data);data.extend(b"xref\n0 9\n0000000000 65535 f \n")
    for pos in positions:data.extend(f"{pos:010} 00000 n \n".encode())
    data.extend(f"trailer\n<< /Size 9 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF".encode())
    return data
def tap(x,y):
    return f'pen down {round(x*2.5)} {round(y*2.5)} 0.55\npen up {round(x*2.5)} {round(y*2.5)} 0.55\n'
with TemporaryDirectory() as td:
    tmp=Path(td)
    f=tmp/'Rotation and links.pdf'
    f.write_bytes(fixture())
    def run(commands):
        s=subprocess.run([sys.argv[1]],input=commands,text=True,capture_output=True,check=True,env=dict(os.environ,FOLIO_ROOT=td),timeout=30)
        assert not s.stderr,s.stderr
        return [json.loads(ln) for ln in s.stdout.splitlines()]
    # Rotated crop box has width 800 and height 600. Check true coordinates independently.
    a=run(f'import {f}\nstate\n'+tap(14+190*.895,198+130*.895)+'state\n'+tap(199,965)+tap(14+490*.895,198+330*.895)+'state\n')
    assert len(a[0]['links'])==1 and a[1]['page']==2 and a[2]['menu']=='web',a
    print("PASS rotated, cropped PDF, named destination, web link prompt")
    a=run("key 49 1\npaste 44656570206c696e6b73\nkey 28 0\nstate\n"+tap(552,899)+tap(101,203)+tap(70,103)+'state\n'+tap(470,231)+'state\n'+tap(152,217)+'state\n')
    assert a[0]['title']=='Deep links' and a[1]['menu']=='choosePage' and a[2]['items']==1 and a[3]['page']==2,a
    print("PASS pasted title, note link to PDF page two")
