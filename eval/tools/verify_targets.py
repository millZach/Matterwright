"""Recompute grading constants from the assignments, without a modeling engine."""

import hashlib
import re
from collections import Counter
from fractions import Fraction as Q
from math import isclose, pi
from pathlib import Path

from glb import parse
from grade import number, validate

DEV = Path(__file__).resolve().parents[1] / "dev"
DASH = ("In the dash edition only, the middle Code pad is 12 mm long along Y. "
        "Both outside pads remain 4 mm long. Do not equalize them.")


def extrema(*labels):
    return [f"{name} {stat}" for name in labels for stat in ("min", "max")]


def xyz(*parts):
    return extrema(*(f"{part} {axis}" for part in parts for axis in "xyz"))


def allowance(units, tolerance, *names):
    return dict.fromkeys(names, (units, Q(tolerance)))


# Reviewed allowances, independent of the records being checked. Each pair
# covers both phases, then the extra checks that apply only to the revision.
# Counts are exact. A pair of limits in place of a tolerance denotes a range.
ALLOWANCES = {
    "measured-locator": (
        allowance("mm", ".05", *extrema("guide x", "guide y", "guide z", "pin z"))
        | allowance("mm3", 330, "guide stock") | allowance("mm3", 38, "pin stock"),
        allowance("mm", ".005", "same guide")),
    "measured-choir-steps": (
        allowance("cm", ".1", *extrema("x", "y"), "z min", "step at 40", "step at 80",
                  "front level", "middle level", "rear level",
                  "front tread minimum", "middle tread minimum", "rear tread minimum")
        | allowance("cm3", 6000, "filled steps"),
        allowance("cm", ".05", "front rows")),
    "measured-code-stamp": (
        allowance("mm", ".02", "clipped edge", "flush contact", "pad seats", "pad tops",
                  *xyz("stock", "left", "middle", "right"))
        | allowance("mm3", 1, "blank volume") | allowance("mm3", 3, "pad stock")
        | {"supplied stock": ("mm", (0, 0))},
        allowance("mm", ".01", "blank unchanged", "left pad", "right pad")),
    "organic-manatee": (
        allowance("cm", ".2", "nose")
        | allowance("cm", ".3", "overall length", "paddle width", "paddle center"),
        allowance("cm", ".1", "same length", "head flippers and trunk")),
    "organic-molar": (
        allowance("mm", ".2", "left tip", "right tip"),
        allowance("mm", ".08", "crown neck and fork", "right root")),
    "organic-poppy": (
        allowance("mm", ".3", "base", "lip") | allowance("mm", ".4", "right curl"),
        allowance("mm", ".15", "basal half", "left side")),
    "invented-hushmark": ({}, allowance("ratio", ".00001", "stone and sounds")),
    "invented-undercity": (
        allowance("mm", ".01", "base contact") | allowance("mm", ".05", "reflected city")
        | allowance("mm", ".3", "tallest roof", "tower tip"),
        allowance("mm", ".1", "west roofs", "east roofs")),
    "invented-thunder-comb": ({}, allowance("mm", ".05", "same breaker")),
}


# Reviewed seat counts and ordered parts. The plane height comes from the
# supplied stock or the city's street level, independently of the seat row.
SEATS = {
    "measured-code-stamp": ("seated footprints", ["Stock", "Code"], "footprint", 3),
    "invented-undercity": ("joined foundations", ["Dream", "Waking"], "patch", 1),
}


class Phase:
    def __init__(self, task, phase, rows):
        self.task, self.phase, self.rows = task, phase, rows

    def fail(self, name, field, reason):
        raise ValueError(f"{self.task} {self.phase} {name} {field}: {reason}")

    def __getitem__(self, name):
        if name not in self.rows:
            self.fail(name, "name", "missing check")
        return self.rows[name]

    def expect(self, name, **fields):
        row = self[name]
        for field, value in fields.items():
            if row.get(field) != value:
                self.fail(name, field, f"expected {value}, got {row.get(field)}")

    def derived(self, name, value):
        actual = self[name].get("target")
        if not number(actual) or not isclose(actual, value, rel_tol=0, abs_tol=1e-8):
            self.fail(name, "target", f"recorded {actual}, calculated {value}")

    def pair(self, name, low, high):
        self.expect(name + " min", target=low)
        self.expect(name + " max", target=high)

    def seat(self, at):
        name, parts, coverage, count = SEATS[self.task]
        self.expect(name, kind="contacts", parts=parts, plane="z", at=at, coverage=coverage,
                    units="count", target=count, tolerance=0, required=True)

    def verify_limits(self):
        common, extra = ALLOWANCES[self.task]
        limits = common if self.phase == "initial" else common | extra
        for name, (units, limit) in limits.items():
            if isinstance(limit, tuple):
                self.expect(name, units=units, min=limit[0], max=limit[1])
            else:
                self.expect(name, units=units, tolerance=limit)
        for name, row in self.rows.items():
            self.expect(name, required=True)
            if "max" in row and row["max"] is None and (
                    self.task != "invented-thunder-comb" or name != "through passages"):
                self.fail(name, "max", "unexpected unbounded range")
            if row.get("against") == "input":
                self.expect(name, min=0, max=0)
            elif row["kind"] in {"surface_error", "radial_error"}:
                self.expect(name, target=0)
            if row["units"] == "count" and row["kind"] != "handles":
                self.expect(name, tolerance=0)
                if row["target"].denominator != 1:
                    self.fail(name, "target", "expected an integer count")
            part = row["parts"][0]
            if row["kind"] == "shells":
                self.expect(name, target={"Code": 3, "Echoes": 4}.get(part, 1))
            if row["kind"] == "boundaries":
                self.expect(name, target=int(part == "Petal"))


