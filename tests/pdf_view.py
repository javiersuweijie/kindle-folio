"""Check actual view transforms during drags as well as the last visible page."""
import os,sys,json,subprocess,tempfile
from pathlib import Path

def tap(x,y):
    xy=f"{round(2.5*x)} {round(2.5*y)}"
    return f"touch down {xy}\ntouch up {xy}\n"

def drag(tool="touch"):
    return f"{tool} down 700 1200\n{tool} move 750 950\nstate\n{tool} up 800 800\nstate\n"

pdf=Path(__file__).with_name("Folio-One-Week.pdf").resolve()
with tempfile.TemporaryDirectory() as tmp:
    command=(drag()+f"import {pdf}\n"+drag()+"key 35 0\n"+drag("pen")+
             tap(129,965)+drag()+tap(525,965)+"state\n"+
             tap(129,965)+drag()+tap(36,965)+"state\n"+
             tap(36,965)+drag()+tap(525,965)+"state\n"+
             "touch down 1270 990\ntouch move 950 990\nstate\ntouch up 610 990\nstate\n")
    run=subprocess.run(sys.argv[1:],input=command,capture_output=True,text=True,check=True,
                       env=dict(os.environ,FOLIO_ROOT=tmp),timeout=155)
    assert not run.stderr,run.stderr
    view=[(s['zoom'],s['dx'],s['dy'],s['page']) for s in map(json.loads,run.stdout.splitlines())]
    fit=(1,0,0,1)
    zoom=[(1.25,-73,-224,1),(1.25,-53,-284,1)]
    expected=[(1,20,-100,1),(1,40,-160,1)]+[fit]*4+(zoom+[fit])*2+[(.75,93,124,1)]*2+[fit,fit,(1,0,0,2)]
    assert view==expected,(view,expected)
    print("PASS canvas pan, PDF pen and finger locks, zoomed pan, reset, zoom-out recentering and swipe on release")
