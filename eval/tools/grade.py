"""Grade reopened binary glTF deliveries with the independent stage 1 checks."""

import argparse
import hashlib
import json
import math
import operator
import os
import sys
import tempfile
from collections import Counter
from fractions import Fraction as Q
from itertools import combinations, islice
from pathlib import Path
from typing import NamedTuple

if __name__ == "__main__":
    sys.dont_write_bytecode = True

from distance import SurfaceBudget, gap2, hausdorff2
from geometry import Undefined, bounds, clip, norm2, require, sqrt_bounds, sub
from glb import Delivery, parse
from obj import read_inputs, validate_input
from seating import SEAT_MODES, seated
from sections import occupied, radial
from topology import Part
from widest import closest, lowest, widest

VERSION = "1.0"
COMMON = ("name", "kind", "parts", "units", "required")
PER_METER = {"mm": 1000, "cm": 100}
OPERATORS = {"lt": operator.lt, "gt": operator.gt, "ge": operator.ge}
SEAT_FIELDS = {"plane", "at", "coverage"}
FIELDS = {
    "extent": ({"axis", "stat"}, {"region", "against", "compare", "section"}),
    "shells": (set(), set()),
    "handles": (set(), set()),
    "boundaries": (set(), set()),
    "volume": (set(), set()),
    "clearance": (set(), {"stat"}),
    "contacts": (set(), set()),
    "contours": ({"plane", "at", "select"}, {"region"}),
    "radial_error": ({"plane", "radius", "select"}, set()),
    "occupied": ({"plane", "at"}, set()),
    "surface_error": ({"against"}, {"region"}),
}


def number(value):
    return type(value) in (int, Q)


def plane_contact(c):
    return c["kind"] == "contacts" and not SEAT_FIELDS.isdisjoint(c)


def validate_region(box):
    require(isinstance(box, dict), "invalid region")
    for key, pair in box.items():
        require(key in ("x", "y", "z") and isinstance(pair, list) and len(pair) == 2
                and all(x is None or number(x) for x in pair)
                and (None in pair or pair[0] <= pair[1]), "invalid region interval")


def validate_compare(c):
    rhs = c["compare"]
    require("against" not in c and isinstance(rhs, dict), "invalid extent comparison")
    require(rhs.get("op") in tuple(OPERATORS), "invalid compare operator")
    if "each" in rhs:
        require(rhs["each"] == "shell", "invalid compare grouping")
    if "value" in rhs:
        require(rhs.keys() <= {"op", "value", "each"} and number(rhs["value"])
                and len(c["parts"]) == 1, "compare value needs one part and a number")
    else:
        require(rhs.keys() <= {"op", "stat", "region", "each"}
                and rhs.get("stat") in ("min", "max", "span") and len(c["parts"]) <= 2,
                "compare statistic needs one or two parts and a statistic")
        validate_region(rhs.get("region", {}))


def validate_section(c):
    section = c["section"]
    require(isinstance(section, dict) and not {"compare", "against"} & c.keys(),
            "invalid section or comparison")
    require(section.get("plane") in ("x", "y", "z") and section["plane"] != c["axis"],
            "section plane must differ from extent axis")
    require(section.get("select") == "widest", "expected widest section")
    fields = {"plane", "select"}
    if c["stat"] == "center_error":
        fields.add("center")
        require(number(section.get("center")), "expected numeric section center")
    else:
        require(c["stat"] == "span", "expected span or center_error")
    require(section.keys() == fields, "invalid section fields")


