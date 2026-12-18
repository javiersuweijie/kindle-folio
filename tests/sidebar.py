"""Exercise the Scribe-sized sidebar, hit targets and ordering in the real editor."""
import json, os, subprocess, sys, tempfile
from pathlib import Path


def tap(x, y):
    point = f"{round(x * 2.5)} {round(y * 2.5)}"
    return f"touch down {point}\ntouch up {point}\n"


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    books = root / "books"
    books.mkdir()
    for i in range(14):
        book = dict(id=f"test-{i}", title=f"Note {i}", folder="Tests",
                    updated=i, star=i in [1, 4], pages=[{"items": []}])
        (books / f"test-{i}.json").write_text(json.dumps(book))
    sidebar = tap(38, 37)
    settings = sidebar + tap(85, 948)
    with subprocess.Popen(sys.argv[1:], env=dict(os.environ, FOLIO_ROOT=tmp),
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as proc:
        def check(steps, menu="", title=None):
            proc.stdin.write(steps + "state\n")
            proc.stdin.flush()
            state = json.loads(proc.stdout.readline())
            assert state["menu"] == menu, state
            if title is not None:
                assert state["title"] == title, state
            return state
        close = "key 1 0\n"
        for row, i in enumerate([4, 1, 13, 12, 11, 10, 9, 8, 7, 6, 5, 3, 2, 0]):
            page = tap(371, 858) if row >= 9 else ""
            check(sidebar + page + tap(88, 382 + 53 * (row % 9)), title=f"Note {i}")
        check(sidebar + tap(371, 858) + tap(50, 858) + tap(100, 382), title="Note 4")
        check(sidebar + tap(371, 858) + tap(85, 948), "settings")
        check(tap(28, 37), "library")
        check(tap(90, 103), "edit")
        check(close + sidebar + tap(90, 209), "edit")
        check(close + sidebar + tap(90, 262), "stars")
        check(tap(80, 156), title="Note 1")
        check(sidebar + tap(90, 315), "tasks")
        for i, menu in enumerate(["files", "vault", "services", "trash"]):
            check(close + settings + tap(90, 103 + i * 53), menu)
        check(close + tap(646, 37), "connection")
        check(close, "services")
        check(close + tap(707, 37) + tap(545, 602), "ask")
        today = check(close + sidebar + tap(90, 156))
        assert check(sidebar + tap(90, 156))["bookId"] == today["bookId"]
        assert json.loads((books / (today["bookId"] + ".json")).read_text())["folder"] == "Journal"
        proc.stdin.close()
        assert proc.wait(timeout=10) == 0
print("PASS starred ordering, fixed controls, paging, Settings, sync, Ask Folio and Today")
