"""AppKit bridge contract. Drive the live grayscale buffer over the same pipe as mac/Folio.m."""
from pathlib import Path
from tempfile import TemporaryDirectory
import mmap, struct, sys, os, subprocess, time
with TemporaryDirectory() as td:
    folder=Path(td)
    panel=folder/"panel"
    with panel.open("w+b") as f:
        f.truncate(64+1860*2480)
        with mmap.mmap(f.fileno(),0) as pixels:
            env=dict(os.environ,FOLIO_PANEL=str(panel),FOLIO_ROOT=td)
            with subprocess.Popen([sys.argv[1]],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as proc:
                def wait(seq):
                    for _ in range(400):
                        n,w,h=struct.unpack_from("=Iii",pixels)
                        if n>seq and n%2==0:
                            assert (w,h)==(1860,2480)
                            return n
                        time.sleep(.01)
                    raise TimeoutError("display did not change")
                def send(s):
                    proc.stdin.write(s+"\n")
                    proc.stdin.flush()
                n=wait(0)
                # Sample the filled upper-left area of the active tool.
                def active(cx):
                    x=round((cx-14)*2.5)
                    return pixels[64+2199*1860+x]<100
                assert active(268) and not active(147)
                send("key 34 0")
                n=wait(n)
                assert active(147) and not active(268)
                send("key 25 0")
                n=wait(n)
                assert active(268) and not active(147)
                send("pen down 290 1342 0.58\npen move 499 1355 0.58")
                n=wait(n)
                assert pixels[64+1349*1860+397]<90
                send("pen up 499 1355 0.58\npen leave")
                n=wait(n)
                send("import "+str(Path(__file__).with_name("Folio-One-Week.pdf").resolve()))
                n=wait(n)
                send("pen down 518 2010 0.58\npen up 518 2010 0.58\npen leave")
                n=wait(n)
                send("key 15 0")
                n=wait(n)
                send("pen down 150 1088 0.5")
                wait(n)
                send("state")
                assert '"selected":1' in proc.stdout.readline()
                send("pen up 150 1088 0.5\nstate\nquit")
                out=proc.communicate(timeout=10)
                assert '"selected":1' in out[0],out
                assert '"page":2' in out[0] and proc.returncode==0,out
                print("PASS live desktop frame exchange, incremental pen preview, import, page jump, live long press and close")