def validate(c, revision):
    kind, parts, units = c["kind"], c["parts"], c["units"]
    require(kind in FIELDS, "unknown kind")
    need, optional = FIELDS[kind]
    against = c.get("against")
    if "against" in c:
        require((against == "initial" and revision) or
                (against in ("mirror", "input") and kind == "surface_error"), "invalid comparison")
    if against == "mirror":
        need = need | {"plane", "at"}
    if against == "input":
        need = need | {"obj", "sha256"}
    seat = plane_contact(c)
    if seat:
        need = SEAT_FIELDS
        require(c.get("coverage") in tuple(SEAT_MODES), "invalid seat coverage")
    fields = set(COMMON) | {"source"} | need
    if "target" in c:
        fields |= {"target", "tolerance"}
        require(number(c["target"]) and number(c["tolerance"]) and c["tolerance"] >= 0,
                "expected numeric target and nonnegative tolerance")
    else:
        fields |= {"min", "max"}
        require(number(c["min"]) and ((kind == "handles" and c["max"] is None)
                or (number(c["max"]) and c["min"] <= c["max"])), "invalid inclusive range")
    require(fields <= c.keys() <= fields | optional, f"invalid fields for {kind}")
    require(isinstance(parts, list) and parts and all(isinstance(p, str) and p for p in parts)
            and (against == "mirror" or len(parts) == len(set(parts))), "invalid parts")
    if against == "input":
        require(len(parts) == 1, "input comparison needs one part")
        validate_input(c)
    elif seat or kind in ("clearance", "occupied") or against == "mirror":
        require(len(parts) == 2, "expected two parts")
    elif kind not in ("contacts", "extent", "surface_error"):
        require(len(parts) == 1, "expected one part")
    require(all(isinstance(c[k], str) and c[k] for k in ("name", "source"))
            and isinstance(c["required"], bool), "invalid name, source or required")
    valid = {"count"}
    if kind == "volume":
        valid = {"mm3", "cm3"}
    if "compare" in c:
        validate_compare(c)
    elif kind in ("extent", "surface_error", "radial_error", "clearance"):
        valid = {"mm", "cm"}
        if kind == "surface_error" and against != "input":
            valid.add("ratio")
    require(units in valid, "incorrect units")
    if seat or "compare" in c or kind == "handles" or (kind == "contours" and "region" in c):
        require(c.get("tolerance", 0) == 0 and all(
            c[k].denominator == 1 for k in ("target", "min", "max") if c.get(k) is not None
        ), "expected integral counts and zero tolerance")
    for k in ("axis", "plane"):
        if k in c:
            require(c[k] in ("x", "y", "z"), "invalid axis")
    if "section" in c:
        validate_section(c)
    elif "stat" in c:
        require(c["stat"] in ("min", "max") or (kind == "extent" and c["stat"] == "span"),
                "unknown statistic")
    if "select" in c:
        require(c["select"] in ("inner", "outer"), "unknown contour selection")
    if "at" in c:
        require(number(c["at"]), "invalid section offset")
    if "radius" in c:
        require(number(c["radius"]) and c["radius"] >= 0, "invalid radius")
    validate_region(c.get("region", {}))


def read_checks(path):
    raw = Path(path).read_bytes()
    doc = parse(raw)
    require(set(doc) == {"initial", "revision", "intentional"}, "invalid checks document")
    rev = doc["revision"]
    require(set(rev) == {"request", "replace", "preserve"} and isinstance(rev["request"], str),
            "invalid revision")
    require(isinstance(doc["intentional"], list)
            and all(isinstance(x, str) for x in doc["intentional"]), "invalid intentional list")

    def checks(items, revision):
        require(isinstance(items, list), "expected a list of checks")
        by_name = {}
        for c in items:
            validate(c, revision)
            require(c["name"] not in by_name, "duplicate check name")
            by_name[c["name"]] = c
        return by_name

    first = checks(doc["initial"], False)
    edits = checks(rev["replace"], True)
    fixed = checks(rev["preserve"], True)
    require(edits.keys() <= first.keys() and first.keys().isdisjoint(fixed),
            "unknown replacement or duplicate preservation check")
    facts = {"path": str(path), "sha256": hashlib.sha256(raw).hexdigest()}
    return facts, doc, list((first | edits | fixed).values())


def diagonal2(parts):
    return norm2(sub(*bounds(p for part in parts for p in part.box)))


class Allowance(NamedTuple):
    squared: Q
    radii: tuple[Q, Q]


def export_allowance(parts, grid):
    """Exact squared allowance and enclosing radii, all on the delivery grid."""
    peak = max(max(p.stored_peak * grid for p in parts),
               max(abs(x) for part in parts for p in part.box for x in p))
    rounding, span2 = Q(peak, 2**22), diagonal2(parts)
    squared = min(rounding**2, Q(span2, 100000**2))
    return Allowance(squared, tuple(min(rounding, d/100000) for d in sqrt_bounds(span2)))


def accepted(c, parts=None, scale=None):
    if "target" in c:
        t, e = c["target"], c["tolerance"]
        return (t-e, t+e), (t-e, t+e)
    a, b = c["min"], c["max"]
    if parts is None or c["units"] not in PER_METER:
        return (a, b), (a, b)
    # For cross-file checks the listed parts belong to the phase being judged.
    allowance = export_allowance(parts, PER_METER[c["units"]]/scale)
    low, high = (r*scale for r in allowance.radii)
    return (a-low, b+low), (a-high, b+high)


