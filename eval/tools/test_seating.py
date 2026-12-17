"""Generated solids for the plane and coverage forms of contacts."""

from fractions import Fraction as Q
from itertools import combinations
from unittest.mock import patch

import seating
from test_grade import GradeCase, Writer, between, box, check, checks, join, scene, tube
from test_measurements import blocks, model


def seats(target=1, plane="z", at=0):
    return [check("contacts", target, "Plinth", "Bell", name=mode, plane=plane, at=at,
                  coverage=mode) for mode in ("patch", "footprint")]


def diagonal(shape):
    points, faces = shape
    return points, [(0,3,1), (1,3,2)] + faces[2:]


BASE = box((0,0,-1), (1,1,0))


def odd(x):
    return round(x*16) % 2


def rounded_face(ys, low, levels=(1,2)):
    # One float32 step below 1 m is 1/8 of the allowance for a two-meter model.
    # With the default levels the face at 1 m is the bottom, with (0,1) the top.
    grid = [i/16 for i in range(17)]
    points, faces = blocks(grid, ys, list(levels), lambda *cell: True)
    return [(x,y,1-2**-24 if z == 1 and low(x) else z) for x,y,z in points], faces


class Seating(GradeCase):
    def assert_partial_band_contact(self, raw, at=0):
        rows = self.assert_rows(raw, seats(at=at), ["no_evidence", "fail"])
        self.assertIsNone(rows[0]["value"])
        self.assertIn("within the allowance", rows[0]["reason"])
        self.assertIn("not flat over their part", rows[0]["reason"])
        self.assertEqual(rows[1]["value"], 0)

    def polygon_tests(self, raw, item):
        """Count the polygon tests one passing row spends."""
        spent = []
        spend = seating.Budget.spend

        def record(budget, n=1):
            spent.append(n)
            spend(budget, n)

        with patch.object(seating.Budget, "spend", record):
            self.assert_rows(raw, [item])
        return sum(spent)

    def test_opposing_diagonals_and_three_bounds(self):
        # The peak stays at one meter. Place the two faces independently.
        eps = 2**-22
        for a, b, status in [
            (0, .9, "pass"), (0, -.9, "pass"), (0, 1.1, "fail"), (0, -1.1, "fail"),
            (-.6, .6, "fail"), (.6, -.6, "fail"), (1.1, .9, "fail"), (.9, 1.1, "fail"),
            (1.1, 1.1, "fail"), (-1.1, -1.1, "fail"),
        ]:
            with self.subTest(a=a, b=b):
                w = Writer()
                w.add("Plinth", box((0,0,-.5), (1,1,0)), translation=[0,a*eps,0])
                w.add("Bell", diagonal(box(hi=(1,1,.5))), translation=[0,b*eps,0])
                rows = self.assert_rows(w.binary(), seats(), [status]*2)
                self.assertEqual([r["value"] for r in rows], [int(status == "pass")]*2)
        # Inclusive limit stored exactly in the position accessor.
        self.assert_rows(scene(Plinth=BASE, Bell=diagonal(box((0,0,eps)))), seats())

    def test_clearance_without_a_seat(self):
        # One sunken face, a tent touching at its tip, a ridge and its
        # reflection, and two pairs with only edge or corner contact.
        points, faces = box((0,0,.03))
        tent = (points + [(.5,.5,0)], [(i,8,(i+1)%4) for i in range(4)] + faces[2:])
        p, f = blocks([0,.5,1], [0,1], [0,1], lambda *cell: True)
        ridge = [(x,y,z or abs(x-.5)) for x,y,z in p]
        for lower, upper in [
            (BASE, box((0,0,-.01))), (BASE, tent),
            (([(x,y,-z) for x,y,z in ridge], f), (ridge,f)),
            (BASE, box((1,0,0), (2,1,1))), (BASE, box((1,1,0), (2,2,1))),
        ]:
            old = check("contacts", 1, "Plinth", "Bell")
            gap = check("clearance", 0, "Plinth", "Bell")
            self.assert_rows(model(Plinth=lower, Bell=upper), [old, gap, *seats()],
                             ["pass", "pass", "fail", "fail"])

    def test_extrapolate_flatness_and_test_separation_over_overlap(self):
        # Only the tiny strip is in the band. Its plane leaves that band at
        # the far edge, so partial coverage cannot settle the patch question.
        eps = 2**-22
        p, f = blocks([0,1/16,1], [0,1], [0,1], lambda *cell: True)
        slope = ([(x,y,z or x*8*eps) for x,y,z in p], f)
        self.assert_partial_band_contact(scene(Plinth=BASE, Bell=slope))
        self.assert_partial_band_contact(scene(Plinth=([(x,y,-z) for x,y,z in slope[0]], f),
                                               Bell=box()))
        # Each plane alone qualifies. The gap reaches twice its individual rise.
        p, f = box()
        for rise, status in ((eps/2, "pass"), (3*eps/4, "fail")):
            top = [(x,y,z or x*rise) for x,y,z in p]
            self.assert_rows(scene(Plinth=([(x,y,-z) for x,y,z in top], f), Bell=(top,f)),
                             seats(), [status]*2)

    def test_patch_has_no_area_threshold_or_outline_rule(self):
        points = [(x,y,z) for z in (0,1) for x,y in [(0,0),(1e-8,0),(0,2e-8)]]
        faces = [(0,1,2),(3,4,5),(0,1,4),(0,4,3),(1,2,5),(1,5,4),(2,0,3),(2,3,5)]
        ring, sides = tube()
        for p, f in [(points,faces), ([(x,y,z+1) for x,y,z in ring], sides)]:
            lower = ([(x,y,-z) for x,y,z in p], f[::-1])
            self.assert_rows(scene(Plinth=lower, Bell=(p,f)), seats())

    def test_whole_projection_including_interior(self):
        pad = blocks([-2,-.5,.5,2], [-2,-.5,.5,2], [0,1,2],
                     lambda x,y,z: z or x == y == 1)
        self.assert_rows(scene(Plinth=box((-3,-3,-1),(3,3,0)), Bell=pad),
                         seats(), ["pass","fail"])
        # All four corners are supported. The large central void remains.
        self.assert_rows(scene(Plinth=tube(), Bell=box((-3,-3,1),(3,3,2))),
                         seats(at=1000), ["pass","fail"])

    def test_square_expansion_and_irrational_cap(self):
        # Translate far enough that D / 100000 limits the export allowance.
        # D is just over sqrt(6) meters. Both in-plane offsets may use it.
        for offset, status in ((.000024, "pass"), (.000025, "fail")):
            w = Writer()
            w.add("Plinth", BASE, translation=[10000,0,0])
            w.add("Bell", box(), translation=[10000+offset,0,-offset])
            self.assert_rows(w.binary(), seats(), ["pass", status])
            w.doc["nodes"][1]["translation"] = [10000,offset,0]
            self.assert_rows(w.binary(), seats(), [status]*2)

    def test_multiple_supports_and_inclusive_expansion(self):
        # Two separate supports supply one seat. Their expanded edges meet
        # exactly across a two-allowance slot and leave a wider slot open.
        eps = 2**-22
        for half, status in ((eps, "pass"), (2*eps, "fail")):
            base = join(box((0,0,-1), (.5-half,1,0)), box((.5+half,0,-1), (1,1,0)))
            self.assert_rows(scene(Plinth=base, Bell=box()), seats(), ["pass",status])
        # The first part's maximum includes even a distant shell.
        high = join(BASE, box((2,0,-1), (3,1,.01)))
        self.assert_rows(scene(Plinth=high, Bell=box()), seats(), ["fail"]*2)

    def test_unresolved_expansion(self):
        w = Writer()
        w.add("Plinth", BASE, translation=[10000,0,0])
        w.add("Bell", box(), translation=[10000.000024,0,0])
        # Force a loose enclosure spanning the required lateral growth.
        with patch("grade.sqrt_bounds", side_effect=lambda x: (Q(0), Q(x+1))):
            rows = self.assert_rows(w.binary(), seats(), ["pass","no_evidence"])
            self.assertIn("unresolved seat expansion", rows[1]["reason"])

    def test_unresolved_expansion_in_the_patch_fallback(self):
        # No bottom face is flat over the shell, so patch needs full coverage
        # and meets the same undecided strip beyond the support's edge.
        grid = [i/16 for i in range(17)]
        p, f = blocks(grid, [0,1], [0,1], lambda *cell: True)
        w = Writer()
        w.add("Plinth", BASE, translation=[10000,0,0])
        w.add("Bell", ([(x,y,z or .00001*odd(x)) for x,y,z in p], f),
              translation=[10000.000024,0,0])
        self.assert_rows(w.binary(), seats())
        with patch("grade.sqrt_bounds", side_effect=lambda x: (Q(0), Q(x+1))):
            rows = self.assert_rows(w.binary(), seats(), ["no_evidence"]*2)
            self.assertTrue(all("unresolved seat expansion" in r["reason"] for r in rows))

    def test_axes_order_and_inherited_centimeters(self):
        for i, axis in enumerate("xyz"):
            lo, hi = [0]*3, [2]*3
            lo[i], hi[i] = 2, 4
            raw = model(.01, Plinth=box(hi=(2,2,2)), Bell=box(lo,hi))
            items = seats(plane=axis, at=2)
            cm = check("extent", 2, "Bell", axis=axis, stat="min", units="cm")
            self.assert_rows(raw, [*items, cm])
            self.assert_rows(raw, [dict(c, parts=["Bell","Plinth"]) for c in items] + [cm],
                             ["fail", "fail", "pass"])

    def test_shells_across_meshes_and_children(self):
        for lift, count in ((0,3), (.01,2)):
            pads = [box((i,0,lift if i==2 else 0),(i+1,1,1)) for i in (0,2,4)]
            base = box((0,0,-1),(5,1,0))
            self.assert_rows(model(Plinth=base, Bell=join(*pads)), seats(count))
            w = Writer()
            children = [w.add(str(i), diagonal(p) if i%2 else p, split=True)
                        for i, p in enumerate(pads)]
            w.doc["scenes"][0]["nodes"] = [w.node("Bell", children=children, scale=[.001]*3),
                                           w.add("Plinth", base, scale=[.001]*3)]
            rows = self.assert_rows(w.binary(), seats(count))
            self.assertEqual([r["value"] for r in rows], [count]*2)

    def test_dense_transformed_base(self):
        w = Writer()
        # The contact planes are independently meshed and transformed.
        for name, n, levels in (("Plinth", 16, [-1,0]), ("Bell", 15, [0,1])):
            xy = [i/n for i in range(n+1)]
            shape = blocks(xy, xy, levels, lambda *cell: True)
            w.add(name, shape, rotation=[0,.6,0,.8], scale=[.043,.012,.057],
                  translation=[.17,.04,-.32])
        self.assert_rows(w.binary(), seats(at=40))

    def test_rounded_columns_and_sliver(self):
        for ys in ([0,1], [i/16 for i in range(17)]):
            for low in (odd, lambda x: x == 1/16):
                raw = scene(Plinth=box(), Bell=rounded_face(ys, low))
                self.assert_rows(raw, seats(at=1000))
                # The same rounding on the first part's top under a plain box.
                raw = scene(Plinth=rounded_face(ys, low, (0,1)), Bell=box((0,0,1), (1,1,2)))
                self.assert_rows(raw, seats(at=1000))

    def test_tilted_storage_rounds_along_the_seat_axis(self):
        grid = [i/32 for i in range(33)]
        points, faces = blocks(grid, grid, [0,1], lambda *cell: True)
        for sign in (1, -1):
            tilted = [(x, .28*y-sign*.96*z, sign*.96*y+.28*z) for x,y,z in points]
            w = Writer()
            w.add("Plinth", BASE)
            w.add("Bell", (tilted, faces), rotation=[-.6*sign,0,0,.8])
            self.assert_rows(w.binary(), seats())

    def test_rounded_partial_contact(self):
        # Each triangle slopes by one step over 1/16 m. Extending its plane
        # to the more distant edge puts it outside the eight-step allowance.
        bell = rounded_face([i/16 for i in range(17)], odd)
        raw = scene(Plinth=box(hi=(.5,1,1)), Bell=bell)
        self.assert_partial_band_contact(raw, at=1000)

    def test_flat_patch_with_the_same_projection(self):
        # Two separate supports project to the same narrow strip. The
        # third sets the width over which the sloping plane leaves the band.
        eps = 2**-22
        p, f = box((0,0,-.5), (1/16,1,0))
        slope = ([(x,y,z if z else -eps*(.25+4*x)) for x,y,z in p], f)
        flat = box((0,0,-eps/8), (1/16,1,0))
        distant = box((.75,0,-1), (1,1,-.5))
        for first, second in ((slope,flat), (flat,slope)):
            raw = scene(Plinth=join(first, second, distant), Bell=box())
            self.assert_rows(raw, seats(), ["pass","fail"])

    def test_flat_pair_in_either_face_order(self):
        # The narrow strip rises within the band and is not flat over the
        # shell. The rest of the bottom is flat. Half of it has no support.
        eps = 2**-22
        p, f = blocks([0,1/16,1], [0,1], [0,1], lambda *cell: True)
        bell = [(x,y,z or 8*eps*min(x,1/16)) for x,y,z in p]
        for faces in (f, f[::-1]):
            raw = scene(Plinth=box((0,0,-1), (.5,1,0)), Bell=(bell,faces))
            self.assert_rows(raw, seats(), ["pass","fail"])

    def test_undecided_shell_withholds_the_count(self):
        # One pad is seated. The other touches within the allowance on a
        # strip that is not flat over it, so a patch count would be a guess.
        eps = 2**-22
        p, f = blocks([0,1/16,1], [0,1], [0,1], lambda *cell: True)
        slope = [(x,y,z or x*8*eps) for x,y,z in p], f
        pad = box((-1,0,0), (-.25,1,1))
        for pads in ((pad,slope), (slope,pad)):
            raw = scene(Plinth=box((-1,0,-1), (1,1,0)), Bell=join(*pads))
            rows = self.assert_rows(raw, seats(), ["no_evidence","pass"])
            self.assertIsNone(rows[0]["value"])
            self.assertIn("not flat over their part", rows[0]["reason"])
            self.assertEqual(rows[1]["value"], 1)

    def test_subdividing_a_tip_cannot_seat_it(self):
        points, faces = box((0,0,.5))
        points.append((.5,.5,0))
        coarse, fine = faces[2:], faces[2:]
        for i in range(4):
            x, y, _ = points[i]
            points.append((.5+(x-.5)*2**-22, .5+(y-.5)*2**-22, 2**-23))
            j = (i+1) % 4
            coarse.append((i,8,j))
            # Introduce a ring halfway through the allowance on the same slopes.
            fine.extend([(i,i+9,j), (i+9,j+9,j), (i+9,8,j+9)])
        self.assert_rows(scene(Plinth=BASE, Bell=(points[:9],coarse)), seats(), ["fail"]*2)
        self.assert_partial_band_contact(scene(Plinth=BASE, Bell=(points,fine)))

    def test_missing_solid_and_proof_limits(self):
        sheet = box()[0], box()[1][1:]
        for data in [scene(Plinth=BASE), scene(Plinth=sheet, Bell=box()),
                     scene(Plinth=box(), Bell=sheet)]:
            rows = self.assert_rows(data, seats(0), ["no_evidence"]*2)
            self.assertTrue(all(r["value"] is None and r["reason"] for r in rows))
        raw = scene(Plinth=BASE, Bell=diagonal(box()))
        with patch("seating.MAX_TESTS", 0):
            rows = self.assert_rows(raw, seats(), ["no_evidence"]*2)
            self.assertTrue(all("budget" in r["reason"] for r in rows))
        with patch("seating.MAX_FRAGMENTS", 0):
            rows = self.assert_rows(raw, seats(), ["pass","no_evidence"])
            self.assertIn("fragment budget", rows[1]["reason"])
            # Without a flat pair, patch needs the same subtraction.
            rows = self.assert_rows(scene(Plinth=box(), Bell=rounded_face([0,1], odd)),
                                    seats(at=1000), ["no_evidence"]*2)
            self.assertTrue(all("fragment budget" in r["reason"] for r in rows))

    def test_budget_ends_in_the_fallback_or_a_later_shell(self):
        # One test short of the need, the last spend lies in patch's coverage
        # fallback or in the second shell. Neither may report a partial count.
        rounded = scene(Plinth=box(), Bell=rounded_face([0,1], odd)), seats(at=1000)[0]
        pads = join(box((-1,0,0), (-.25,1,1)), box((.25,0,0), (1,1,1)))
        two = scene(Plinth=box((-1,0,-1), (1,1,0)), Bell=pads), seats(2)[1]
        for raw, item in (rounded, two):
            need = self.polygon_tests(raw, item)
            with patch("seating.MAX_TESTS", need):
                self.assert_rows(raw, [item])
            with patch("seating.MAX_TESTS", need-1):
                row, = self.assert_rows(raw, [item], ["no_evidence"])
                self.assertIsNone(row["value"])
                self.assertIn("test budget", row["reason"])

    def test_invalid_fields(self):
        item = seats()[0]
        fields = ("plane", "at", "coverage")
        invalid = [{k:v for k,v in item.items() if k not in omit}
                   for n in (1,2) for omit in combinations(fields, n)]
        invalid.extend([dict(item, parts=p) for p in ([], ["A"], ["A","A"], ["A","B","C"])])
        invalid.extend([dict(item, coverage="all"), dict(item, coverage=None),
                        dict(item, at=False), dict(item, at="0"), dict(item, plane="xy"),
                        dict(item, region={}), dict(item, stat="min"), dict(item, units="mm"),
                        dict(item, target=.1), dict(item, tolerance=1),
                        between(item.copy(), 0, .5), between(item.copy(), 1, None)])
        for bad in invalid:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                self.run_grade(checks([bad]), scene(Plinth=BASE, Bell=box()))
        with self.assertRaises(ValueError):
            self.run_grade(checks([], [dict(item, against="initial")]), scene(Plinth=BASE))
