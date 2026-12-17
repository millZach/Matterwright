"""Mutate scratch copies so a broken check cannot certify itself."""

import hashlib
import re
import shutil
import tempfile
import unittest
from fractions import Fraction as Q
from pathlib import Path

from glb import parse
from grade import encode
from verify_targets import DEV, sentences, verify


class Targets(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.dev = shutil.copytree(DEV, Path(scratch.name) / "dev")

    def mutate(self, task, phase, name, update, error=None):
        path = self.dev / task / "checks.json"
        raw = path.read_bytes()
        doc = parse(raw)
        rows = doc["initial"] if phase == "initial" else doc["revision"][phase]
        row = next(r for r in rows if r["name"] == name)
        update(row)
        path.write_text(encode(doc), encoding="utf-8")
        try:
            if error is None:
                self.assertEqual(verify(self.dev), 9)
            else:
                prefix = "initial" if phase == "initial" else "revision"
                pattern = rf"{task} {prefix}.*{re.escape(name)} .*{error}"
                with self.assertRaisesRegex(ValueError, pattern):
                    verify(self.dev)
        finally:
            path.write_bytes(raw)

    def test_whole_sentences(self):
        self.assertEqual(sentences("  Use blank.obj. Gap 0.10 mm! Is it clear?\n\nLast line"),
                         {"Use blank.obj.", "Gap 0.10 mm!", "Is it clear?", "Last line"})
        for phase, name in (("initial", "running gap"), ("replace", "running gap"),
                            ("preserve", "same guide")):
            self.mutate("measured-locator", phase, name,
                        lambda r: r.update(source=r["source"][4:]), "source")
        self.mutate("measured-code-stamp", "initial", "blank volume",
                    lambda r: r.update(source="Finish a little inspection stamp using the attached blank.obj."))

    def test_perimeter_intersections(self):
        def change(**fields):
            return lambda r: r.update(fields)
        task = "measured-code-stamp"
        for cut, target, error in [(-8,-15,"target"), (-8,-16,None), (-10,-14,None),
                                   (-4,-20,None), (-11,-14,"region")]:
            self.mutate(task, "initial", "clipped edge",
                        change(region={"y":[None,cut]}, target=target), error)
        for field, value in (("region", {"y":[None,-9],"x":[None,0]}), ("region", {"x":[None,-9]}),
                             ("region", {"y":[-10,-9]}), ("region", {"y":[None,None]}),
                             ("axis", "z"), ("stat", "max"), ("parts", ["Code"])):
            self.mutate(task, "initial", "clipped edge", change(**{field:value}), field)

    def test_reviewed_tolerances(self):
        # A change smaller than a double's ULP at the nominal fit must still be caught.
        for path in DEV.glob("*/checks.json"):
            doc = parse(path.read_bytes())
            for phase in ("initial", "replace", "preserve"):
                rows = doc["initial"] if phase == "initial" else doc["revision"][phase]
                for row in rows:
                    if "tolerance" in row:
                        with self.subTest(task=path.parent.name, phase=phase, name=row["name"]):
                            self.mutate(path.parent.name, phase, row["name"],
                                        lambda r: r.update(tolerance=r["tolerance"]+Q(1,10**25)),
                                        "tolerance")

    def test_exact_limits(self):
        for phase in ("initial", "replace"):
            for name in ("pin roundness and position", "running gap"):
                self.mutate("measured-locator", phase, name,
                            lambda r: r.update(target=r["target"]+Q(1,10**25)), "target")
        for task, name in (("invented-thunder-comb", "air gap"),
                           ("measured-code-stamp", "supplied stock"),
                           ("invented-undercity", "street"), ("invented-undercity", "dream street")):
            for field, delta in (("min",-1), ("max",1)):
                self.mutate(task, "initial", name,
                            lambda r: r.update({field:r[field]+Q(delta,10**25)}), field)

            def swap_form(r):
                low, high = r.pop("min"), r.pop("max")
                r.update(target=Q(low+high,2), tolerance=Q(high-low,2))

            self.mutate(task, "initial", name, swap_form, "min")
        self.mutate("invented-thunder-comb", "initial", "through passages",
                    lambda r: r.update(max=6), "max")
        self.mutate("organic-poppy", "initial", "Petal shells",
                    lambda r: r.update(target=Q(3,2)), "target")

    def test_supplied_stock(self):
        task = "measured-code-stamp"
        for field, value in (("sha256", "f"*64), ("obj", "different.obj"),
                             ("parts", ["Code"]), ("region", {"y":[0,None]}),
                             ("required", False)):
            self.mutate(task, "initial", "supplied stock", lambda r: r.update({field:value}), field)
        self.mutate(task, "preserve", "blank unchanged", lambda r: r.update(target=.001), "target")
        path = self.dev / task / "blank.obj"
        raw = path.read_bytes().replace(b"\r\n", b"\n")
        for sep in (b"\n", b"\r\n"):
            path.write_bytes(raw.replace(b"\n", sep))
            self.assertEqual(verify(self.dev), 9)
        path.write_bytes(raw + b"\n")
        with self.assertRaisesRegex(ValueError, "initial supplied stock sha256"):
            verify(self.dev)

    def test_seats_in_both_phases(self):
        def remove_plane(row):
            for key in ("plane", "at", "coverage"):
                del row[key]

        for task, name, alternate in [
            ("measured-code-stamp", "seated footprints", "patch"),
            ("invented-undercity", "joined foundations", "footprint"),
        ]:
            path = self.dev / task / "checks.json"
            doc = parse(path.read_bytes())
            seat = next(r for r in doc["initial"] if r["name"] == name)
            doc["revision"]["replace"].append(seat)
            path.write_text(encode(doc), encoding="utf-8")
            for phase in ("initial", "replace"):
                for field, value in (("parts", seat["parts"][::-1]), ("coverage", alternate),
                                     ("plane", "y"), ("at", seat["at"] + Q(1,10**25)),
                                     ("target", 2), ("required", False)):
                    self.mutate(task, phase, name, lambda r: r.update({field:value}), field)
                self.mutate(task, phase, name, remove_plane, "plane")

    def test_seat_height_tracks_the_input(self):
        # Translate the scratch blank and its dimensional targets by one mm.
        folder = self.dev / "measured-code-stamp"
        obj = folder / "blank.obj"
        lines = obj.read_text(encoding="utf-8").splitlines()
        for i, line in enumerate(lines):
            if line.startswith("v "):
                xy, z = line.rsplit(" ", 1)
                lines[i] = f"{xy} {int(z)+1}"
        raw = ("\n".join(lines) + "\n").encode()
        obj.write_bytes(raw)
        path = folder / "checks.json"
        doc = parse(path.read_bytes())
        for row in doc["initial"]:
            if row["name"] == "supplied stock":
                row["sha256"] = hashlib.sha256(raw).hexdigest()
            if row.get("axis") == "z":
                row["target"] += 1
        path.write_text(encode(doc), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "initial seated footprints at"):
            verify(self.dev)
        self.mutate(folder.name, "initial", "seated footprints", lambda r: r.update(at=7))

    def test_paddle_selectors_and_replacement(self):
        task = "organic-manatee"
        for phase, name in (("initial","paddle width"), ("replace","paddle width"),
                            ("initial","paddle center")):
            for field, value in (("axis","z"), ("parts",["Tail"]), ("region",{"y":[46,None]}),
                                 ("target",1), ("required",False)):
                self.mutate(task, phase, name, lambda r: r.update({field:value}), field)
            self.mutate(task, phase, name, lambda r: r["section"].update(plane="z"), "section")
            if name == "paddle width":
                self.mutate(task, phase, name, lambda r: r.pop("section"), "section")
            else:
                self.mutate(task, phase, name, lambda r: r["section"].update(center=1), "section")
        path = self.dev / task / "checks.json"
        doc = parse(path.read_bytes())
        first = {r["name"]:r for r in doc["initial"]}
        for rows in ([], [*doc["revision"]["replace"], first["paddle center"]]):
            doc["revision"]["replace"] = rows
            path.write_text(encode(doc), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "revision.replace paddle width name"):
                verify(self.dev)

    def test_all_pad_regions_and_dash_exception(self):
        task = "measured-code-stamp"
        for side in ("left", "middle", "right"):
            for axis in "xyz":
                for stat in ("min", "max"):
                    self.mutate(task, "initial", f"{side} {axis} {stat}",
                                lambda r: r["region"].update(y=[0,None]), "region")
            if side != "middle":
                self.mutate(task, "preserve", side+" pad",
                            lambda r: r["region"].update(x=[None,-4]), "region")
        for stat in ("min", "max"):
            self.mutate(task, "replace", "middle y "+stat,
                        lambda r: r["region"].update(x=[-4,5]), "region")
        path = self.dev / task / "checks.json"
        doc = parse(path.read_bytes())
        doc["intentional"].pop()
        path.write_text(encode(doc), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "dash intentional"):
            verify(self.dev)

    def test_assignment_selectors(self):
        for task, phase, name, field, value in [
            ("measured-code-stamp", "initial", "right z min", "axis", "x"),
            ("measured-code-stamp", "initial", "left y max", "stat", "min"),
            ("measured-code-stamp", "preserve", "right pad", "parts", ["Stock"]),
            ("measured-choir-steps", "replace", "rear tread minimum", "region", {"y":[81,119]}),
            ("organic-molar", "initial", "positive outline", "plane", "y"),
            ("organic-molar", "initial", "negative outline", "region", {"x":[None,-1]}),
            ("organic-molar", "initial", "solid sections", "select", "outer"),
            ("organic-molar", "initial", "divider below fork", "compare", {"op":"lt","value":-7}),
            ("invented-undercity", "initial", "east peak outside tower", "compare",
             {"op":"gt","stat":"max"}),
            ("invented-hushmark", "initial", "sounds above stone bottom", "compare",
             {"op":"gt","stat":"min"}),
            ("invented-thunder-comb", "initial", "through passages", "required", False),
        ]:
            self.mutate(task, phase, name, lambda r: r.update({field:value}), field)