def region(c, scale):
    return {"xyz".index(k): tuple(None if x is None else x/scale for x in pair)
            for k, pair in c.get("region", {}).items()}


def extent(c, parts, scale):
    i = "xyz".index(c["axis"])
    selection = region(c, scale)
    if selection:
        points = (p[i] for part in parts for f in clip(part.faces, selection) for p in f)
        low = high = next(points, None)
        if low is None:
            return None
        for x in points:
            low, high = min(low, x), max(high, x)
    else:
        low = min(p.box[0][i] for p in parts)
        high = max(p.box[1][i] for p in parts)
    return scale * {"min": low, "max": high, "span": high-low}[c["stat"]]


def compare_extents(c, parts, scale, factor):
    rhs = c["compare"]
    if "value" in rhs:
        right = rhs["value"]
    else:
        right = extent(dict(rhs, axis=c["axis"]), [parts[-1]], scale)
        require(right is not None, "empty right extent selection")
    left = parts[0]
    if "each" in rhs:
        selections = (Part(shell, left.stored_peak) for shell in left.topology.shells)
    else:
        selections = [left]
    op = OPERATORS[rhs["op"]]
    values = [extent(c, [part], scale) for part in selections]
    count = sum(x is not None and op(x, right) for x in values)
    # Keep recurring fractions exact and shell evidence independent of face order.
    values.sort(key=lambda x: (x is None, x))
    evidence = dict(left=[None if x is None else str(x) for x in values],
                    op=rhs["op"], right=str(right),
                    units=next(unit for unit, n in PER_METER.items() if n == factor))
    return count, evidence


def in_region(loop, axis, at, box):
    # The section stores the other two coordinates in cyclic order. Each
    # endpoint starts a segment and closed intervals contain the segment too.
    for (u, v), _ in loop:
        coords = (at, u, v)
        for i, (lo, hi) in box.items():
            x = coords[(i-axis) % 3]
            if (lo is not None and x < lo) or (hi is not None and x > hi):
                return False
    return True


class EmptyMismatch(Undefined):
    pass


def surface(c, parts, current, first, factor, reference, limits, outer):
    mirror = c["against"] == "mirror"
    pairs = [parts] if mirror else list(zip(parts, reference))
    if c["against"] == "input":
        # OBJ axes already match. Convert its grid from steps per unit to steps per meter.
        other_grid = reference[0].grid * factor
    else:
        other_grid = current.grid if mirror else first.grid
    common = math.lcm(current.grid, other_grid)
    scale = Q(factor, common)
    box = region(c, scale)
    unit2 = scale**2
    if c["units"] == "ratio":
        diagonal = diagonal2(reference) * Q(common, first.grid)**2
        require(diagonal, "initial bounding box has zero diagonal")
        unit2 = 1/diagonal

    def squared(interval):
        if interval[1] < 0:
            return 0, -1  # Even zero exceeds a negative upper limit.
        return tuple(max(0, x)**2 / unit2 for x in interval)

    thresholds, outside = squared(limits), squared(outer)
    budget = SurfaceBudget()
    budget.spend("triangle", sum(len(p.faces) for pair in pairs for p in pair))

    def selected(part, step, reflect=False):
        faces = part.faces
        if step != 1:
            faces = (tuple(tuple(v*step for v in p) for p in f) for f in faces)
        if reflect:
            axis = "xyz".index(c["plane"])
            twice = 2*c["at"]/scale
            faces = (tuple(tuple(twice-x if i == axis else x for i, x in enumerate(p))
                           for p in f) for f in faces)
        return clip(map(sorted, faces), box) if box else faces

    def collect(faces):
        result = list(islice(faces, budget.remaining["triangle"] + 1))
        budget.spend("triangle", len(result))
        return result

    low = high = 0
    left_step, right_step = common//current.grid, common//other_grid
    for i, (a, b) in enumerate(pairs):
        left = selected(a, left_step, mirror)
        right = selected(b, right_step)
        if i and low > outside[1]:
            # A previous part already proves failure. Check only for empty
            # clips and enclose all remaining distances by the uncut boxes.
            if any(left) != any(right):
                raise EmptyMismatch("only one clipped surface is empty")
            boxes = ((a.box, left_step), (b.box, right_step))
            corners = (tuple(x*k for x in p) for ends, k in boxes for p in ends)
            high = max(high, norm2(sub(*bounds(corners))))
            continue
        left, right = collect(left), collect(right)
        if not left or not right:
            if left or right:
                raise EmptyMismatch("only one clipped surface is empty")
            continue
        x, y = hausdorff2(left, right, thresholds, outside, budget)
        low, high = max(low, x), max(high, y)
        if low >= thresholds[0]:
            thresholds = (0, thresholds[1])
    return sqrt_bounds(low*unit2)[0], sqrt_bounds(high*unit2)[1]