def sentences(text):
    return {s.strip() for s in re.split(r"(?<=[.!?])\s+|\n\s*\n", text) if s.strip()}


def read(folder):
    task = folder.name
    data = parse((folder / "checks.json").read_bytes())
    revision = data["revision"]
    sources = sentences((folder / "brief.md").read_text(encoding="utf-8"))
    request = (folder / "revision.md").read_text(encoding="utf-8").strip()
    if request != revision["request"]:
        raise ValueError(f"{task} revision request differs from revision.md")
    if task == "measured-code-stamp" and DASH not in data["intentional"]:
        raise ValueError(f"{task} revision dash intentional: missing middle pad exception")

    def index(records, phase):
        rows = {}
        for row in records:
            name = row.get("name", "<unnamed>")
            location = f"{task} {phase} {name}"
            if name in rows:
                raise ValueError(f"{location} name: duplicate check")
            if row.get("source") not in sources:
                raise ValueError(f"{location} source: expected a whole sentence")
            try:
                validate(row, phase != "initial")
            except (ValueError, KeyError, TypeError) as exc:
                raise ValueError(f"{location} fields: {exc}") from exc
            rows[name] = row
        return rows

    first = index(data["initial"], "initial")
    edits = index(revision["replace"], "revision.replace")
    fixed = index(revision["preserve"], "revision.preserve")
    if task == "organic-manatee":
        if edits.keys() != {"paddle width"}:
            raise ValueError(f"{task} revision.replace paddle width name: expected only paddle width")
        for name in ("paddle min", "paddle max"):
            if name in first:
                raise ValueError(f"{task} initial {name} name: superseded by paddle center")
    if not edits.keys() <= first.keys():
        raise ValueError(f"{task} revision replace name: unknown {edits.keys() - first.keys()}")
    if not fixed or not fixed.keys().isdisjoint(first):
        raise ValueError(f"{task} revision preserve name: missing or duplicate preservation")
    for name, row in fixed.items():
        if row["kind"] not in {"surface_error", "extent"} or row.get("against") != "initial":
            raise ValueError(f"{task} revision {name} against: expected initial comparison")
    units = {r["units"] for group in (first, edits, fixed) for r in group.values()}
    units -= {"count", "ratio"}
    if not (units <= {"mm", "mm3"} or units <= {"cm", "cm3"}):
        raise ValueError(f"{task} initial and revision units: mixed dimensions {units}")
    phases = Phase(task, "initial", first), Phase(task, "revision", first | edits | fixed)
    for phase in phases:
        phase.verify_limits()
    return phases


