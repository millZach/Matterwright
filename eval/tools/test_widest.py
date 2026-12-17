"""Same-station spans and center witnesses on generated surfaces."""

from test_grade import GradeCase, Writer, box, check, checks, join
from test_measurements import blocks, model


def measurements(width=14, center=0):
    section = dict(plane="y", select="widest")
    span = check("extent", width, "Blade", name="width", axis="x", stat="span",
                 section=section, tolerance=.3, units="cm")
    offset = dict(span, name="center", stat="center_error", target=0,
                  section=dict(section, center=center))
    return span, offset


def blade(*profile):
    # Integer twentieths of a centimeter keep decimal limits exact through export.
    vertices = [(round(x*20), y*20, 0) for y, width, center in profile
                for x in (center-width/2, center+width/2)]
    faces = [f for i in range(0, len(vertices)-2, 2) for f in
             ((i, i+1, i+2), (i+2, i+1, i+3))]
    return model(.0005, Blade=(vertices, faces))


def manatee(width, shift=3, front=4):
    p, faces = blocks([-1,1], [0,45,50,55,60], [-1,1], lambda *cell: True)
    spans = {0: (front,0), 45: (3,0), 50: (width/2,0), 55: (width/2-1,shift), 60: (2,0)}
    points = [(x*spans[y][0]+spans[y][1], y, z) for x,y,z in p]
    return model(.01, Manatee=(points, faces))


class Widest(GradeCase):
    def test_same_station(self):
        for profile, expected, values, station in [
            ([(1,14,0), (2,12,3)], ["pass","pass"], [14,0], "1"),
            ([(1,12,-1), (2,12,1)], ["fail","pass"], [12,0], "3/2"),
            ([(1,14.3,.3), (2,12,0)], ["pass","pass"], [14.3,.3], "1"),
            ([(1,14,1), (2,13.9,0)], ["pass","fail"], [14,1], "1"),
            ([(1,14,-1), (2,14,2)], ["pass","pass"], [14,0], "4/3"),
            ([(1,14,2), (2,12,-1), (3,14,0)], ["pass","pass"], [14,0], "3"),
        ]:
            with self.subTest(profile=profile):
                rows = self.assert_rows(blade(*profile), measurements(), expected)
                self.assertEqual([r["value"] for r in rows], values)
                self.assertEqual(rows[1]["station"], station)
        rows = self.assert_rows(blade((2,14,-2), (4,14,3)), measurements(center=2))
        self.assertEqual(rows[1]["station"], "18/5")

    def test_clips_and_empty_selections(self):
        data = blade((40,18,0), (50,10,0))
        items = [dict(c, region={"y":[45,None]}) for c in measurements()]
        rows = self.assert_rows(data, items)
        self.assertEqual([r["station"] for r in rows], ["45","45"])
        # A transverse cut through the interiors of both triangles.
        self.assert_rows(data, [dict(c, region={"y":[45,45]}) for c in items])
        for raw, region in [(data, {"x":[12,None]}), (model(Other=box()), {})]:
            rows = self.assert_rows(raw, [dict(c, region=region) for c in items],
                                    ["no_evidence"]*2)
            self.assertTrue(all(r["reason"] and r["value"] is None for r in rows))
        # An isolated point of the clipped surface still has a width.
        point = [dict(c, region={"x":[9,None]}) for c in measurements(0, 9)]
        self.assert_rows(data, point)

    def test_isolated_station_and_gaps(self):
        # A triangle perpendicular to the station axis extends both envelopes
        # at one station only. Moving it outside the strip leaves a gap.
        strip = box((-3,0,-1),(3,5,1))
        for t in (2, 8):
            triangle = ([(-6,t,1), (8,t,1), (8,t,2)], [(2,1,0)])
            for shape in (join(strip,triangle), join(triangle,strip)):
                rows = self.assert_rows(model(.01, Blade=shape), measurements(center=1))
                self.assertEqual([r["station"] for r in rows], [str(t)]*2)
        # Neither a gap nor an instantaneous jump interpolates a centered section.
        data = model(.01, Blade=join(box((-8,0,0),(6,1,1)), box((-6,2,0),(8,3,1))))
        rows = self.assert_rows(data, measurements(), ["pass","fail"])
        self.assertEqual(rows[1]["value"], 1)

    def test_crossings_and_distinct_parts(self):
        # Two crossing strips exchange both envelopes at Y = 5/3. At the
        # common end the span is greater than on either strip alone.
        a = ([(0,0,0), (1,0,0), (3,5,0), (4,5,0)], [(0,1,2), (1,2,3)])
        b = ([(2,0,1), (3,0,1), (-1,5,1), (0,5,1)], [(0,2,1), (3,2,1)])
        items = [dict(c, parts=["Left", "Right"], units="mm") for c in measurements(5,1.5)]
        rows = self.assert_rows(model(Left=a, Right=b), items)
        self.assertEqual([r["station"] for r in rows], ["5","5"])
        # Exchange the plane and axis in a different coordinate frame.
        w = Writer()
        for name, (points, faces) in (("Left", a), ("Right", b)):
            w.add(name, ([(y,z,x) for x,y,z in points], faces), scale=[.001]*3)
        items = [dict(c, section=dict(c["section"], plane="x"), axis="z") for c in items]
        self.assert_rows(w.binary(), items)

    def test_invalid_fields(self):
        span, offset = measurements()
        invalid = [dict(span, section=v) for v in (
            None, {}, {"plane":"y"}, {"select":"widest"}, {"plane":"y","select":"other"},
            {"plane":"x","select":"widest"}, {"plane":"u","select":"widest"},
            dict(span["section"], at=45), dict(span["section"], center=0))]
        invalid.extend([dict(span, stat="min"), dict(span, stat="max"), dict(span, units="count"),
                        dict(span, units="ratio"), dict(offset, section=span["section"]),
                        dict(span, compare={"op":"gt","value":1}, units="count", tolerance=0),
                        dict(offset, section=dict(offset["section"], center=False)),
                        dict(offset, section=dict(offset["section"], center="0")),
                        dict(span, center=0)])
        ordinary = offset.copy()
        del ordinary["section"]
        for item in invalid + [ordinary]:
            with self.subTest(item=item), self.assertRaises(ValueError):
                self.run_grade(checks([item]), model(Blade=box()))
        with self.assertRaises(ValueError):
            self.run_grade(checks([], [dict(span, against="initial")]), model(Blade=box()))

    def test_paddle_and_protection(self):
        task = "organic-manatee"
        doc = self.run_grade(task, manatee(14), manatee(20))
        for phase, width in (("initial",14), ("revision",20)):
            self.assertTrue(doc[phase]["accepted"], doc[phase])
            rows = {r["name"]: r for r in doc[phase]["results"]}
            self.assertEqual(rows["paddle width"]["value"], width)
            self.assertEqual(rows["paddle center"]["station"], "50")
        doc = self.run_grade(task, manatee(12), manatee(18, front=5))
        for phase, failures in (("initial", ["paddle width"]),
                                ("revision", ["paddle width", "head flippers and trunk"])):
            self.assertEqual([r["name"] for r in doc[phase]["results"] if r["status"] == "fail"],
                             failures)
