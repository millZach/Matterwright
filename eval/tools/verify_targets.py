"""Recompute grading constants from the assignments, without a modeling engine."""

import json
from collections import Counter
from math import isclose, pi
from pathlib import Path

DEV = Path(__file__).resolve().parents[1] / "dev"


def by_name(records):
    result = {c["name"]: c for c in records}
    assert len(result) == len(records), "Duplicate check name"
    return result


def read(folder):
    data = json.loads((folder / "checks.json").read_text(encoding="utf-8"))
    revision = data["revision"]
    brief = (folder / "brief.md").read_text(encoding="utf-8")
    request = (folder / "revision.md").read_text(encoding="utf-8").strip()
    assert request == revision["request"], folder
    first = by_name(data["initial"])
    edits = by_name(revision["replace"])
    fixed = by_name(revision["preserve"])
    assert edits.keys() <= first.keys(), folder
    assert fixed and fixed.keys().isdisjoint(first), folder
    for c in fixed.values():
        assert c["kind"] in {"surface_error", "extent"} and c["against"] == "initial", folder
    checks = [*first.values(), *edits.values(), *fixed.values()]
    units = {c["units"] for c in checks} - {"count", "ratio"}
    assert units <= {"mm", "mm3"} or units <= {"cm", "cm3"}, (folder, units)
    for c in checks:
        assert c["source"] in brief, (folder, c["name"])
        if c["kind"] in {"surface_error", "radial_error"}:
            assert c["target"] == 0, (folder, c["name"])
    return first, first | edits | fixed


def expect(checks, name, value, field="target"):
    actual = checks[name][field]
    if not isclose(actual, value, rel_tol=0, abs_tol=1e-8):
        raise ValueError(f"{name} {field}: recorded {actual}, calculated {value}")


def expect_extent_pair(checks, name, low, high):
    expect(checks, name + " min", low)
    expect(checks, name + " max", high)


tasks = {p.name: read(p) for p in DEV.iterdir() if p.is_dir()}
assert Counter(name.split("-")[0] for name in tasks) == {
    "measured": 3, "organic": 3, "invented": 3
}

# Each named piece is one closed shell except for these groups and the open petal.
for pair in tasks.values():
    for checks in pair:
        for name, c in checks.items():
            part = c["parts"][0]
            if c["kind"] == "shells":
                expect(checks, name, {"Code": 3, "Echoes": 4}.get(part, 1))
            if c["kind"] == "boundaries":
                expect(checks, name, int(part == "Petal"))

for checks, diameter in zip(tasks["measured-locator"], (16, 15.6)):
    bore, pin = 16.2 / 2, diameter / 2
    for axis, length in zip("xyz", (60, 40, 12)):
        expect_extent_pair(checks, "guide " + axis, -length / 2, length / 2)
    expect_extent_pair(checks, "pin z", -20 / 2, 20 / 2)
    expect(checks, "through hole", 1)
    for label, radius, select in (("bore", bore, "inner"), ("pin", pin, "outer")):
        name = label + " roundness and position"
        check = checks[name]
        assert check["kind"] == "radial_error" and "at" not in check
        assert check["plane"] == "z" and check["select"] == select
        expect(checks, name, radius, "radius")
    expect(checks, "running gap", bore - pin)
    expect(checks, "guide stock", round((60 * 40 - pi * bore**2) * 12, 2))
    expect(checks, "pin stock", round(pi * pin**2 * 20, 2))

for checks, last in zip(tasks["measured-choir-steps"], (45, 55)):
    levels = (15, 30, last)
    expect_extent_pair(checks, "x", -240 / 2, 240 / 2)
    expect_extent_pair(checks, "y", 0, 40 * len(levels))
    expect(checks, "z min", 0)
    for i, row in enumerate(("front", "middle", "rear")):
        expect(checks, row + " level", levels[i])
    for i in (1, 2):
        expect(checks, f"step at {40 * i}", 40 * i)
    expect(checks, "filled steps", 240 * 40 * sum(levels))

balcony = tasks["measured-choir-steps"][1]
rise = balcony["step at 80"]
assert balcony["front rows"]["region"] == {
    "y": [None, 2 * 40 + 2 * rise["tolerance"]],
    "z": [None, rise["region"]["z"][0]],
}

