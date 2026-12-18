"""Replay pen gestures on the actual UTF-8 editor and compare E Ink frames."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops


def point(phase, x, y, tool="pen"):
    return f"{tool} {phase} {round(x*2.5)} {round(y*2.5)} .55\n"


def tap(x, y, tool="pen"):
    return point("down", x, y, tool) + point("up", x, y, tool)


def drag(x, y, u, v, during=""):
    return point("down", x, y) + point("move", u, v) + during + point("up", u, v)


def paste(text):
    return f"paste {text.encode().hex()}\n"


def run(script):
    p = subprocess.run(sys.argv[1:], input=script+"state\n", capture_output=True,
                       text=True, env=dict(os.environ, FOLIO_ROOT=str(root)), timeout=240)
    assert p.returncode == 0 and not p.stderr, (p.returncode, p.stderr)
    return list(map(json.loads, p.stdout.splitlines()))


def items():
    path = root/"books"/((root/"last-book").read_text()+".json")
    return json.loads(path.read_text())["pages"][0]["items"]


def shot(name):
    return f"shot {root}/{name}.png\n"


def image(name):
    return Image.open(root/(name+".png")).convert("L")


tool = tap(442, 900)
done = tap(664, 38)
delete = tap(503, 949)
new = "key 49 1\n"+paste("Project notes")+"key 28 0\n"
undo, redo = "key 44 1\n", "key 44 3\n"

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    # Three physical pixels of drift used to suppress Add text. Include
    # drift followed by a return to the down coordinate, as on pen lift.
    jitter = "pen down 300 540\npen move 303 540\npen up 300 540\n"
    script = (new + tool + jitter + "state\n" + paste("Hello world") + done +
              tool + tap(175, 405, "touch") + "state\n" + paste("Finger") + done +
              tool + drag(445, 684, 185, 535) + "state\n" + paste("First\nSecond") + done)
    states = run(script)
    assert [s["menu"] for s in states] == ["edit", "edit", "edit", ""], states
    assert [o["text"] for o in items()] == ["Hello world", "Finger", "First\nSecond"]
    box = items()[2]["rect"]
    assert box["w"] == 260 and abs(box["x"]-185) < .25 and abs(box["y"]-535) < .25
    # Directly opening an existing box should put the caret on the tapped line.
    state = run(tool + tap(186, 573) + paste("New ") + done + undo + redo)[0]
    assert state["items"] == 3 and items()[2]["text"] == "First\nNew Second", items()
    assert run(tool + tap(123, 224) + tap(81, 115) + paste(" dear") + done)[0]["items"] == 3
    assert items()[0]["text"] == "Hello dear world", items()[0]
    print("PASS pen jitter, finger tap, reverse drag, direct text editing, undo and restart")

    # Rename via the title, then select in reverse. Test both a keyboard
    # replacement and a deletion without touching the adjacent words.
    title = tap(172, 37)
    r = run(title + tap(525, 38) + paste("Hello world") + done +
            title + drag(81, 113, 35, 113) + paste("Goodbye") + done)
    assert r[-1]["title"] == "Goodbye world", r
    r = run(title + tap(35, 113) + "key 106 2\nkey 111 0\n" + done)
    assert r[-1]["title"] == "oodbye world", r
    r = run(title + "key 30 1\n" + tap(48, 756) + done)
    assert r[-1]["title"] == "q", r
    print("PASS title selection, typing, Select all, Shift+Right and forward Delete")

    text = "甲乙丙\n中文内容\n最后一行"
    script = (tool + tap(95, 310) + paste(text) + tap(54, 113) + shot("plain") +
              drag(54, 113, 73, 144, shot("moving")) + shot("selected") +
              delete + shot("cut") + done)
    assert run(script)[-1]["items"] == 4
    assert items()[-1]["text"] == "甲内容\n最后一行", items()[-1]
    assert not ImageChops.difference(image("moving"), image("selected")).getbbox()
    diff = ImageChops.difference(image("plain"), image("moving")).getbbox()
    assert diff and diff[1] >= 250 and diff[3] <= 400, diff
    # White letters on solid black remain visible in the 1-bit preview.
    assert image("selected").getpixel((146, 258)) < 75
    assert image("cut").getpixel((146, 258)) > 225
    print("PASS live high-contrast drag selection, multi-line Chinese deletion and partial refresh")

    # A wrapped line is not a saved newline. 35 CJK characters fit one row.
    wrapped = "字"*35 + "甲乙丙"
    run(tool + tap(130, 770) + paste(wrapped) + drag(54, 144, 681, 113) + delete + done)
    assert items()[-1]["text"] == "字"*34+"乙丙", items()[-1]
    pages = "\n".join(f"row {i}" for i in range(24))
    run(tool + tap(55, 155) + paste(pages) + tap(35, 115) + paste("X") + done)
    assert items()[-1]["text"] == pages.replace("row 8", "Xrow 8"), items()[-1]
    print("PASS soft wraps and selection on a scrolled text field")

    states = run("key 12 0\n" + tool + tap(45, 320) + tap(48, 410, "touch") +
                 "state\n" + drag(610, 760, 730, 900) + paste("Bounded") + done)
    assert states[0]["menu"] == "" and states[-1]["items"] == 7, states
    edge = items()[-1]["rect"]
    assert edge["x"]+edge["w"] <= 744.01 and edge["y"]+edge["h"] <= 992.01
    pdf = Path(__file__).with_name("Folio-One-Week.pdf").resolve()
    r = run(f"import {pdf}\n" + tool + jitter + paste("Review") + done)
    assert r[-1]["items"] == 1 and items()[0]["text"] == "Review"
    print("PASS zoomed margins, page clipping and PDF text annotation")

with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    # Password hit testing must use bullet advances even for wide Unicode.
    connection = "key 15 0\n" + tap(85, 948) + tap(90, 209) + tap(120, 103) + tap(140, 510)
    script = (connection + paste("甲乙丙甲乙丙") + drag(35, 115, 68, 115) + shot("wide") +
              tap(525, 38) + paste("iiiiii") + drag(35, 115, 68, 115) + shot("narrow"))
    assert run(script)[0]["menu"] == "edit"
    assert not ImageChops.difference(image("wide"), image("narrow")).getbbox()
    assert image("wide").getpixel((105, 257)) < 75
    print("PASS masked field keeps identical selection geometry for different glyph widths")
