import hashlib,io,tarfile,base64,sys
from pathlib import Path
here=Path(__file__).resolve().parent
binary=Path(sys.argv[1]).read_bytes()
assert binary[:5]==b"\x7fELF\x01" and binary[18:20]==b"(\0"
assert b"folio-kindle-runtime/1" in binary, "Missing Kindle runtime protocol"
buf=io.BytesIO()
with tarfile.open(fileobj=buf,mode="w",format=tarfile.USTAR_FORMAT) as tar:
    for name,content in (("folio",binary),("session.sh",(here/"session.sh").read_bytes())):
        info=tarfile.TarInfo(name)
        info.mode=0o755
        info.size=len(content)
        tar.addfile(info,io.BytesIO(content))
icon="data:image/png;base64,"+base64.b64encode((here/"icon.png").read_bytes()).decode()
payload=buf.getvalue()
header=(here/"launcher.sh").read_text().replace("@ICON@",icon).replace("@VERSION@",hashlib.sha256(payload).hexdigest())
path=Path(sys.argv[2])
path.parent.mkdir(parents=True,exist_ok=True)
path.write_bytes(header.encode()+payload)
path.chmod(0o755)
