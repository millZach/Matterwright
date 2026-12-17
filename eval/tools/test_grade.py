"""Closed-form grading cases. Every binary fixture is built here, in memory."""

import hashlib
import json
import math
import random
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np

from grade import encode, grade

TOOLS = Path(__file__).resolve().parent


def glb(doc, data=b""):
    def chunk(tag, raw):
        return struct.pack("<I4s", len(raw), tag) + raw

    text = json.dumps(doc).encode()
    body = chunk(b"JSON", text + b" "*(-len(text) % 4))
    if data:
        body += chunk(b"BIN\0", bytes(data) + b"\0"*(-len(data) % 4))
    return struct.pack("<4sII", b"glTF", 2, len(body)+12) + body


class Writer:
    def __init__(self):
        self.doc = dict(asset={"version": "2.0"}, scenes=[{"nodes": []}], nodes=[],
                        meshes=[], accessors=[], bufferViews=[])
        self.data = bytearray()

    def view(self, data, **fields):
        self.data.extend(b"\0"*(-len(self.data) % 4))
        views = self.doc["bufferViews"]
        views.append(dict(buffer=0, byteOffset=len(self.data), byteLength=len(data), **fields))
        self.data.extend(data)
        return len(views)-1

    def accessor(self, raw, kind, size, shape, **fields):
        index = len(self.doc["accessors"])
        self.doc["accessors"].append(dict(bufferView=self.view(raw), count=size,
                                          componentType=kind, type=shape, **fields))
        return index

    def add(self, name, shape, *, mesh=None, index=5125, mode=4, split=False, **node):
        points, faces = shape
        points = np.asarray(points, dtype="<f4")[:, [0, 2, 1]].copy()
        points[:, 2] *= -1
        ids = np.asarray(faces).ravel()
        if index is None:
            points = points[ids]
        pos = self.accessor(points.tobytes(), 5126, len(points), "VEC3",
                            min=points.min(axis=0).tolist(), max=points.max(axis=0).tolist())
        prims = []
        for group in np.split(ids, 2) if split else [ids]:
            prim = dict(attributes={"POSITION": pos}, mode=mode)
            if index is not None:
                data = group.astype({5121: "u1", 5123: "<u2", 5125: "<u4"}[index])
                prim["indices"] = self.accessor(data.tobytes(), index, len(data), "SCALAR")
            prims.append(prim)
        doc = self.doc
        doc["meshes"].append(dict(name=mesh or name, primitives=prims))
        return self.node(name, mesh=len(doc["meshes"])-1, **node)

    def node(self, name, **node):
        i = len(self.doc["nodes"])
        self.doc["nodes"].append(dict(name=name, **node))
        self.doc["scenes"][0]["nodes"].append(i)
        return i

    def binary(self):
        self.doc["buffers"] = [{"byteLength": len(self.data)}]
        return glb(self.doc, self.data)


def scene(**objects):
    w = Writer()
    for name, shape in objects.items():
        w.add(name, shape)
    return w.binary()


def box(lo=(0, 0, 0), hi=(1, 1, 1)):
    a, b, c = lo
    x, y, z = hi
    return ([(a,b,c), (x,b,c), (x,y,c), (a,y,c), (a,b,z), (x,b,z), (x,y,z), (a,y,z)],
            [(0,2,1), (0,3,2), (4,5,6), (4,6,7), (0,1,5), (0,5,4),
             (1,2,6), (1,6,5), (2,3,7), (2,7,6), (3,0,4), (3,4,7)])


def join(*shapes):
    vertices, triangles = [], []
    for points, faces in shapes:
        triangles.extend(tuple(i + len(vertices) for i in f) for f in faces)
        vertices.extend(points)
    return vertices, triangles


