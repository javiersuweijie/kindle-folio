"""A/B replay, including the CPU renderer. Excludes evdev, FBInk and all E Ink latency."""
import json,os,statistics,subprocess,sys,tempfile,time
from pathlib import Path

def tap(x,y):
    xy=f"{round(x*2.5)} {round(y*2.5)}"
    return f"touch down {xy}\ntouch up {xy}\n"

def replay(binary, emulator=None):
    with tempfile.TemporaryDirectory() as td:
        cmd=([emulator,"-cpu","cortex-a7"] if emulator else []) + [binary]
        with subprocess.Popen(cmd, env=dict(os.environ,FOLIO_ROOT=td), stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True) as p:
            def time_ms(events):
                start=time.perf_counter_ns()
                p.stdin.write(events+"state\n")
                p.stdin.flush()
                info=json.loads(p.stdout.readline())
                return (time.perf_counter_ns()-start)/1e6,info
            time_ms("")
            assert time_ms("key 49 1\n")[1]["menu"]=="edit"
            keys=[time_ms(tap(48+72*i,756))[0] for i in range(10)]
            print("Typing ms", [round(v,2) for v in keys],"median",round(statistics.median(keys),2),flush=True)
            assert time_ms("key 28 0\n")[1]["title"]=="qwertyuiop"
            def stroke(y):
                return f"pen down 210 {y} 0.5\n"+"".join(f"pen move {210+i*5} {y+i%9} 0.5\n" for i in range(1,121))+f"pen up 810 {y+3} 0.5\n"
            first=time_ms(stroke(720))[0]
            more=[time_ms(stroke(750+30*i))[0] for i in range(8)]
            print("Stroke ms first",round(first,2),"next 8 median",round(statistics.median(more),2),flush=True)
            p.stdin.close()
            assert p.wait(timeout=90)==0
            root=Path(td)
            book=json.loads((root/"books"/((root/"last-book").read_text()+".json")).read_text())
            items=book["pages"][0]["items"]
            assert len(items)==9 and all(len(i["points"])==121 for i in items)
if __name__=="__main__": replay(*sys.argv[1:])