def locator(pair):
    for checks, diameter in zip(pair, (16, Q("15.6"))):
        bore, pin = Q("16.2") / 2, Q(diameter) / 2
        for axis, length in zip("xyz", (60, 40, 12)):
            checks.pair("guide " + axis, -length // 2, length // 2)
        checks.pair("pin z", -10, 10)
        checks.expect("through hole", target=1)
        for label, part, radius, select in (("bore", "Guide", bore, "inner"),
                                            ("pin", "Pin", pin, "outer")):
            checks.expect(label + " roundness and position", kind="radial_error", parts=[part],
                          plane="z", select=select, radius=radius, units="mm",
                          target=0, tolerance=Q(1, 100))
        checks.expect("running gap", kind="clearance", parts=["Guide", "Pin"], units="mm",
                      target=bore - pin, tolerance=Q(2, 100))
        if checks["running gap"].get("stat", "min") != "min":
            checks.fail("running gap", "stat", "expected closest clearance")
        checks.derived("guide stock", round((60 * 40 - pi * bore**2) * 12, 2))
        checks.derived("pin stock", round(pi * pin**2 * 20, 2))


def choir(pair):
    width, run = 240, 40
    for checks, last in zip(pair, (45, 55)):
        levels = (15, 30, last)
        checks.pair("x", -width // 2, width // 2)
        checks.pair("y", 0, run * len(levels))
        checks.expect("z min", target=0)
        for i in (1, 2):
            checks.expect(f"step at {run * i}", target=run * i)
        # Clear the wall position tolerance plus a guard for inclusive clips.
        inset = checks["step at 40"]["tolerance"] + Q(1, 100)
        for i, row in enumerate(("front", "middle", "rear")):
            checks.expect(row + " level", target=levels[i])
            checks.expect(row + " tread minimum", kind="extent", parts=["Riser"], axis="z",
                          stat="min", target=levels[i], against=None,
                          region={"x": [-width // 2 + inset, width // 2 - inset],
                                  "y": [i * run + inset, (i+1) * run - inset],
                                  "z": [Q(levels[0], 2), None]})
        checks.expect("filled steps", target=width * run * sum(levels))
    balcony = pair[1]
    rise = balcony["step at 80"]
    balcony.expect("front rows", region={"y": [None, 2 * run + 2 * rise["tolerance"]],
                                         "z": [None, rise["region"]["z"][0]]})


def blank(path):
    # The top repeats the footprint six mm higher.
    rows = [line.split() for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
    points = [tuple(map(int, row[1:])) for row in rows if row[0] == "v"]
    faces = [tuple(int(i)-1 for i in row[1:]) for row in rows if row[0] == "f"]
    edges = Counter((a, b) for f in faces for a, b in zip(f, f[1:] + f[:1]))
    if not all(0 <= i < len(points) for f in faces for i in f):
        raise ValueError("Invalid OBJ index")
    if not all(n == edges[b, a] == 1 for (a, b), n in edges.items()):
        raise ValueError("Open or miswound OBJ")
    if len(points) - len(edges) // 2 + len(faces) != 2:
        raise ValueError("Unexpected blank topology")
    base = points[:5]
    if points[5:] != [(x, y, z + 6) for x, y, z in base]:
        raise ValueError("Unexpected blank extrusion")
    perimeter = list(zip(base, base[1:] + base[:1]))
    area = Q(sum(x*v - y*u for (x, y, _), (u, v, _) in perimeter), 2)
    # Independently compare signed tetrahedral volume to footprint area times thickness.
    six_volume = 0
    for face in faces:
        (x, y, z), (u, v, w), (a, b, c) = (points[i] for i in face)
        six_volume += x * (v*c - w*b) + y * (w*a - u*c) + z * (u*b - v*a)
    if Q(six_volume, 6) != area * 6:
        raise ValueError("OBJ faces disagree with the footprint")
    return points, perimeter, area * 6


def clipped_edge(checks, perimeter):
    name = "clipped edge"
    checks.expect(name, kind="extent", parts=["Stock"], axis="x", stat="min", against=None)
    region = checks[name].get("region", {})
    if region.keys() != {"y"} or region["y"][0] is not None or not number(region["y"][1]):
        checks.fail(name, "region", "expected only an upper Y bound")
    cut = region["y"][1]
    xs = []
    for (x, y, _), (u, v, _) in perimeter:
        if y <= cut:
            xs.append(x)
        if min(y, v) < cut < max(y, v):
            xs.append(x + (cut-y) * Q(u-x, v-y))
    if not xs:
        checks.fail(name, "region", "empty footprint clip")
    checks.expect(name, target=min(xs))


def stamp(pair, path):
    pin = hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()
    for checks in pair:
        checks.expect("supplied stock", kind="surface_error", parts=["Stock"], against="input",
                      obj="blank.obj", sha256=pin, region=None)
    pair[1].expect("blank unchanged", kind="surface_error", parts=["Stock"], against="initial",
                   region=None)
    points, perimeter, volume = blank(path)
    top = max(p[2] for p in points)
    centers = (-10, 0, 10)
    lo, hi = [Q(a+b, 2) for a, b in zip(centers, centers[1:])]
    intervals = ([None, lo], [lo, hi], [hi, None])
    for checks, middle in zip(pair, (4, 12)):
        for axis, coords in zip("xyz", zip(*points)):
            checks.pair("stock " + axis, min(coords), max(coords))
        checks.expect("blank volume", target=volume)
        clipped_edge(checks, perimeter)
        checks.expect("pad seats", target=top)
        checks.expect("pad tops", target=top + 2)
        checks.expect("flush contact", stat="max", target=0)
        checks.seat(top)
        lengths = (4, middle, 4)
        for label, x, length, interval in zip(("left", "middle", "right"), centers,
                                              lengths, intervals):
            region = {"x": interval}
            for axis, limits in zip("xyz", ((x-2, x+2), (-length//2, length//2), (top, top+2))):
                for stat, target in zip(("min", "max"), limits):
                    checks.expect(f"{label} {axis} {stat}", kind="extent", parts=["Code"],
                                  axis=axis, stat=stat, region=region, target=target, against=None)
            if checks.phase == "revision" and label != "middle":
                checks.expect(label + " pad", kind="surface_error", parts=["Code"],
                              against="initial", region=region)
        checks.expect("pad stock", target=sum(lengths) * 4 * 2)


def verify(dev=DEV):
    tasks = {p.name: read(p) for p in dev.iterdir() if p.is_dir()}
    if tasks.keys() != ALLOWANCES.keys():
        raise ValueError("Expected the nine development assignments")
    locator(tasks["measured-locator"])
    choir(tasks["measured-choir-steps"])
    stamp(tasks["measured-code-stamp"], dev / "measured-code-stamp" / "blank.obj")

    for checks, width in zip(tasks["organic-manatee"], (14, 20)):
        checks.expect("nose", target=0)
        checks.expect("overall length", target=60)
        section = {"plane": "y", "select": "widest"}
        common = dict(kind="extent", parts=["Manatee"], axis="x", region={"y": [45, None]})
        checks.expect("paddle width", **common, stat="span", section=section, target=width)
        checks.expect("paddle center", **common, stat="center_error",
                      section=dict(section, center=0), target=0)
    tasks["organic-manatee"][1].expect("same length", kind="extent", region=None, axis="y",
                                       stat="span", target=0)
    tasks["organic-manatee"][1].expect("head flippers and trunk", kind="surface_error",
                                       parts=["Manatee"], region={"y": [None, 45]})

    for checks, left in zip(tasks["organic-molar"], (-14, -12)):
        checks.expect("left tip", target=left)
        checks.expect("right tip", target=-10)
        fork = -6
        checks.expect("root sections", kind="contours", parts=["Molar"], plane="z", at=fork,
                      select="outer", region=None, target=sum(tip < fork for tip in (left, -10)))
        checks.expect("solid sections", kind="contours", parts=["Molar"], plane="z", at=fork,
                      select="inner", region=None, target=0)
        for side, interval in (("negative", [None, 0]), ("positive", [0, None])):
            checks.expect(side + " outline", kind="contours", parts=["Molar"], plane="z",
                          at=fork, select="outer", region={"x": interval}, target=1)
        checks.expect("divider below fork", kind="extent", parts=["Molar"], axis="z", stat="min",
                      region={"x": [0, 0]}, compare={"op": "lt", "value": fork}, target=0)

    for checks, height in zip(tasks["organic-poppy"], (9, 16)):
        checks.expect("base", target=0)
        checks.expect("lip", target=48)
        checks.expect("right curl", target=height)

    for checks in tasks["invented-hushmark"]:
        checks.expect("touching pairs", target=0)
        checks.expect("sounds above stone bottom", kind="extent", parts=["Echoes", "Jaw"],
                      axis="z", stat="max", region=None, target=4,
                      compare={"op": "gt", "stat": "min", "each": "shell"})

    for checks, height in zip(tasks["invented-undercity"], (70, 90)):
        for name, part, stat in (("street", "Waking", "min"), ("dream street", "Dream", "max")):
            checks.expect(name, kind="extent", parts=[part], axis="z", stat=stat, units="mm",
                          region=None, against=None, min=0, max=0)
        checks.expect("base contact", target=0)
        checks.seat(0)
        checks.expect("tallest roof", target=height)
        checks.expect("tower tip", target=height)
        for side, interval in (("west", [None, -10]), ("east", [10, None])):
            checks.expect(side + " peak outside tower", kind="extent", parts=["Waking"],
                          axis="z", stat="max", region={"x": interval},
                          compare={"op": "ge", "stat": "max"}, target=0)

    for checks, beats in zip(tasks["invented-thunder-comb"], (4, 6)):
        checks.expect("air gap", kind="clearance", parts=["Breaker", "Hum"], units="mm",
                      min=2, max=4)
        if checks["air gap"].get("stat", "min") != "min":
            checks.fail("air gap", "stat", "expected closest clearance")
        checks.expect("windows", kind="contours", parts=["Breaker"], plane="y", at=0,
                      select="inner", region=None, target=6)
        checks.expect("through passages", kind="handles", parts=["Breaker"], min=6, max=None)
        checks.expect("cord crossings", kind="contours", parts=["Hum"], plane="y", at=0,
                      select="outer", region=None, target=beats)
        checks.expect("windows used once", target=beats)
    return len(tasks)


if __name__ == "__main__":
    print(f"Verified targets in {verify()} assignments.")