def measure(c, parts, current, first, factor, limits, outer):
    kind = c["kind"]
    scale = Q(factor, current.grid)
    part = parts[0]
    original = parts
    if first is not None and first is not current:
        original = [first.part(name, "first") for name in c["parts"]]
    if kind == "extent":
        val = extent(c, parts, scale)
        require(val is not None, "empty extent selection")
        if c.get("against") == "initial":
            previous = extent(c, original, Q(factor, first.grid))
            require(previous is not None, "empty extent selection")
            val = abs(val - previous)
    elif kind == "shells":
        val = len(part.topology.shells)
    elif kind == "handles":
        val = part.topology.handles
    elif kind == "boundaries":
        val = part.topology.boundaries
    elif kind == "volume":
        val = sum(s.volume for s in part.solids) * scale**3
    elif plane_contact(c):
        val = seated(parts, "xyz".index(c["plane"]), c["at"]/scale, c["coverage"],
                     export_allowance(parts, current.grid))
    elif kind == "contacts":
        shells = [s for p in parts for s in p.solids]
        val = sum(gap2(a, b, True) == 0 for a, b in combinations(shells, 2))
    elif kind == "clearance":
        stat = max if c.get("stat") == "max" else min
        d = stat(min(gap2(a, b) for a in part.solids) for b in parts[1].solids)
        return sqrt_bounds(d*scale**2)
    elif kind == "surface_error":
        return surface(c, parts, current, first, factor, original, limits, outer)
    else:
        axis = "xyz".index(c["plane"])
        if kind == "radial_error":
            lo, hi = radial(part.solids, axis, c["select"], c["radius"]/scale)
            return lo*scale, hi*scale
        at = c["at"]/scale
        contours = part.section(axis, at)
        if kind == "occupied":
            val = occupied(contours, parts[1].section(axis, at)["outer"])
        elif "region" in c:
            box = region(c, scale)
            val = sum(in_region(loop, axis, at, box) for loop in contours[c["select"]])
        else:
            val = len(contours[c["select"]])
    return val, val


