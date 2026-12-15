"""Check the layout and SHA-256 integrity of a macOS ARM64 Folio bundle.
Checks ad-hoc CodeDirectory contents. Does not verify Apple developer identity or notarization.
"""
import hashlib, plistlib, struct, sys
from pathlib import Path

def sha(b):
    return hashlib.sha256(b).digest()

def check(path,extra,identifier=None):
    assert path.stat().st_mode&0o111, path
    b=path.read_bytes()
    magic,arch,_,kind,n=struct.unpack_from("<IIIII",b)
    assert (magic,arch,kind)==(0xfeedfacf,0x100000c,2)
    p=32;target=sig=None;libs=[]
    for _ in range(n):
        cmd,length=struct.unpack_from("<II",b,p)
        if cmd==29:
            limit,size=struct.unpack_from("<II",b,p+8)
            sig=b[limit:limit+size]
        if cmd==50:
            platform,target=struct.unpack_from("<II",b,p+8)
            assert platform==1 and target<=13<<16
        if cmd==12:
            lib=b[p+24:p+length].split(b"\0")[0].decode()
            assert lib.startswith(("/System/Library/Frameworks/","/usr/lib/")),lib
            libs.append(lib)
        p+=length
    assert sig and target and libs
    magic,total,n=struct.unpack_from(">III",sig)
    assert magic==0xfade0cc0 and total<=len(sig)
    slots={}
    for i in range(n):
        k,pos=struct.unpack_from(">II",sig,12+8*i)
        length=struct.unpack_from(">I",sig,pos+4)[0]
        slots[k]=sig[pos:pos+length]
    cd=slots[0]
    magic,_,_,flags,hashes,name,special,count,upto,stride,method,_,shift=struct.unpack_from(">9I4B",cd)
    assert magic==0xfade0c02 and flags&2 and stride==32 and method==2
    if identifier: assert cd[name:].split(b"\0")[0].decode()==identifier
    assert upto==limit and len(cd)==hashes+32*count and count==(limit+(1<<shift)-1)>>shift
    for k in range(count):
        start=k<<shift
        assert sha(b[start:min(start+(1<<shift),limit)])==cd[hashes+32*k:hashes+32*(k+1)],(path,k)
    for k in range(1,special+1):
        source=extra.get(k,slots.get(k))
        expected=sha(source) if source else bytes(32)
        assert expected==cd[hashes-32*k:hashes-32*k+32],(path,"special",k)
    print(f"{path.name} · arm64 · macOS {target>>16}+ · {count} pages match")
    return sha(cd)[:20]

def main(path):
    base=path/"Contents"
    info=(base/"Info.plist").read_bytes()
    cfg=plistlib.loads(info)
    assert cfg["LSMinimumSystemVersion"]=="13.0"
    seal=(base/"_CodeSignature"/"CodeResources").read_bytes()
    files=plistlib.loads(seal)["files2"]
    check(base/"MacOS"/cfg["CFBundleExecutable"],{1:info,3:seal},cfg["CFBundleIdentifier"])
    cdhash=check(base/"MacOS"/"folio-engine",{})
    assert files["MacOS/folio-engine"]["cdhash"]==cdhash
    for item,record in files.items():
        if "hash2" in record: assert sha((base/item).read_bytes())==record["hash2"],item
    assert all(str(p.relative_to(base)) in files for p in (base/"Resources").glob("*") if p.is_file())
    print("Bundle manifest, sealed resources and engine reference match.")
if __name__=="__main__":
    main(Path(sys.argv[1]))
