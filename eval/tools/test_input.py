"""Pinned OBJ evidence and output protection on generated deliveries."""

import hashlib
import io
import json
import os
import sys
from contextlib import redirect_stderr
from unittest.mock import patch

import obj
from grade import main
from test_grade import GradeCase, Writer, between, box, check, checks, join
from test_measurements import blocks, model


SHEET = (b"# sheet in cm\n\no Surface\nv 0.0 0 +0\nv 25 0 0\nv 25 25 0\nv 0 25 0\n"
         b"f 1 2 3 # first\no Second\nf 1 3 4\n")


def pin(raw=SHEET):
    return hashlib.sha256(raw).hexdigest()


def comparison(**fields):
    item = check("surface_error", 0, "Sail", against="input", units="cm",
                 obj="sheet.obj", sha256=pin())
    return dict(between(item, 0, 0), **fields)


def sail(shift=0):
    # Reverse both triangle winding and diagonal. Split the primitive and
    # duplicate shared vertices, as at a normal seam.
    w = Writer()
    points = [(0,0,shift), (.25,0,shift), (.25,.25,shift), (0,.25,shift)]
    w.add("Sail", (points, [(3,2,1), (3,1,0)]), index=None, split=True)
    return w.binary()


class Supplied(GradeCase):
    def setUp(self):
        super().setUp()
        self.obj = self.path.with_name("sheet.obj")
        self.obj.write_bytes(SHEET)

    def test_raw_and_normalized_evidence(self):
        for raw in (SHEET, SHEET.replace(b"\n", b"\r\n")):
            self.obj.write_bytes(raw)
            with patch.object(obj, "triangles", wraps=obj.triangles) as parse:
                doc = self.run_grade(checks([comparison()]), sail(), sail())
                parse.assert_called_once()
            for phase in ("initial", "revision"):
                row = doc[phase]["results"][0]
                self.assertEqual((row["status"], row["value"]), ("pass", 0))
                self.assertEqual(row["input"], dict(obj="sheet.obj", bytes=len(raw),
                                 sha256=pin(raw), normalized_sha256=pin(), notes=[]))

    def test_translation_and_clipping(self):
        for ratio, status in ((.9,"pass"), (1,"pass"), (1.1,"fail")):
            row = self.assert_rows(sail(ratio*.25/2**22), [comparison()], [status])[0]
            self.assertEqual(row["accepted"], [-25/2**22, 25/2**22])
            self.assertAlmostEqual(row["value"], ratio*25/2**22)
        self.assert_rows(sail(), [comparison(region={"x":[1,7], "y":[5,None]})])
        rows = self.assert_rows(sail(.001), [
            comparison(name="one", region={"z":[None,0]}),
            comparison(name="both", region={"z":[None,-1]})], ["fail","pass"])
        self.assertIn("only one", rows[0]["reason"])
        self.assertEqual(rows[1]["value"], 0)

    def test_allowance_uses_delivery_only_before_clipping(self):
        raw = SHEET + b"v 1000.5 0 0\nv 1001 0 0\nv 1000.5 1 0\nf 5 6 7\n"
        self.obj.write_bytes(raw)
        item = comparison(sha256=pin(raw), region={"x":[0,5], "y":[0,5]})
        for ratio, status in ((.9,"pass"), (1.1,"fail")):
            row = self.assert_rows(sail(ratio*.25/2**22), [item], [status])[0]
            self.assertEqual(row["accepted"], [-25/2**22, 25/2**22])

    def test_unreadable_reference(self):
        read = obj.Path.read_bytes

        def denied(path):
            if path.name == self.obj.name:
                raise PermissionError("access denied")
            return read(path)

        with patch.object(obj.Path, "read_bytes", denied):
            rows = self.assert_rows(sail(), [comparison(), check("shells", 1, "Sail")],
                                    ["no_evidence","pass"])
            self.assertIn("sheet.obj: access denied", rows[0]["reason"])

    def test_local_reference_errors_and_independent_revision(self):
        other = self.obj.with_name("other.obj")
        other.write_bytes(SHEET)
        items = [comparison(), comparison(name="other", obj=other.name), check("shells",1,"Sail")]
        preserve = check("surface_error", 0, "Sail", name="same", against="initial")
        for raw in (None, SHEET+b"\n", SHEET.replace(b"\n",b"\r")):
            if raw is None:
                self.obj.unlink()
            else:
                self.obj.write_bytes(raw)
            doc = self.run_grade(checks(items,[preserve]), b"bad GLB", sail())
            rows = doc["revision"]["results"]
            self.assertEqual([r["status"] for r in rows],
                             ["no_evidence","pass","pass","no_evidence"])
            self.assertIn("sheet.obj", rows[0]["reason"])
            self.assertEqual(rows[0]["input"]["sha256"], pin(raw) if raw else None)
            if raw:
                self.assertIn("sha256", rows[0]["reason"])
            self.assertIn("GLB", rows[-1]["reason"])
        self.obj.write_bytes(SHEET)
        self.assert_rows(sail(), [comparison(name="wrong", sha256="0"*64), comparison()],
                         ["no_evidence","pass"])
        self.assert_rows(model(Other=box()), [comparison()], ["no_evidence"])

    def test_obj_subset(self):
        for raw in [b"", b"\xff", b"o only\n", b"v 0 0 0\nf 1 1 1\n"] + [
            SHEET + suffix for suffix in (
                b"f 0 1 2", b"f -1 1 2", b"f 1 2 5", b"f 1/1 2 3", b"f 1 2 3 4",
                b"v 0 1", b"v 0 1 2 3", b"v 0 inf 0", b"v NaN 0 1", b"v 1/3 0 0",
                b"vt 1 2", b"mtllib other.mtl", b"l 1 2")]:
            with self.subTest(raw=raw):
                self.obj.write_bytes(raw)
                rows = self.assert_rows(sail(), [comparison(sha256=pin(raw)),
                                        check("shells", 1, "Sail")], ["no_evidence","pass"])
                self.assertIn("sheet.obj", rows[0]["reason"])
        raw = SHEET+b"v .025 0 0\nf 1 2 5\nf 2 2 3\n"
        self.obj.write_bytes(raw)
        row = self.assert_rows(sail(), [comparison(sha256=pin(raw))])[0]
        self.assertEqual(len(set(row["input"]["notes"])), 2)

    def test_only_line_feeds_end_lines(self):
        # Text after a Unicode separator or a form feed stays in its comment.
        for mark in ("\u2028", "\x85", "\f"):
            raw = f"# caf\u00e9{mark}v 9 9 9\n".encode() + SHEET.replace(b" ", b" \t")
            for data in (raw, raw.replace(b"\n", b"\r\n")):
                with self.subTest(data=data):
                    self.obj.write_bytes(data)
                    self.assert_rows(sail(), [comparison(sha256=pin(raw))], ["pass"])
        for raw in (b"# note\r"+SHEET, SHEET.replace(b"\n", b"\r"), b"v\x0b0 0 0\n"+SHEET):
            with self.subTest(raw=raw):
                self.obj.write_bytes(raw)
                row = self.assert_rows(sail(), [comparison(sha256=pin(raw))], ["no_evidence"])[0]
                self.assertIn("sheet.obj: line 1", row["reason"])

    def test_rejected_checks(self):
        invalid = [comparison(obj=name) for name in (
            "", None, ".obj", "../x.obj", "a/b.obj", "./x.obj", "..\\x.obj", "/x.obj",
            "A:x.obj", "x:stream.obj", "NUL.obj", "x.obj ", "file.stl", "x\0.obj")]
        invalid += [comparison(sha256=value) for value in (
            "", 1, "z"*64, "a"*63, "f"*65, pin().upper())]
        invalid += [comparison(parts=["A","B"]), comparison(units="ratio"),
                    comparison(units="count"), comparison(min=-.1), comparison(max=.1),
                    comparison(plane="x", at=1), comparison(region={"x":[1,-1]}),
                    comparison(against="mirror", parts=["A","B"], plane="x", at=0),
                    check("surface_error", 0, against="input", obj="sheet.obj", sha256=pin()),
                    check("extent", 1, axis="x", stat="max", against="input")]
        for key in ("obj", "sha256"):
            item = comparison()
            del item[key]
            invalid.append(item)
        for item in invalid:
            with self.subTest(item=item), self.assertRaises(ValueError):
                self.run_grade(checks([item]), sail())
        with self.assertRaises(ValueError):
            self.run_grade(checks([], [comparison(against="initial")]), sail())

    def refused(self, out, message):
        args = ["grade.py", str(self.path), "--initial", str(self.a), "--out", str(out)]
        with patch.object(sys, "argv", args), redirect_stderr(io.StringIO()) as err:
            with self.assertRaises(SystemExit) as raised:
                main()
        self.assertEqual(raised.exception.code, 2)
        self.assertIn(message, err.getvalue())

    def test_output_aliases_even_when_missing(self):
        # A revision-only reference is protected even when grading just the first file.
        self.run_grade(checks([], [comparison()]), sail())
        self.refused(self.obj, "would replace the input")
        alias = self.obj.with_name("alias")
        alias.hardlink_to(self.obj)
        self.refused(alias, "would replace the input")
        self.assertEqual(alias.read_bytes(), SHEET)
        self.obj.unlink()
        self.refused(self.obj, "would replace the input")
        if os.name == "nt":
            self.refused(str(self.obj) + ".", "would replace the input")
            # One folder has several spellings, on either side of the comparison.
            long = "\\\\?\\" + str(self.obj.resolve())
            self.refused(long, "would replace the input")
            self.refused(str(self.obj).upper(), "would replace the input")
            self.path = type(self.path)(long).with_name(self.path.name)
            self.refused(self.obj, "would replace the input")
        self.assertFalse(self.obj.exists())
        self.obj.mkdir()
        self.refused(alias, "sibling")

    def test_link_outside_checks_folder(self):
        folder = self.obj.parent / "nested"
        folder.mkdir()
        self.path = folder / "checks.json"
        link = folder / "sheet.obj"
        try:
            link.symlink_to(self.obj)
        except OSError as exc:
            # Some Windows accounts lack the right to create symlinks. In
            # that case exercise the same decisions with resolved paths.
            if getattr(exc, "winerror", None) != 1314:
                raise
            resolve = obj.Path.resolve
            target = self.obj
            with patch.object(obj.Path, "resolve",
                              lambda p: target if p.name == link.name else resolve(p)):
                with self.assertRaisesRegex(ValueError, "sibling"):
                    self.run_grade(checks([comparison()]), sail())
                target = folder / "sheet.data"
                self.refused(target, "would replace the input")
            return
        with self.assertRaisesRegex(ValueError, "sibling"):
            self.run_grade(checks([comparison()]), sail())
        link.unlink()
        target = folder / "sheet.data"
        link.symlink_to(target)
        self.refused(target, "would replace the input")


