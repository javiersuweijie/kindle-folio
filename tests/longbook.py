"""Reproducible workload for writing on a multi-page notebook (host CPU only)."""
from pathlib import Path
import json,os,statistics,subprocess,sys,tempfile,time

def test(binary):
    with tempfile.TemporaryDirectory() as d:
        book=Path(d)/"books/abba-1-2.json"
        book.parent.mkdir()
        line=lambda y: {"kind":"pen","size":2.4,"gray":20,"rect":{"x":112,"y":y,"w":254,"h":2},
                        "points":[[112+i*2,y+i%3,.6] for i in range(128)]}
        page={"items":[line(125+i*5) for i in range(100)]}
        book.write_text(json.dumps({"id":book.stem,"title":"Long notebook","folder":"Test","paper":"dots","pages":[page]*10}))
        env=dict(os.environ,FOLIO_ROOT=d)
        with subprocess.Popen([binary],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,env=env) as p:
            def time_ms(s,n):
                t=time.perf_counter()
                p.stdin.write(s+"state\n")
                p.stdin.flush()
                state=json.loads(p.stdout.readline())
                assert state["items"]==n
                return round((time.perf_counter()-t)*1000,2)
            time_ms("",100)
            samples=[]
            for n in range(1,26):
                y=1610+n*10
                samples.append(time_ms(f"pen down 280 {y} 0.5\npen move 290 {y} 0.5\npen up 320 {y} 0.5\n",100+n))
            start=time.perf_counter()
            p.stdin.close()
            assert p.wait(timeout=55)==0
            print("128,000 point book, 25 strokes, median ms",statistics.median(samples),"max",max(samples),
                  "exit + mirror ms",round((time.perf_counter()-start)*1000,2))
            assert len(json.loads(book.read_text())["pages"][0]["items"])==125
if __name__=="__main__": test(sys.argv[1])
