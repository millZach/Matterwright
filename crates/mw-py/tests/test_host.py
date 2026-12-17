"""Exercise the installed wheel, including both recipe front ends in fresh stores."""

import inspect
import json
import re
import runpy
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import matterwright as mw
from matterwright import _native

EXAMPLES = Path(__file__).resolve().parents[3] / "examples"


def check(part, kind, value, units="", **fields):
    return {
        "name": f"{part} {kind}",
        "part": part,
        "measure": {"kind": kind, **fields},
        "target": {"value": value, "tolerance": 0},
        "units": units,
        "required": True,
    }


class Host(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.store = self.root / "project"
        self.scene = mw.Scene(project=self.store)

    def test_every_catalog_operation_and_printed_call(self):
        catalog = json.loads(_native.catalog())
        mesh = self.scene.box()
        arguments = {
            "scene": self.scene,
            "mesh": mesh,
            "more": [mesh],
            "Text": "x_max",
            "Float": 0.5,
            "Integer": 1,
            "Boolean": True,
            "Vec3": [1, 0, 0],
            "Points": [[0, 0, 0], [1, 0, 0], [1, 1, 0]],
            "Faces": [[0, 1, 2]],
        }
        printed = {}
        for line in mw.reference().splitlines():
            if line.startswith("scene.") and "  # v" in line:
                printed[line[6:].split("(")[0]] = line
        self.assertEqual(printed.keys(), catalog.keys())
        for name, op in catalog.items():
            with self.subTest(name=name):
                method = getattr(self.scene, name)
                self.assertTrue(callable(method))
                if op["inputs"]:
                    self.assertTrue(callable(getattr(mesh, name)))
                self.assertIn(f"# v{op['version']} ", printed[name])
                self.assertIsInstance(eval(printed[name], arguments), mw.Node)
                for param in op["params"]:
                    key = param["name"]
                    field = inspect.signature(method).parameters["from_" if key == "from" else key]
                    self.assertEqual(field.kind, inspect.Parameter.KEYWORD_ONLY)
                    self.assertEqual(field.annotation, param["kind"])
                    default = param["default"]
                    self.assertEqual(
                        field.default, inspect.Parameter.empty if default is None else default
                    )

    def test_reference_command_and_exact_worked_output(self):
        text = mw.reference()
        printed = subprocess.check_output(
            [sys.executable, "-m", "matterwright", "reference"], cwd=self.root
        )
        self.assertEqual(printed, text.encode())
        self.assertFalse((self.root / ".matterwright").exists())
        example, expected = text.split("\nWorked example\n")[1].split("\nOutput\n")
        actual = subprocess.check_output([sys.executable, "-c", example], cwd=self.root, text=True)
        self.assertEqual(actual, expected)
        engine = _native.Engine(self.store)
        shared = json.loads(engine.handle('{"request":"reference"}'))["result"]["text"]
        self.assertEqual(
            text.split("\nChecks\n")[1].split("\nWorked example")[0],
            shared.split("\nChecks\n")[1].split("\nWorked exchange")[0],
        )

    def test_twins(self):
        for path in EXAMPLES.glob("*.mw"):
            with self.subTest(script=path.name):
                script_store = self.root / path.stem
                engine = _native.Engine(script_store)
                request = {"request": "run", "script": path.read_text(encoding="utf-8")}
                response = json.loads(engine.handle(json.dumps(request)))
                self.assertTrue(response["ok"], response)
                result = response["result"]
                script = mw.revision(result["revision"], project=script_store)
                build = runpy.run_path(str(path.with_suffix(".py")))["build"]
                python = build(self.store).run()
                self.assertEqual(python.parts, result["parts"])
                checks = [
                    check(name, "face_count", part["measurements"]["face_count"])
                    for name, part in result["parts"].items()
                ]
                for left, right in [
                    (python.describe(), script.describe()),
                    (python.check(checks), script.check(checks)),
                ]:
                    self.assertEqual(left.pop("revision"), python.id)
                    self.assertEqual(right.pop("revision"), script.id)
                    self.assertEqual(left, right)

    def test_revision_journey(self):
        s = self.scene
        body = s.box(size=[2, 4, 6])
        s.part("body", body)
        s.part("fixed", s.grid())
        first = s.run(parts=["body"], stats=True)
        self.assertEqual(list(first.parts), ["body"])
        self.assertEqual(first.parts["body"]["measurements"]["volume"], 48)
        self.assertEqual(first.stats["computed"], 1)
        self.assertIn("fixed", first.show()["parts"])
        s.part("body", body.translate(offset=[0, 0, 3]))
        edited = s.run(parent=first)
        self.assertIsNone(edited.stats)
        rev = mw.revision(edited.id[:10], project=self.store)
        self.assertEqual(rev.id, edited.id)
        self.assertEqual(rev.show()["parent"], first.id)
        desc = rev.describe(parts=["body"], pair_budget=1000)["parts"]
        self.assertEqual(list(desc), ["body"])
        self.assertEqual(desc["body"]["self_intersection"]["status"], "checked")
        region = {"kind": "group", "name": "z_max"}
        comparison = rev.compare(before=first.id, region=region, samples=32)
        self.assertIn("body", comparison["changed"])
        self.assertIn("fixed", comparison["identical"])
        checks = [
            check("body", "change_maximum", 3, "m", other="before:body", samples=64),
            check("body", "face_count", 7),
        ]
        findings = rev.check(checks, before=first)["checks"]
        self.assertEqual([c["status"] for c in findings], ["pass", "fail"])
        png = self.root / "review.png"
        sheet = rev.sheet(png, before=first.id, options={"threads": 1, "pass": {"kind": "parts"}})
        self.assertEqual(sheet["before"], first.id)
        self.assertEqual(sheet["file"]["bytes"], png.stat().st_size)
        self.assertEqual(png.read_bytes()[:8], b"\x89PNG\r\n\x1a\n")

    def test_glb_and_stored_arrays_round_trip(self):
        s = self.scene
        s.part("orb", s.sphere())
        glb = self.root / "orb.glb"
        exported = s.run().export(glb, meters_per_unit=1, smooth_angle_degrees=45)
        self.assertTrue(exported["verification"]["matches"])
        self.assertEqual(glb.read_bytes()[:4], b"glTF")
        imported = mw.import_file(glb, project=self.store, format="glb")
        self.assertEqual(imported["file"], exported["file"])
        original = mw.revision(imported["revision"], project=self.store).show()
        self.assertEqual(original["inputs"], {"source": exported["file"]["digest"]})
        literals = {
            key: json.loads(value)
            for key, value in re.findall(
                r'(faces|vertices)=(\{"literal":"[0-9a-f]{64}"\})', imported["script"]
            )
        }
        twin = mw.Scene(project=self.store, units=imported["units"])
        twin.inputs.update(original["inputs"])
        twin.part("orb", twin.mesh(**literals))
        rebuilt = twin.run()
        saved = rebuilt.show()
        self.assertEqual(saved["parts"], original["parts"])
        self.assertEqual(saved["inputs"], original["inputs"])
        with self.assertRaisesRegex(mw.Error, "holds input 'source'"):
            rebuilt.export(glb)

    def test_open_asymmetric_and_separate(self):
        s = self.scene
        points = [[-1, 0, 0], [2, 0, 0], [1, 3, 2]]
        s.part("wing", s.mesh(vertices=points, faces=[[0, 1, 2]]))
        points[1][0] = 0
        cube = s.box()
        s.part("pair", cube.join(cube.translate(offset=[5, 1, 0])))
        parts = s.run().describe()["parts"]
        self.assertFalse(parts["wing"]["closed"])
        self.assertIsNone(parts["wing"]["volume"])
        self.assertEqual(parts["wing"]["bounds"], {"min": [-1, 0, 0], "max": [2, 3, 2]})
        self.assertEqual(parts["pair"]["shell_count"], 2)
        self.assertEqual(parts["pair"]["volume"], 2)

    def test_arguments_fail_at_call(self):
        s = self.scene
        cube = s.box()
        for call, reason in [
            (lambda: s.cylinder(heigth=3), "cylinder.*heigth.*height"),
            (lambda: cube.rotate(angel=30), "rotate.*angel.*angle"),
            (lambda: s.mesh(vertices=[]), "mesh.*missing.*faces"),
            (lambda: s.mesh(vertices=[], faces=[[True]]), "mesh.*faces.*faces"),
            (lambda: s.sphere(rings=2.0), "sphere.*rings.*integer"),
            (lambda: s.cylinder(caps=1), "cylinder.*caps.*boolean"),
            (lambda: s.grid(width=float("inf")), "grid.*width.*float"),
            (lambda: s.box(size=[1, 2]), "box.*size.*vec3"),
            (lambda: s.extrude(profile=[[1, 2, False]]), "extrude.*profile.*points"),
            (lambda: cube.select(group="a\n"), "select.*group.*text"),
            (lambda: cube.difference(), "difference.*at least 2"),
            (lambda: s.box([1, 2, 3]), "box.*positional"),
        ]:
            with self.subTest(reason=reason), self.assertRaisesRegex(mw.Error, reason):
                call()
        s.part("a", cube.select(group="top", from_="z_max"))
        s.part("b", cube.select(group="top", **{"from": "z_max"}))
        parts = s.run().parts
        self.assertEqual(parts["a"], parts["b"])

    def test_diagnostics_and_recovery(self):
        s = self.scene
        line = sys._getframe().f_lineno + 1
        bad = s.box().rotate(axis=[0, 0, 0], angle=90)
        s.part("lever", bad.translate())
        with self.assertRaises(mw.Error) as failed:
            s.run(stats=True)
        error = failed.exception
        self.assertEqual(error.location, f"{Path(__file__).name}:{line}")
        self.assertEqual(error.operation, "rotate")
        self.assertEqual(error.parts, ["lever"])
        self.assertIn(error.location, error.message)
        self.assertRegex(str(error), "rotate.*lever.*axis")
        self.assertEqual(error.stats["operations"][-1]["source"], "failed")
        s.part("lever", s.box())
        rev = s.run()
        with self.assertRaisesRegex(mw.Error, "unknown revision"):
            mw.revision("badc0ffe", project=self.store)
        with self.assertRaisesRegex(mw.Error, "outside the project"):
            rev.export(self.store / "out.glb")
        self.assertEqual(rev.describe()["parts"]["lever"]["volume"], 1)

    def test_independent_scenes_and_helper_selection(self):
        other = mw.Scene(project=self.store, units="mm")
        with self.assertRaisesRegex(mw.Error, "this scene"):
            other.translate(self.scene.box())
        self.scene.part("a", self.scene.box())
        other.part("b", other.grid())
        a, b = self.scene.run(), other.run()
        self.assertEqual((a.units, list(a.parts)), ("m", ["a"]))
        self.assertEqual((b.units, list(b.parts)), ("mm", ["b"]))
        with self.assertRaisesRegex(mw.Error, "unit labels"):
            b.compare(a)
        remote = mw.revision(a.id, project=self.store, helper=self.root / "missing")
        self.assertEqual(remote.show(), a.show())
        with self.assertRaisesRegex(mw.Error, "cannot start helper"):
            remote.describe()