def stamp(dash, notch):
    if notch:
        # 5 by 3.6 removes the same 18 square mm as a 6 by 6 diagonal.
        stock = blocks([-20,-15,20], [-10,-6.4,10], [0,6], lambda x,y,z: x or y)
    else:
        outline = [(-14,-10), (20,-10), (20,10), (-20,10), (-20,-4)]
        points = [(x,y,z) for z in (0,6) for x,y in outline]
        faces = [(k+1,k+i,k+(i+1)%5) for k in (0,5) for i in (2,3,4)]
        for i in range(5):
            j = (i+1)%5
            faces.extend([(i,j,i+5), (j,j+5,i+5)])
        stock = points, faces[::-1]
    pads = [box((x-2,-y,6), (x+2,y,8)) for x,y in [(-10,2),(0,6 if dash else 2),(10,2)]]
    return model(Stock=stock, Code=join(*pads))


class Stamp(GradeCase):
    def test_notch_and_alternate_triangulation(self):
        for notch in (False, True):
            doc = self.run_grade("measured-code-stamp", stamp(False,notch), stamp(True,notch))
            for phase in ("initial","revision"):
                rows = doc[phase]["results"]
                self.assertEqual([r["name"] for r in rows if r["status"] != "pass"],
                                 ["supplied stock"] if notch else [])
                if notch:
                    row = next(r for r in rows if r["name"] == "supplied stock")
                    self.assertEqual(row["status"], "fail")
                    self.assertGreater(row["value"]-row["uncertainty"], 1.69)
