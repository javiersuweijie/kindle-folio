"""Exercise the editor input path, saved vectors and pixels, including on ARM."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops, ImageStat


def drag(points, pressure=.6, interval=10, tool="pen"):
    events = []
    for i, (x, y) in enumerate(points):
        phase = "down" if not i else "up" if i == len(points)-1 else "move"
        events.append(f"{tool} {phase} {round(2.5*x)} {round(2.5*y)} {pressure} {1000+interval*i}\n")
    return "".join(events)


def tap(x, y):
    return drag([(x, y)] * 2, tool="touch")


def choose(y, x=210):
    return tap(268, 900) + tap(x, y)


def line(y, pressure=.6, interval=10):
    return drag([(x, y) for x in range(128, 513, 4)], pressure, interval)


def gray(file):
    return Image.open(root/file).convert("L")


def body(pic):
    return pic.crop((200, 290, 1430, 1700))


def stripe(pic, y):
    return pic.crop((460, round(y*2.5)-25, 1100, round(y*2.5)+25))


def run(commands):
    res = subprocess.run(sys.argv[1:], input=commands, text=True, capture_output=True,
                         env=dict(os.environ, FOLIO_ROOT=str(root)), timeout=240)
    assert res.returncode == 0 and not res.stderr, (res.returncode, res.stderr)
    return [json.loads(row) for row in res.stdout.splitlines()]


def book():
    return root/"books"/((root/"last-book").read_text()+".json")


def saved():
    return json.loads(book().read_text())["pages"][0]["items"]


new = "key 49 1\npaste 496e6b\nkey 28 0\n"
undo, redo = "key 44 1\n", "key 44 3\n"
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    styles = (new + choose(801, 340) + line(140) +
              choose(604) + line(200, .15) + line(260, .9) +
              choose(660) + line(320, interval=40) + line(380, interval=2) +
              choose(716) + line(500) + drag([(320, 430), (320, 550)]) +
              drag([(180, 570), (420, 650), (420, 570), (180, 650)]))
    [state] = run(styles + f"state\nshot {root}/live.png\n" + undo + redo + f"shot {root}/redo.png\n")
    assert state["items"] == 8 and state["width"] == 4, state
    items = saved()
    assert "brush" not in items[0]
    assert [item.get("brush") for item in items[1:]] == ["pencil"]*2 + ["fountain"]*2 + ["felt"]*3
    assert items[3]["points"][50][2] > items[4]["points"][50][2] * 1.8
    image = gray("live.png")
    light, dark = [ImageStat.Stat(stripe(image, y)) for y in (200, 260)]
    assert dark.mean[0] + 15 < light.mean[0]
    assert len(stripe(image, 260).getcolors()) > 70
    counts = [sum(stripe(image, y).histogram()[:100]) for y in (320, 380)]
    assert counts[0] > 1.8 * counts[1], counts
    # Uniform straight pass even at sample joints. Crossings get darker,
    # both between separate strokes and within a single continuous stroke.
    single = [image.getpixel((x, 1250)) for x in range(400, 750)]
    assert 110 < min(single) <= max(single) < 180 and max(single)-min(single) < 10
    for pixel in [(800, 1250), (750, 1525)]:
        assert 35 < image.getpixel(pixel) < min(single)-30
    [reopened] = run(f"state\nshot {root}/reopen.png\n")
    assert reopened["brush"] == "felt" and reopened["width"] == 4
    for file in ["redo.png", "reopen.png"]:
        diff = ImageChops.difference(body(image), body(gray(file)))
        assert not diff.getbbox(), (file, diff.getbbox())
    print("PASS graphite pressure and grain, fountain speed, felt joins and crossings, identical redraw and reopen")

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    margin = drag([(102, 395), (260, 395)])
    path = drag([(300, 350), (600, 350), (600, 520), (558, 520), (300, 520)])
    steps = (new + "key 12 0\nkey 12 0\n" + margin + drag([(333, 306), (670, 707)], tool="touch") +
             "state\n" + path + f"state\nshot {root}/edge.png\n" + undo + "state\n" + redo + "state\n")
    states = run(steps)
    assert [s["items"] for s in states] == [0, 2, 0, 2], states
    assert all((s["zoom"], s["dx"], s["dy"]) == (.5, 186, 248) for s in states)
    assert [item["points"] for item in saved()] == [
        [[228, 204, .6], [744, 204, .6]], [[744, 544, .6], [228, 544, .6]]]
    edge = gray("edge.png")
    assert edge.crop((1400, 745, 1550, 1500)).getextrema() == (221, 221)
    assert edge.getpixel((1394, 1111)) > 180
    assert edge.getpixel((1350, 875)) < 150
    steps = ("key 13 0\n" + drag([(415, 452), (40, 86)], tool="touch") +
             "state\n" + drag([(40, 86), (650, 765)], tool="touch") + "state\n")
    assert [(s["dx"], s["dy"]) for s in run(steps)] == [(-186, -248), (0, 0)]
    steps = ("key 12 0\n" + tap(492, 900) + tap(397, 811) + margin +
             drag([(350, 400), (700, 910)]) + "state\n")
    [shape] = run(steps)
    rect = saved()[-1]["rect"]
    assert shape["items"] == 3 and saved()[-1]["kind"] == "box"
    assert abs(rect["x"]+rect["w"]-744) < .001
    assert abs(rect["y"]+rect["h"]-992) < .001
    print("PASS read-only margins, exact-edge re-entry, single undo, bounded pan and shape clipping")

    doc = json.loads(book().read_text())
    obj = doc["pages"][0]["items"][0]
    obj["rect"].update(x=-301, w=1045)
    obj["points"][0][0] = -301
    book().write_text(json.dumps(doc))
    legacy = saved()
    run("state\n")
    assert saved() == legacy
    fit = tap(707, 36) + tap(486, 178)
    run(fit + undo + "state\n")
    assert saved() == legacy
    run(fit + "state\n")
    for item in saved():
        r = item["rect"]
        assert 0 <= r["x"] <= 744-r["w"] and 0 <= r["y"] <= 992-r["h"], r
    assert saved()[0]["points"][0][0] > 0
    print("PASS older off-page notebook remains unchanged until Fit old content to page is used")