def decimal_interval(x):
    """Keep terminating rationals exact. Enclose others with decimal endpoints."""
    x = Q(x)
    d = x.denominator
    d >>= (d & -d).bit_length()-1
    while d % 5 == 0:
        d //= 5
    if d == 1:
        return x, x
    k = 10**max(60, 60+(x.denominator.bit_length()-abs(x.numerator).bit_length())//3)
    n = x*k // 1
    return Q(n, k), Q(n+1, k)


def section_extent(c, parts, scale, profiles):
    section = c["section"]
    plane, axis = "xyz".index(section["plane"]), "xyz".index(c["axis"])
    box = region(c, scale)
    key = tuple(parts), plane, axis, tuple(sorted(box.items()))
    if key not in profiles:
        profiles[key] = widest(parts, plane, axis, box)
    width, stations = profiles[key]
    if c["stat"] == "center_error":
        value, station = closest(stations, section["center"]/scale)
    else:
        value, station = width, lowest(stations)
    return value*scale, str(station*scale)


def result(c, current, first, default, inputs, profiles):
    row = {key: c[key] for key in COMMON}
    row.update(status="no_evidence", value=None, uncertainty=None, accepted=accepted(c)[0],
               reason=None)
    reference = first if c.get("against") == "initial" or c["units"] == "ratio" else None
    try:
        if c.get("against") == "input":
            obj = inputs[c["obj"]]
            row["input"] = dict(obj=c["obj"], **obj.file)
            obj.verify(c)
        delivery = "revised" if reference is not None and reference is not current else None
        parts = [current.part(name, delivery) for name in c["parts"]]
        factor = PER_METER.get(c["units"].removesuffix("3"), default)
        scale = Q(factor, current.grid)
        limits, outer = accepted(c, parts, scale)
        # A normalized integer accessor can also give a recurring allowance.
        reported = (decimal_interval(limits[0])[0],
                    None if limits[1] is None else decimal_interval(limits[1])[1])
        row["accepted"] = reported
        outer = (min(outer[0], reported[0]),
                 None if outer[1] is None else max(outer[1], reported[1]))
        if c.get("against") == "input":
            low, high = surface(c, parts, current, None, factor, [obj], limits, outer)
        elif "section" in c:
            low, row["station"] = section_extent(c, parts, scale, profiles)
            high = low
        elif "compare" in c:
            low, row["operands"] = compare_extents(c, parts, scale, factor)
            high = low
        else:
            low, high = measure(c, parts, current, reference, factor, limits, outer)
        within = limits[0] <= low and (limits[1] is None or high <= limits[1])
        low, high = decimal_interval(low)[0], decimal_interval(high)[1]
        row.update(value=(low+high)/2, uncertainty=(high-low)/2)
        if within:
            row["status"] = "pass"
        elif high < outer[0] or (outer[1] is not None and low > outer[1]):
            row["status"] = "fail"
        else:
            row["reason"] = "measurement interval straddles an acceptance limit"
    except EmptyMismatch as e:
        row.update(status="fail", reason=str(e))
    except Undefined as e:
        # Preserve the initial read error even if the revision also lacks the part.
        row["reason"] = reference.error if reference is not None and reference.error else str(e)
    except (ArithmeticError, RecursionError, MemoryError) as e:
        row["reason"] = f"could not bound measurement: {type(e).__name__}"
    return row


def phase(checks, current, first, default, inputs):
    profiles = {}
    rows = [result(c, current, first, default, inputs, profiles) for c in checks]
    counts = Counter(row["status"] for row in rows)
    return dict(file=current.file, accepted=all(not r["required"] or r["status"] == "pass"
                                               for r in rows),
                counts={s: counts[s] for s in ("pass", "fail", "no_evidence")},
                notes=sorted(current.notes), results=rows)


def grade(path, initial, revision=None, *, out=None):
    facts, doc, edits = read_checks(path)
    start, rev = doc["initial"], doc["revision"]
    # Replacing by name can put the replacements in a different order.
    records = start + rev["replace"] + rev["preserve"]
    inputs = read_inputs(path, records, out)
    # Resolve the assignment's complete name set in both files, even for a single phase.
    names = {name for c in records for name in c["parts"]}
    # Count and ratio checks inherit the assignment's length unit, defaulting to mm.
    default = PER_METER["mm"]
    for c in records:
        if c["units"] not in ("count", "ratio"):
            default = PER_METER[c["units"].removesuffix("3")]
            break
    first = Delivery(initial, names)
    document = dict(grader=VERSION, checks=facts, initial=phase(start, first, first, default, inputs),
                    revision=None, intentional=doc["intentional"])
    if revision is not None:
        document["revision"] = phase(edits, Delivery(revision, names), first, default, inputs)
    return document


def encode(value):
    """Emit JSON numbers directly so an exact inclusive limit survives serialization."""
    if isinstance(value, dict):
        return "{" + ",".join(json.dumps(k) + ":" + encode(v) for k, v in value.items()) + "}"
    if isinstance(value, (list, tuple)):
        return "[" + ",".join(map(encode, value)) + "]"
    if isinstance(value, Q):
        if value.denominator == 1:
            return str(value.numerator)
        digits = value.denominator.bit_length()
        n = str(abs(value.numerator)*10**digits // value.denominator).zfill(digits+1)
        return ("-" if value < 0 else "") + n[:-digits] + "." + n[-digits:].rstrip("0")
    return json.dumps(value, allow_nan=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("checks", help="assignment checks.json")
    parser.add_argument("--initial", required=True, help="first delivery GLB")
    parser.add_argument("--revision", help="also grade this revision GLB")
    parser.add_argument("--out", type=Path, help="atomically replace this file instead of stdout")
    args = parser.parse_args()
    # A delivery and its checks are evidence. Never let the report replace one.
    for given in (args.checks, args.initial, args.revision):
        if given and args.out and args.out.exists() and Path(given).exists() \
                and os.path.samefile(given, args.out):
            parser.error(f"--out would replace the input {given}")
    try:
        data = encode(grade(args.checks, args.initial, args.revision, out=args.out)) + "\n"
        if args.out is None:
            sys.stdout.write(data)
        else:
            temp = tempfile.NamedTemporaryFile(dir=args.out.parent, delete=False)
            try:
                with temp:
                    temp.write(data.encode("utf-8"))
                os.replace(temp.name, args.out)
            finally:
                Path(temp.name).unlink(missing_ok=True)
    except (OSError, ValueError, TypeError, KeyError, IndexError, AttributeError,
            ArithmeticError, RecursionError) as exc:
        parser.error(f"cannot grade {args.checks}: {exc}")


if __name__ == "__main__":
    main()