def tube():
    # Square annulus of outer side 6 and inner side 4, extruded from -1 to 1.
    points = [(x*r, y*r, z) for z in (-1, 1) for r in (3, 2)
              for x, y in [(-1,-1), (1,-1), (1,1), (-1,1)]]
    faces = []
    for start, end in [(0, 8), (8, 12), (12, 4), (4, 0)]:
        for i in range(4):
            j = (i+1) % 4
            faces.extend([(start+i, start+j, end+j), (start+i, end+j, end+i)])
    return points, faces


def check(kind, target, *parts, units=None, tolerance=0, name=None, **fields):
    if not units:
        units = {"volume": "mm3", "extent": "mm", "clearance": "mm",
                 "surface_error": "mm", "radial_error": "mm"}.get(kind, "count")
    return dict(name=name or kind, kind=kind, parts=parts or ["A"], units=units,
                target=target, tolerance=tolerance, required=True, source="test", **fields)


def checks(items, preserve=(), replace=()):
    return dict(initial=items, revision=dict(request="edit", replace=replace,
                                             preserve=preserve), intentional=["keep"])


class Cases(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.path, self.a, self.b = (root / s for s in ["checks.json", "a.glb", "b.glb"])

    def run_grade(self, data, first, revision=None):
        if isinstance(data, str):
            path = TOOLS.parent / "dev" / data / "checks.json"
        else:
            self.path.write_text(json.dumps(data), encoding="utf-8")
            path = self.path
        self.a.write_bytes(first)
        if revision is not None:
            self.b.write_bytes(revision)
        return json.loads(encode(grade(path, self.a, self.b if revision is not None else None)))

    def assert_rows(self, first, items, statuses=None):
        phase = self.run_grade(checks(items), first)["initial"]
        rows = phase["results"]
        self.assertEqual([r["status"] for r in rows], statuses or ["pass"]*len(items), rows)
        return rows

    def test_exact_closed_shells(self):
        a = join(box(), box((.25,)*3, (.75,)*3))
        self.assert_rows(scene(A=a), [check("volume", 1125000000), check("boundaries", 0),
                                      check("shells", 2), check("contacts", 1)])
        shell = box((1024, 1024, -1024), (1025, 1026, -1021))
        self.assert_rows(scene(A=shell), [check("volume", 6000000, units="cm3"),
                                          check("extent", -1021000, axis="z", stat="max")])

    def test_ring_and_gap(self):
        self.assert_rows(scene(A=tube(), B=box((-1,)*3, (1,)*3)), [
            check("clearance", 1000, "A", "B"), check("contacts", 0, "A", "B"),
            check("occupied", 1, "A", "B", plane="z", at=0),
            check("contours", 1, plane="z", at=1000, select="inner"),
            check("contours", 1, name="outer", plane="z", at=0, select="outer"),
            check("volume", 40000000000),
            check("radial_error", 500, plane="z", radius=2500, select="inner"),
            check("radial_error", 1000, plane="z", radius=4000, select="outer", name="wall")])

    def test_clearance_stats_and_crossing(self):
        b = join(box((2,0,0), (3,1,1)), box((4,0,0), (5,1,1)))
        self.assert_rows(scene(A=box(), B=b), [check("clearance", 1000, "A", "B"),
            check("clearance", 3000, "A", "B", name="every", stat="max")])
        for b in (box((.5,-1,.25), (.75,2,.5)), box((1,1,1), (2,2,2)),
                  box((.25,)*3, (.5,)*3)):
            self.assert_rows(scene(A=box(), B=b), [check("clearance", 0, "A", "B"),
                                                   check("contacts", 1, "A", "B")])

    def test_seams_and_split_edge(self):
        p, f = box()
        p.append((.5, 0, 0))
        f[0:1] = [(0,2,8), (8,2,1)]
        w = Writer()
        w.add("A", (p, f), index=None)
        self.assert_rows(w.binary(), [check("boundaries", 0), check("shells", 1),
                                       check("volume", 1000000000)])
        sheet = ([(0,0,0), (1,0,0), (1,1,0)], [(0,1,2)])
        near = ([(x,y,1e-10) for x,y,z in sheet[0]], sheet[1])
        self.assert_rows(scene(A=join(sheet, near)), [check("shells", 2), check("boundaries", 2)])
        fork = ([(0,0,0), (-1,0,0), (-1,-1,0)], [(0,1,2)])
        self.assert_rows(scene(A=join(sheet, fork)), [check("boundaries", 2)], ["no_evidence"])
        self.assert_rows(scene(A=sheet), [check("volume", 0)], ["no_evidence"])

    def test_vertex_touch(self):
        a = ([(0,0,0), (1,0,0), (0,1,0)], [(0,1,2)])
        b = ([(.5,0,0), (0,-1,0), (1,-1,0)], [(0,1,2)])
        self.assert_rows(scene(A=join(a, b)), [check("boundaries", 2)], ["no_evidence"])
        tangent = join(box(), box((1,1,1), (2,2,2)))
        self.assert_rows(scene(A=tangent), [check("contacts", 1), check("shells", 2),
                                            check("boundaries", 0)], ["pass","pass","no_evidence"])

    def test_strict_occupancy_and_sections(self):
        for plugs, expected in [(box((0,0,-1), (2,1,1)), 0),
                                (join(box(), box((-1,-1,-1), (-.5,-.5,1))), 0),
                                (box((-1,-1,-1), (1,1,1)), 1)]:
            self.assert_rows(scene(A=tube(), B=plugs),
                             [check("occupied", expected, "A", "B", at=0, plane="z")])
        # A second solid fills the hole only across an interior band.
        full = join(tube(), box((-2.5,-2.5,-.25), (2.5,2.5,.25)))
        self.assert_rows(scene(A=full), [
            check("contours", 0, plane="z", at=250, select="inner"),
            check("contours", 1, name="outside", plane="z", at=500, select="inner"),
            check("radial_error", 500, plane="z", radius=2500, select="inner")],
            ["pass", "pass", "no_evidence"])

    def test_world_transforms_and_roots(self):
        w = Writer()
        w.add("Child", box(), mesh="Cube", translation=[0, 2, 0])
        w.node("Parent", mesh=0, children=[0], scale=[-1,2,3], translation=[1,0,0])
        w.node("Matrix", mesh=0, matrix=[-1,0,0,0, 0,2,0,0, 0,0,3,0, 1,4,0,1])
        w.doc["scenes"] = [{"nodes": [0]}, {"nodes": [1,2]}]
        w.doc["scene"] = 1
        self.assert_rows(w.binary(), [check("extent", 0, "Child", axis="x", stat="min"),
            check("extent", 2000, "Parent", axis="z", stat="max", name="own"),
            check("extent", 4000, "Child", axis="z", stat="min", name="nested"),
            check("volume", 6000000000, "Matrix"), check("volume", 6000000000, "Child", name="v"),
            check("clearance", 0, "Child", "Matrix")])
        self.assert_rows(w.binary(), [check("shells", 2, "Cube")])
        self.assert_rows(w.binary(), [check("shells", 1, "Cube"), check("volume", 1, "Parent")],
                         ["no_evidence"]*2)
        w.node("Parent")
        w.doc["scenes"][1]["nodes"].append(3)
        self.assert_rows(w.binary(), [check("shells", 1, "Parent"), check("volume", 1, "X")],
                         ["no_evidence"]*2)

    def test_rotation_and_matrix(self):
        w = Writer()
        w.add("A", box(), rotation=[0, 0, 1, 0], scale=[2, 3, 4], translation=[1,2,3])
        w.node("B", mesh=0, matrix=[-2,0,0,0, 0,-3,0,0, 0,0,4,0, 1,2,3,1])
        self.assert_rows(w.binary(), [check("extent", -1000, "A", axis="x", stat="min"),
            check("extent", -3000, "B", axis="y", stat="min", name="y"),
            check("surface_error", 0, "A", "B", against="mirror", plane="z", at=500)])

    def test_strip_fan_and_index_types(self):
        for mode, ids in [(5, [0,1,3,2]), (6, [0,1,2,3])]:
            for index in (None, 5121, 5123, 5125):
                w = Writer()
                w.add("A", (box()[0][:4], ids), index=index, mode=mode)
                w.add("Square", (box()[0][:4], [(0,1,2), (0,2,3)]))
                self.assert_rows(w.binary(), [check("boundaries", 1), check("shells", 1),
                    check("extent", 1000, axis="y", stat="span"),
                    check("surface_error", 0, "A", "Square", against="mirror", plane="z", at=0)])

    def test_rotation_length_and_normalization(self):
        items = [check("extent", 1000, axis="x", stat="span"), check("volume", 10**9)]
        for rotation in ([0,0,0,0], [0,0,2,0], [0,0,.99499,0], [0,0,1.00501,0],
                         [0,0,float("nan"),1], [0,0,0,float("inf")]):
            with self.subTest(rotation=rotation):
                w = Writer()
                w.add("A", box(), rotation=rotation)
                w.node("B", mesh=0)
                rows = self.assert_rows(w.binary(), items + [check("shells", 1, "B")],
                                        ["no_evidence", "no_evidence", "pass"])
                for row in rows[:2]:
                    self.assertIn("transform", row["reason"])
                    self.assertIn("rotation", row["reason"])
        for rotation in ([0,0,.995,0], [0,0,1.005,0], [0,0,.707,.707]):
            w = Writer()
            w.add("A", box(), rotation=rotation)
            self.assert_rows(w.binary(), items + [
                check("extent", -1000, axis="x", stat="min", name="rotated")])

    def test_integer_fields(self):
        w = Writer()
        w.add("A", box())
        items = [check("extent", 1000, axis="x", stat="span"), check("volume", 10**9),
                 check("shells", 1)]
        w.doc["accessors"][0]["count"] = 8.0
        self.assert_rows(w.binary(), items)
        self.assert_rows(w.binary().replace(b'"count": 8.0', b'"count": 8e0'), items)
        w.doc["accessors"][0]["count"] = 8
        w.doc["scene"] = 0.0
        self.assert_rows(w.binary(), items)
        w.doc["nodes"][0]["mesh"] = 0.0
        self.assert_rows(w.binary(), items)
        for invalid in (False, .5, -1):
            w.doc["scene"] = invalid
            row = self.assert_rows(w.binary(), items[:1], ["no_evidence"])[0]
            self.assertIn("scene", row["reason"])

    def test_reader_field_types(self):
        w = Writer()
        w.add("A", box())
        w.doc["extensionsRequired"] = ["KHR_mesh_quantization"]
        data = b"".join(struct.pack("<3h2x", x, z, -y) for x,y,z in box()[0])
        acc = w.doc["accessors"][0]
        acc.update(bufferView=w.view(data, byteStride=8), componentType=5122, normalized=False)
        items = [check("extent", 1000, axis="x", stat="span")]
        self.assert_rows(w.binary(), items)
        prim = w.doc["meshes"][0]["primitives"][0]
        for obj, key, value in [
            (acc, "normalized", "false"), (w.doc["accessors"][1], "normalized", 0),
            (acc, "componentType", "5122"), (acc, "type", []), (acc, "sparse", []),
            (prim, "attributes", []), (prim, "targets", {}), (prim, "indices", True),
            (w.doc["nodes"][0], "name", None), (w.doc["nodes"][0], "scale", [1,True,1]),
            (w.doc["nodes"][0], "children", {}), (w.doc, "extensionsRequired", ""),
            (w.doc, "animations", False), (w.doc, "scenes", {}), (w.doc, "asset", "2.0"),
        ]:
            with self.subTest(key=key, value=value):
                original = obj.copy()
                obj[key] = value
                raw = w.binary()
                obj.clear()
                obj.update(original)
                row = self.assert_rows(raw, items, ["no_evidence"])[0]
                self.assertIn(key, row["reason"])

    def test_quantized_interleaved_sparse(self):
        for kind, code, limit in [(5120, "b", 127), (5121, "B", 255),
                                  (5122, "h", 32767), (5123, "H", 65535)]:
            w = Writer()
            w.add("A", box())
            w.doc["extensionsRequired"] = ["KHR_mesh_quantization"]
            packed = struct.Struct("<4x3" + code)
            stride = (packed.size+3)//4*4
            data = b"".join(packed.pack(x*limit,z*limit,y*limit).ljust(stride, b"\0")
                            for x,y,z in box()[0])
            data = data[stride:2*stride] + data[stride:]  # Sparse replacement restores vertex 0.
            accessor = w.doc["accessors"][0]
            accessor.update(componentType=kind, normalized=True, byteOffset=4,
                            bufferView=w.view(data, byteStride=stride))
            accessor["sparse"] = dict(count=1, indices=dict(bufferView=w.view(b"\0"),
                                                            componentType=5121),
                                      values=dict(bufferView=w.view(struct.pack("<3"+code,0,0,0))))
            self.assert_rows(w.binary(), [check("volume", 1000000000)])

    def test_fractional_allowance(self):
        w = Writer()
        w.add("A", box())
        view = w.view(bytes(v for point in box()[0] for v in point))
        w.doc["accessors"][0].update(bufferView=view, componentType=5121, normalized=True)
        item = check("extent", 0, axis="x", stat="min")
        del item["target"], item["tolerance"]
        item.update(min=0, max=0)
        row = self.assert_rows(w.binary(), [item])[0]
        self.assertEqual(row["accepted"][1], 1000/255/2**22)

    def test_bad_files_and_ignored_inputs(self):
        w = Writer()
        w.add("A", box())
        data = w.binary()
        bad = [b"", b"junk"+data[4:], data[:-1]]
        for ext in ("KHR_draco_mesh_compression", "EXT_meshopt_compression"):
            w.doc["extensionsRequired"] = [ext]
            bad.append(w.binary())
        del w.doc["extensionsRequired"]
        w.doc["buffers"][0]["uri"] = "external.bin"
        bad.append(glb(w.doc, w.data))
        w.doc["meshes"][0]["primitives"][0]["mode"] = 1
        bad.append(w.binary())
        w.doc["meshes"][0]["primitives"][0]["mode"] = 4
        w.data[:4] = struct.pack("<f", float("nan"))
        bad.append(w.binary())
        for raw in bad:
            rows = self.assert_rows(raw, [check("shells", 1)], ["no_evidence"])
            self.assertTrue(rows[0]["reason"])
        w = Writer()
        w.add("A", box(), skin="unread")
        w.doc["animations"] = [{}]
        prims = w.doc["meshes"][0]["primitives"]
        prims[0]["targets"] = [{}]
        prims.append(dict(prims[0], mode=0))
        phase = self.run_grade(checks([check("shells", 1)]), w.binary())["initial"]
        self.assertTrue(phase["accepted"])
        self.assertEqual(len(phase["notes"]), 4)

    def test_allowance_and_cap(self):
        def ranges(x):
            records = []
            for i, distance in enumerate([.0002, .0003]):
                c = check("extent", 0, axis="x", stat="max", name=str(i))
                del c["target"], c["tolerance"]
                c.update(min=x+distance, max=x+1)
                records.append(c)
            return records

        self.assert_rows(scene(A=box()), ranges(1000), ["pass", "fail"])
        w = Writer()
        w.add("A", box(), translation=[10000,0,0])
        far = ranges(10001000)[0]
        far["min"] = 10001000.018
        row = self.assert_rows(w.binary(), [far], ["fail"])[0]
        self.assertAlmostEqual(far["min"] - row["accepted"][0], .01*math.sqrt(3))
        w = Writer()
        w.add("A", box((10000,0,0), (10001,1,1)), translation=[-10000,0,0])
        rows = self.assert_rows(w.binary(), ranges(1000))
        self.assertAlmostEqual(rows[0]["accepted"][1], 1001+.01*math.sqrt(3))

    def test_shared_position_allowance(self):
        w = Writer()
        points, faces = join(box(), box((1000,0,0), (1001,1,1)))
        w.add("A", (points, faces[:12]))
        w.add("B", (points, faces[12:]))
        w.doc["meshes"][1]["primitives"][0]["attributes"]["POSITION"] = 0
        limit = check("extent", 0, axis="x", stat="max")
        del limit["target"], limit["tolerance"]
        limit.update(min=1000.01, max=1001)
        items = [limit, check("extent", 1001000, "B", axis="x", stat="max", name="far")]
        row = self.assert_rows(w.binary(), items, ["fail", "pass"])[0]
        self.assertEqual(row["accepted"][0], 1000.01 - 1000/2**22)
        # Equal and opposite translations still contribute to the stored peak.
        parent = w.node("Parent", translation=[-1000,0,0], children=[0])
        root = w.node("Root", translation=[1000,0,0], children=[parent])
        w.doc["scenes"][0]["nodes"] = [root, 1]
        self.assert_rows(w.binary(), items)

    def test_radial_between_vertices_and_at_event(self):
        items = [check("radial_error", 0, name=str(i), tolerance=t, select="outer",
                       plane="x", radius=1250) for i,t in enumerate([250, 249.999999, 250.000001])]
        self.assert_rows(scene(A=box((-1,)*3, (1,)*3)), items, ["pass","fail","pass"])
        # No section in the open interval between the two objects.
        parts = join(box(), box((2,0,0), (3,1,1)))
        self.assert_rows(scene(A=parts), items[:1], ["no_evidence"])
        # A closed octahedron, with a true section exactly at the middle level.
        octa = ([(1,0,0), (0,1,0), (-1,0,0), (0,-1,0), (0,0,1), (0,0,-1)],
                [(i,(i+1)%4,k) for i in range(4) for k in (4,5)])
        self.assert_rows(scene(A=octa), [check("contours", 1, at=0, plane="y", select="outer"),
            check("contours", 0, name="tip", at=1000, plane="z", select="outer"),
            check("radial_error", 1000, plane="z", select="outer", radius=1000)])

    def test_surface_bounds_and_retriangulation(self):
        a = (box()[0][:4], [(0,1,2), (0,2,3)])
        b = (a[0], [(0,1,3), (1,2,3)])
        c = check("surface_error", 0, against="initial")
        result = self.run_grade(checks([], [c]), scene(A=a), scene(A=b))
        self.assertTrue(result["revision"]["accepted"], result)
        # Removing an interior square leaves all original vertices on the sheet.
        ring = (a[0] + [(x,y,0) for x,y in [(.25,.25), (.75,.25), (.75,.75), (.25,.75)]],
                [(i,(i+1)%4,4+i) for i in range(4)]
                + [(4+i,(i+1)%4,4+(i+1)%4) for i in range(4)])
        for tol, expected in [(249.99999, "fail"), (250.00001, "pass"), (250, "pass")]:
            c["tolerance"] = tol
            r = self.run_grade(checks([], [c]), scene(A=a), scene(A=ring))["revision"]
            row = r["results"][0]
            self.assertEqual(row["status"], expected, row)
            self.assertLessEqual(abs(250-row["value"]), row["uncertainty"]+1e-10)

    def test_region_ratio_and_preservation(self):
        items = [check("extent", 250, stat="span", axis="x", region={"x":[0,250]})]
        after = [check("extent", 125, axis="z", stat="max", against="initial"),
                 check("surface_error", 0, tolerance=.042, against="initial", units="ratio")]
        after[0]["name"] = "change"
        first = scene(A=box((0,0,0), (1,2,2)))
        changed = scene(A=box((0,0,.125), (1,2,2.125)))
        doc = self.run_grade(checks(items, after), first, changed)
        self.assertTrue(doc["revision"]["accepted"], doc)
        self.assertAlmostEqual(doc["revision"]["results"][-1]["value"], 1/24)
        c = check("surface_error", 0, against="initial", region={"z":[None,0]})
        for other, expected in [(first, "pass"), (changed, "fail")]:
            row = self.run_grade(checks([], [c]), first, other)["revision"]["results"][0]
            self.assertEqual(row["status"], expected)
        c["region"] = {"y":[None,-2]}
        self.assertTrue(self.run_grade(checks([], [c]), first, changed)["revision"]["accepted"])

    def test_mirror_revision_uses_initial_diagonal(self):
        # A and B initially span a 2 x 2 x 1 box. Only B moves in the revision.
        def build(offset):
            w = Writer()
            w.add("A", box((-1,0,0), (0,2,1)))
            w.add("B", box((0,0,0), (1,2,1)), translation=[offset,0,0])
            return w.binary()

        mirror = check("surface_error", 0, "A", "B", units="ratio", against="mirror",
                       plane="x", at=0, tolerance=.042)
        doc = self.run_grade(checks([mirror]), build(0), build(.125))
        self.assertEqual(doc["initial"]["results"][0]["value"], 0)
        self.assertAlmostEqual(doc["revision"]["results"][0]["value"], 1/24)
        self.assertTrue(doc["revision"]["accepted"])

    def test_order_independence(self):
        data = checks([check("shells", 1), check("boundaries", 0),
                       check("volume", 1000000000), check("clearance", 1000, "A", "B"),
                       check("contours", 1, select="outer", plane="z", at=500)],
                      [check("surface_error", 1000, "A", "B", against="initial")])
        rng = random.Random(14)

        def build(shuffle, offset):
            w = Writer()
            for name, x in [("A",offset), ("B",offset+2)]:
                p, f = box((x,0,0), (x+1,1,1))
                if shuffle:
                    order = list(range(len(p)))
                    rng.shuffle(order)
                    p = [p[i] for i in order]
                    f = [tuple(order.index(i) for i in face) for face in f]
                    rng.shuffle(f)
                w.add(name, (p,f), split=shuffle, index=5123 if shuffle else 5125)
            return w.binary()

        docs = []
        for shuffle in (False, True):
            d = self.run_grade(data, build(shuffle, 0), build(shuffle, 1))
            for phase in ["initial", "revision"]:
                self.assertTrue(d[phase]["accepted"], d)
                del d[phase]["file"]
            docs.append(d)
        self.assertEqual(*docs)

    def test_assignments(self):
        def poppy(high, base=0):
            points = [(x,y,z) for y in (0,24,48) for x,z in
                      [(-12,base), (0,0), (12,high if y==48 else 0)]]
            faces = [(i,i+1,i+4) for i in (0,1,3,4)] + [(i,i+4,i+3) for i in (0,1,3,4)]
            w = Writer()
            w.add("Petal", (points,faces), scale=[.001]*3)
            return w.binary()

        def hush(echo=.5, last=4):
            shapes = [box((i,0,echo), (i+.25,.25,echo+.25)) for i in (1,2,3,last)]
            return scene(Jaw=box((0,0,-1), (5,1,0)), Echoes=join(*shapes))

        for task, a, b, bad, disturbed, defects, protected in [
            ("organic-poppy", poppy(9), poppy(16), poppy(10), poppy(16,1),
             {"right curl"}, {"basal half", "left side"}),
            ("invented-hushmark", hush(), hush(), hush(0), hush(last=5),
             {"touching pairs"}, {"stone and sounds"})]:
            doc = self.run_grade(task, a, b)
            self.assertTrue(doc["initial"]["accepted"], doc)
            self.assertTrue(doc["revision"]["accepted"], doc)
            for phase, expected in [(self.run_grade(task, bad)["initial"], defects),
                                    (self.run_grade(task, a, disturbed)["revision"], protected)]:
                self.assertFalse(phase["accepted"])
                self.assertFalse(phase["counts"]["no_evidence"], phase)
                self.assertEqual({r["name"] for r in phase["results"] if r["status"] == "fail"},
                                 expected)

    def run_cli(self, *args):
        return subprocess.run([sys.executable, str(TOOLS/"grade.py"), str(self.path),
                               "--initial", str(self.a), *args], capture_output=True,
                              text=True, timeout=30)

    def test_unreadable_delivery_in_either_phase(self):
        mirror = check("surface_error", 0, "A", "B", against="mirror", plane="y", at=500)
        change = check("extent", 0, against="initial", axis="x", stat="span")
        del change["target"], change["tolerance"]
        change.update(min=0, max=1)
        dependent = [
            dict(mirror, name="ratio", units="ratio"),
            check("surface_error", 0, against="initial", name="preserved"),
            change,
            check("extent", 0, "Missing", against="initial", axis="x", stat="max", name="absent")]
        data = checks([mirror, check("shells", 1)], dependent)
        self.path.write_text(json.dumps(data), encoding="utf-8")
        raw = scene(A=box(), B=box())
        for bad in ("initial", "revision"):
            self.a.write_bytes(raw[:-1] if bad == "initial" else raw)
            self.b.write_bytes(raw[:-1] if bad == "revision" else raw)
            result = self.run_cli("--revision", str(self.b))
            self.assertEqual((result.returncode, result.stderr), (0, ""))
            doc = json.loads(result.stdout)
            for phase in ("initial", "revision"):
                for row in doc[phase]["results"]:
                    if phase == bad or row["name"] in {c["name"] for c in dependent}:
                        self.assertEqual(row["status"], "no_evidence", row)
                        self.assertIn("header", row["reason"])
                        if bad == "initial" and row["name"] == "extent":
                            self.assertEqual(row["accepted"][0], -1000/2**22)
                    else:
                        self.assertEqual(row["status"], "pass", row)

    def test_cli(self):
        for raw in ["", "{}", '{"initial":NaN}', json.dumps(checks([{"kind":"extra"}]))]:
            self.path.write_text(raw, encoding="utf-8")
            result = self.run_cli()
            self.assertEqual((result.returncode, result.stdout), (2, ""))
            self.assertNotIn("Traceback", result.stderr)
        c = check("boundaries", 1)
        c["required"] = False
        self.path.write_text(json.dumps(checks([c])), encoding="utf-8")
        result = self.run_cli()
        self.assertEqual(result.returncode, 0)
        self.assertIsNone(json.loads(result.stdout)["initial"]["file"]["sha256"])
        raw = scene(A=box())
        self.a.write_bytes(raw)
        self.b.write_text("old", encoding="utf-8")
        done = self.run_cli("--out", str(self.b))
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "", ""))
        doc = json.loads(self.b.read_bytes())
        self.assertIsNone(doc["revision"])
        self.assertEqual(doc["intentional"], ["keep"])
        self.assertEqual(doc["initial"]["file"]["sha256"], hashlib.sha256(raw).hexdigest())
        self.assertTrue(doc["initial"]["accepted"])
        self.assertEqual(doc["initial"]["counts"]["fail"], 1)
        self.assertEqual(set(self.path.parent.iterdir()), {self.a, self.b, self.path})
        kept = self.path.read_bytes()
        for given in (self.a, self.path):
            refused = self.run_cli("--out", str(given))
            self.assertEqual((refused.returncode, refused.stdout), (2, ""))
            self.assertIn("would replace the input", refused.stderr)
        self.assertEqual((self.a.read_bytes(), self.path.read_bytes()), (raw, kept))


if __name__ == "__main__":
    unittest.main()
