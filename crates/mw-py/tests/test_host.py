"""Exercise the installed wheel, including both recipe front ends in fresh stores."""

import base64
import enum
import importlib
import inspect
import json
import re
import runpy
import subprocess
import sys
import unittest
from urllib.request import urlopen
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import matterwright as mw
from matterwright import _model, _native, _reference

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


class Half(float):
    pass


class Host(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.store = self.root / "project"
        self.scene = mw.Scene(project=self.store)

    def test_review_and_pins(self):
        self.scene.part("panel", self.scene.grid())
        rev = self.scene.run()
        review = rev.review()
        self.addCleanup(rev.review, stop=True)
        self.assertEqual(review["revision"], rev.id)
        self.assertEqual(rev.pins()["pins"], [])
        data = {
            "part": "panel", "point": [0, 0, 0], "normal": [0, 0, 1], "note": "Keep open",
            "camera": {"eye": [0, -1, 1], "target": [0, 0, 0], "up": [0, 0, 1],
                       "size": [300, 240], "vertical_fov_degrees": 30},
        }
        picture = base64.b64decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk"
            "+A8AAQUBAScY42YAAAAASUVORK5CYII="
        )
        body = json.dumps(data).encode() + b"\n" + picture
        with urlopen(review["url"] + "pin", body, timeout=5) as response:
            self.assertEqual(response.status, 200)
        pin, = rev.pins(wait_seconds=0)["pins"]
        self.assertEqual(pin["note"], "Keep open")
        self.assertEqual(pin["distance"], 0)
        self.assertEqual((self.store / pin["picture"]).read_bytes(), picture)
        with self.assertRaisesRegex(mw.Error, "wait"):
            rev.pins(wait_seconds=-1)
        self.assertTrue(rev.review(stop=True)["stopped"])

    def test_every_catalog_operation_and_printed_call(self):
        catalog = json.loads(_native.catalog())
        mesh = self.scene.box()
        self.scene.part("body", mesh)
        rev = self.scene.run()
        owners = {"mw": mw, "scene": self.scene, "rev": rev}
        arguments = {
            "scene": self.scene,
            "mesh": mesh,
            "more": [mesh],
            "name": "body",
            "node": mesh,
            "id_or_prefix": rev.id,
            "checks": [check("body", "face_count", 6)],
            "before": rev,
            "path": self.root / "body.glb",
            "Text": "x_max",
            "Float": 0.5,
            "Integer": 1,
            "Boolean": True,
            "Vec3": [1, 0, 0],
            "Points": [[0, 0, 0], [1, 0, 0], [1, 1, 0]],
            "Faces": [[0, 1, 2]],
        }
        printed = {}
        calls = []
        for line in mw.reference().split("\nWorked example\n")[0].splitlines():
            if line.startswith("scene.") and "  # v" in line:
                printed[line[6:].split("(")[0]] = line
            elif match := re.match(r"(?:\w+ = )?(mw|scene|rev)\.(\w+)\(([^)]*)\)", line):
                owner, method, args = match.groups()
                calls.append(f"{owner}.{method}")
                bind = inspect.signature(getattr(owners[owner], method)).bind
                eval(f"bind({args})", arguments, {"bind": bind})
        self.assertCountEqual(
            calls,
            [
                "mw.Scene", "scene.part", "mw.revision",
                "mw.reference", "scene.run", "rev.show", "rev.describe", "rev.check",
                "rev.sheet", "rev.review", "rev.pins", "rev.compare", "rev.export", "mw.import_file",
            ],
        )
        self.assertCountEqual(printed, map(_model.spelling, catalog))
        for name, op in catalog.items():
            with self.subTest(name=name):
                spelling = _model.spelling(name)
                method = getattr(self.scene, spelling)
                self.assertTrue(callable(method))
                if op["inputs"]:
                    self.assertTrue(callable(getattr(mesh, spelling)))
                self.assertIn(f"# v{op['version']} ", printed[spelling])
                self.assertIsInstance(eval(printed[spelling], arguments), mw.Node)
                for param in op["params"]:
                    key = _model.spelling(param["name"])
                    field = inspect.signature(method).parameters[key]
                    self.assertEqual(field.kind, inspect.Parameter.KEYWORD_ONLY)
                    self.assertEqual(field.annotation, param["kind"])
                    default = param["default"]
                    self.assertEqual(
                        field.default, inspect.Parameter.empty if default is None else default
                    )

    def test_catalog_collisions(self):
        catalog = json.loads(_native.catalog())
        names = ("run", "part", "units", "inputs", "class", "self", "more", "mesh1")
        for name in names:
            catalog[name] = dict(catalog["box"], name=name)
        catalog["press"] = dict(
            catalog["join"],
            name="press",
            params=[dict(catalog["box"]["params"][0], name=key) for key in names],
        )
        # Restore the module's original classes and catalog after exercising import.
        with (
            patch.dict(vars(_model)),
            patch.object(_native, "catalog", return_value=json.dumps(catalog)),
        ):
            importlib.reload(_model)
            scene = _model.Scene(project=self.store)
            scene.part("body", scene.box())
            self.assertEqual(scene.run().units, "m")
            self.assertEqual(scene.inputs, {})
            guide = mw.reference()
            keys = {name + "_": [1, 2, 3] for name in names}
            node = scene.box().press(**keys)
            self.assertEqual(scene._nodes[node._label]["params"].keys(), set(names))
            for name in names:
                with self.subTest(name=name):
                    self.assertIsInstance(getattr(scene, name + "_")(), _model.Node)
                    self.assertIn(name + "_", inspect.signature(scene.press).parameters)
                    self.assertIn(f"scene.{name}_(", guide)
                    self.assertIn(f"{name}_=[", guide)
                    self.assertIn(f"{name}_ for {name}", guide)

    def test_reference_command_and_exact_worked_output(self):
        text = mw.reference()
        self.assertIn("? means optional", text)
        self.assertIn('mw.revision(result["revision"], project=...)', text)
        self.assertIn("parts maps names to IDs", text)
        self.assertIn("describe() gives measurements", text)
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
        lines = shared.splitlines()
        first = lines.index("Worked exchange") + 2
        lines[first] = json.dumps({"request": "run", "script": "a=grid\npart mat=a"})
        changed = "\n".join(lines)
        with patch.object(_reference, "request", return_value={"text": changed}):
            self.assertIn('scene.part("mat", scene.grid())', mw.reference())
        lines[first] = json.dumps({"request": "run", "script": 'a=grid\npart "red=box"=a'})
        with patch.object(_reference, "request", return_value={"text": "\n".join(lines)}):
            self.assertIn('scene.part("red=box", scene.grid())', mw.reference())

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
        reopened = mw.revision(imported["revision"], project=self.store)
        original = reopened.show()
        self.assertEqual(reopened.parts, original["parts"])
        self.assertGreater(reopened.describe()["parts"]["orb"]["face_count"], 0)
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

    def test_part_declared_once_per_run_attempt(self):
        s = self.scene
        s.part("mat", s.box())
        with self.assertRaisesRegex(mw.Error, "duplicate.*mat"):
            s.part("mat", s.grid())
        first = s.run()
        self.assertEqual(first.parts["mat"]["measurements"]["face_count"], 6)
        s.part("mat", s.grid())
        with self.assertRaisesRegex(mw.Error, "duplicate.*mat"):
            s.part("mat", s.box())
        edited = s.run(parent=first)
        self.assertEqual(edited.parts["mat"]["measurements"]["face_count"], 1)
        self.assertEqual(edited.show()["parent"], first.id)

    def test_part_name_parity(self):
        s = self.scene
        s.part("\x1c", s.box())
        script = {"request": "run", "script": 'x=box\npart "\\u001c"=x'}
        reply = json.loads(_native.Engine(self.store).handle(json.dumps(script)))
        rev = s.run()
        self.assertEqual(rev.parts, reply["result"]["parts"])
        self.assertIn("\x1c", mw.revision(rev.id, project=self.store).parts)
        s.part("", s.box())
        with self.assertRaisesRegex(mw.Error, "invalid output ''"):
            s.run()

    def test_bad_paths_and_recovery(self):
        s = self.scene
        s.part("mat", s.grid())
        rev = s.run()
        for method, call in [
            ("export", lambda: rev.export(None)),
            ("sheet", lambda: rev.sheet(12)),
            ("import_file", lambda: mw.import_file([], project=self.store)),
            ("export", lambda: rev.export(b"file.glb")),
        ]:
            with self.subTest(method=method), self.assertRaisesRegex(mw.Error, f"{method}.*path"):
                call()
            self.assertEqual(rev.show()["revision"], rev.id)

    def test_text_limits_at_run(self):
        for value, reason in [("a\n", "control character"), ("x" * 257, "256 UTF-8 bytes")]:
            with self.subTest(reason=reason):
                s = mw.Scene(project=self.store)
                line = sys._getframe().f_lineno + 1
                node = s.box().select(group=value)
                s.part("mat", node)
                with self.assertRaisesRegex(mw.Error, f"select.*mat.*group.*{reason}") as failed:
                    s.run()
                self.assertIn(f"{Path(__file__).name}:{line}", str(failed.exception))

    def test_value_limits_at_run(self):
        for build, reason in [
            (lambda s: s.box(size=[1, 2]), "size.*length 3"),
            (lambda s: s.sphere(rings=2**63), "rings.*i64"),
            (lambda s: s.mesh(vertices=[], faces=[[-1]]), "faces.*u32"),
            (lambda s: s.mesh(vertices={"literal": "bad"}, faces=[]), "vertices.*64 hex"),
            (lambda s: s.grid(width=float("inf")), "run.*JSON"),
        ]:
            with self.subTest(reason=reason):
                s = mw.Scene(project=self.store)
                s.part("mat", build(s))
                with self.assertRaisesRegex(mw.Error, reason):
                    s.run()
        # The form of every recorded call is checked again, so a corrected part needs a new scene.
        s = mw.Scene(project=self.store)
        s.part("mat", s.box(size=[1, 2]))
        for _ in range(2):
            with self.assertRaisesRegex(mw.Error, "size.*length 3"):
                s.run()
            s.part("mat", s.box(size=[1, 2, 3]))
        fresh = mw.Scene(project=self.store)
        unused = fresh.box(size=[-1, 1, 1])
        fresh.part("mat", fresh.box(size=[1, 2, 3]))
        self.assertEqual(fresh.run().parts["mat"]["measurements"]["volume"], 6)
        # Only evaluation refuses a well-formed value, and only when a part needs the call.
        fresh.part("bad", unused)
        with self.assertRaisesRegex(mw.Error, "box.*bad"):
            fresh.run()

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
            (lambda: s.grid(width=True), "grid.*width.*float"),
            (lambda: s.box(size=[1, 2, "3"]), "box.*size.*vec3"),
            (lambda: s.extrude(profile=[[1, 2, False]]), "extrude.*profile.*points"),
            (lambda: cube.select(group=12), "select.*group.*text"),
            (lambda: s.part(12, cube), "part.*name.*str"),
            (lambda: cube.difference(), "difference.*at least 2"),
            (lambda: s.box([1, 2, 3]), "box.*positional"),
            (lambda: s.flip(_model.Node(s, "absent")), "flip.*node from this scene"),
        ]:
            with self.subTest(reason=reason), self.assertRaisesRegex(mw.Error, reason):
                call()
        s.part("a", cube.select(group="top", from_="z_max"))
        s.part("b", cube.select(group="top", **{"from": "z_max"}))
        # Subclasses of int and float are the kinds they extend. A Boolean is not an integer.
        s.part("c", s.sphere(rings=enum.IntEnum("Count", {"FOUR": 4}).FOUR, radius=Half(0.5)))
        s.part("d", s.sphere(rings=4, radius=0.5))
        parts = s.run().parts
        self.assertEqual(parts["a"], parts["b"])
        self.assertEqual(parts["c"], parts["d"])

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