# Read the footprint in perimeter order. The top repeats it six mm higher.
obj = DEV / "measured-code-stamp" / "blank.obj"
lines = obj.read_text(encoding="utf-8").splitlines()
rows = [line.split() for line in lines if line.strip()]
points = [tuple(map(int, row[1:])) for row in rows if row[0] == "v"]
faces = [tuple(int(i) - 1 for i in row[1:]) for row in rows if row[0] == "f"]
edges = Counter((a, b) for f in faces for a, b in zip(f, f[1:] + f[:1]))
assert all(0 <= i < len(points) for f in faces for i in f), "Invalid OBJ index"
assert all(n == edges[b, a] == 1 for (a, b), n in edges.items()), "Open or miswound OBJ"
assert len(points) - len(edges) // 2 + len(faces) == 2, "Unexpected blank topology"
base = points[:5]
assert points[5:] == [(x, y, z + 6) for x, y, z in base]
area = sum(x * v - y * u for (x, y, _), (u, v, _) in zip(base, base[1:] + base[:1])) / 2
# Independently compare signed tetrahedral volume to footprint area times thickness.
six_volume = 0
for face in faces:
    (x, y, z), (u, v, w), (a, b, c) = (points[i] for i in face)
    six_volume += x * (v*c - w*b) + y * (w*a - u*c) + z * (u*b - v*a)
assert six_volume / 6 == area * 6, "OBJ faces disagree with the footprint"
x0, y0, _ = base[0]
x1, y1, _ = base[-1]
for checks, middle in zip(tasks["measured-code-stamp"], (4, 12)):
    for axis, coords in zip("xyz", zip(*points)):
        expect_extent_pair(checks, "stock " + axis, min(coords), max(coords))
    expect(checks, "blank volume", area * 6)
    expect(checks, "clipped edge", x0 + (-9 - y0) * (x1 - x0) / (y1 - y0))
    expect(checks, "pad seats", 6)
    expect(checks, "pad tops", 6 + 2)
    assert checks["flush contact"]["stat"] == "max"
    expect(checks, "flush contact", 6 - max(p[2] for p in points))
    lengths = (4, middle, 4)
    for label, x, length in zip(("left", "middle", "right"), (-10, 0, 10), lengths):
        expect_extent_pair(checks, label + " x", x - 4 / 2, x + 4 / 2)
        expect_extent_pair(checks, label + " y", -length / 2, length / 2)
    expect(checks, "pad stock", sum(lengths) * 4 * 2)

for checks, width in zip(tasks["organic-manatee"], (14, 20)):
    expect(checks, "nose", 0)
    expect(checks, "overall length", 60)
    expect_extent_pair(checks, "paddle", -width / 2, width / 2)
    expect(checks, "paddle width", width)

broad = tasks["organic-manatee"][1]
length = broad["same length"]
assert length["kind"] == "extent" and "region" not in length
assert length["axis"] == "y" and length["stat"] == "span"
expect(broad, "same length", 0)
expect(broad, "same length", 0.1, "tolerance")

for checks, left in zip(tasks["organic-molar"], (-14, -12)):
    expect(checks, "left tip", left)
    expect(checks, "right tip", -10)
    expect(checks, "root sections", sum(tip < -6 for tip in (left, -10)))

for checks, height in zip(tasks["organic-poppy"], (9, 16)):
    expect(checks, "base", 0)
    expect(checks, "lip", 48)
    expect(checks, "right curl", height)

for checks in tasks["invented-hushmark"]:
    expect(checks, "touching pairs", 0)

for checks, height in zip(tasks["invented-undercity"], (70, 90)):
    expect(checks, "street", 0)
    expect(checks, "base contact", 0)
    expect(checks, "tallest roof", height)
    expect(checks, "tower tip", height)

for checks, beats in zip(tasks["invented-thunder-comb"], (4, 6)):
    expect(checks, "air gap", 2, "min")
    expect(checks, "air gap", 4, "max")
    expect(checks, "windows", 6)
    assert beats % 2 == 0  # A closed loop must return to its starting side.
    expect(checks, "cord crossings", beats)
    expect(checks, "windows used once", beats)

print(f"Verified targets in {len(tasks)} assignments.")
