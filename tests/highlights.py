"""Verify SVG highlights using a private Folio directory and synthetic strokes."""
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import xml.etree.ElementTree as ET


def test(root, exe):
    books, notes = root / "books", root / "notes"
    books.mkdir()
    notes.mkdir()

    def run(*args, ok=True):
        result = subprocess.run(
            [*exe, "--worker", *args], env=dict(os.environ, FOLIO_ROOT=str(root)),
            capture_output=True, timeout=45,
        )
        assert (result.returncode == 0) == ok, result.stderr
        return (root / "worker-v2.txt").read_text()

    def load_ink(rel):
        uid = run("import", rel).strip()
        return json.loads((books / (uid + ".json")).read_text())["pages"][0]["items"]

    key = "Ink/HTMD_a5b-1-2_1.svg"
    local = "Folio/Highlight/Pages/Page-001.svg"
    preview = notes / local
    state = root / "folio-v2-mirror.json"
    pen = dict(kind="pen", gray=20, size=2.4, points=[[60, 80, 0.25], [60, 160, 0.75]])
    marker = dict(kind="marker", gray=193, size=17, points=[[50, 120, 0.5], [90, 120, 1]])
    book = dict(id="a5b-1-2", title="Highlight", folder="Notes",
                pages=[dict(items=[pen, marker, marker]), dict(items=[pen])])
    (books / "a5b-1-2.json").write_text(json.dumps(book))
    assert "2 pages updated" in run("mirror")
    fixed = preview.read_bytes()
    doc = ET.fromstring(fixed)
    washes = doc.findall("{*}g")
    assert len(washes) == 1 and len(washes[0].findall("{*}path")) == 2
    assert math.isclose(float(washes[0].get("opacity")), 62 / 255)
    assert [p.get("stroke") for p in doc.findall(".//{*}path")] == ["#000000"] * 2 + ["#141414"]
    data = json.loads(doc.find('.//*[@class="hwm-strokes"]').text)
    assert all(s["kind"] == "marker" and math.isclose(s["opacity"], 62 / 255) for s in data[:2])
    assert data[-1]["opacity"] == 1 and data[-1]["points"][0]["pressure"] == 0.25
    idx = next((notes / "Folio").rglob("*.md"))
    original_index = idx.read_bytes()
    assert b"![](Pages/Page-001.svg)" in original_index
    # Recreate the old exporter's missing tool and unversioned page hash.
    old_marker = {**data[0], "color": "#c1c1c1", "opacity": 1}
    del old_marker["kind"]
    header = fixed.split(b"<g opacity=", 1)[0]
    old = header + b'<desc class="hwm-strokes">' + json.dumps([data[-1], old_marker, old_marker]).encode() + b"</desc></svg>"
    legacy_state = json.loads(state.read_text())
    legacy_state["versions"][key] = legacy_state["versions"][key].removeprefix("marker-v2:")
    legacy_state["owned"][key] = hashlib.sha256(old).hexdigest()
    state.write_text(json.dumps(legacy_state))
    preview.write_bytes(old)
    assert "1 pages updated" in run("mirror")
    assert preview.read_bytes() == fixed and idx.read_bytes() == original_index
    assert "0 pages updated" in run("mirror")
    # Do not clobber an externally edited legacy preview or drop its embed.
    state.write_text(json.dumps(legacy_state))
    edited = old + b"\n<!-- external edit -->"
    preview.write_bytes(edited)
    assert "Externally edited file kept" in run("mirror", ok=False)
    assert preview.read_bytes() == edited and idx.read_bytes() == original_index
    assert [s["kind"] for s in load_ink(local)] == ["pen", "marker", "marker"]
    (notes / "other.svg").write_bytes(edited.replace(b' fill="white"', b' fill="#fff"'))
    assert all(s["kind"] == "pen" for s in load_ink("other.svg"))
    preview.write_bytes(fixed)
    items = load_ink(local)
    for item, reference in zip(items, [marker, marker, pen], strict=True):
        assert all(item[k] == v for k, v in reference.items()), item
    print("PASS translucent marker group, pen order, import, one-time refresh, protected edits and links")


if __name__ == "__main__":
    with TemporaryDirectory() as folder:
        test(Path(folder), sys.argv[1:])
