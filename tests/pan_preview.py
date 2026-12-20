"""Exercise the Kindle motion preview via the real editor and a host panel.

Run with python3 tests/pan_preview.py path/to/folio (built with --features kindle).
The display driver tests exercise the hardware queue separately.
"""
import json
import mmap
import os
from pathlib import Path
import subprocess
import sys
import tempfile

W, H = 1860, 2480


def point(phase, x, y, kind="touch"):
    return f"{kind} {phase} {round(x*2.5)} {round(y*2.5)} .6\n"


def tap(x, y):
    return point("down", x, y) + point("up", x, y)


def exercise(root, panel, proc, pdf, focus, pen):
    def send(seq=""):
        proc.stdin.write(seq + "state\n")
        proc.stdin.flush()
        return json.loads(proc.stdout.readline())

    def screen():
        return panel[64:]

    if pdf:
        plan = Path(__file__).with_name("Folio-One-Week.pdf").resolve()
        send(f"import {plan}\n")
    else:
        send("key 49 1\npaste 50616e\nkey 28 0\n")
    draw = point("down", 285, 420, "pen") + point("up", 420, 420, "pen")
    tools = (tap(202, 900) if pen else "") + (tap(707, 965) if focus else "")
    state = send(draw + tap(129, 965)*4 + tools)
    assert state["zoom"] == 2 and state["items"] == 1, state
    file = root / "books" / (state["bookId"] + ".json")
    saved = file.read_bytes()
    tool = "pen" if pen else "touch"
    begin = point("down", 300, 500, tool)

    def drag(x, y):
        return point("move", x, y, tool)

    # Watch the actual line move 105 px right and 150 px down before lift.
    before = screen()
    assert min(before[860*W+645:860*W+741]) < 60
    send(begin + drag(342, 560))
    frame = screen()
    assert frame != before
    assert min(frame[1010*W+750:1010*W+840]) < 60
    if not focus:
        assert frame[:185*W] == before[:185*W] and frame[2353*W:] == before[2353*W:]
        assert all(frame[j*W+140:j*W+1720] == before[j*W+140:j*W+1720] for j in range(2164, 2335))
    else:
        assert frame[2370*W+1705:2370*W+1810] == before[2370*W+1705:2370*W+1810]

    # Identical movement must leave the shared panel sequence number alone.
    sequence = panel[:4]
    send(drag(342, 560))
    assert panel[:4] == sequence
    send(drag(660, 785) + drag(20, 80) + drag(342, 560))
    assert screen() == frame and file.read_bytes() == saved
    send(point("up", 300, 500, tool))
    assert before == screen()

    # A direct lift and a reversal ending at the same point must match exactly.
    send(begin + point("up", 355, 525, tool))
    final = screen()
    send(point("down", 355, 525, tool) + drag(380, 490) + point("up", 355, 525, tool))
    assert final == screen() and file.read_bytes() == saved
    if not pen:
        # Palm rejection can transfer control to a pen without a touch-up.
        send(begin + drag(321, 529) + point("down", 338, 450, "pen") + point("up", 370, 450, "pen"))
        assert send()["items"] == 2
        assert send("key 44 1\n")["items"] == 1
    print("PASS", "PDF" if pdf else "notebook", "focus" if focus else "toolbar", tool,
          "live pan, reversal, full-detail release, no preview writes")


if __name__ == "__main__":
    for args in [(False, False, False), (True, False, True), (True, False, False), (False, True, True)]:
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "panel"
            with path.open("w+b") as f:
                f.truncate(64 + W*H)
                env = dict(os.environ, FOLIO_ROOT=td, FOLIO_PANEL=str(path))
                with mmap.mmap(f.fileno(), 0) as panel, subprocess.Popen(
                    sys.argv[1:], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
                ) as app:
                    exercise(Path(td), panel, app, *args)
                    app.stdin.close()
                    assert app.wait(timeout=10) == 0
