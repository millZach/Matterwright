"""Generated GLBs for local measurements and assignment regressions."""

from itertools import product

from test_grade import GradeCase, TOOLS, Writer, between, box, check, checks, join, tube


def model(unit=.001, **parts):
    w = Writer()
    for name, shape in parts.items():
        w.add(name, shape, scale=[unit]*3)
    return w.binary()


def blocks(xs, ys, zs, filled):
    """Triangulate exposed faces of cells on an irregular grid."""
    axes = xs, ys, zs
    cells = {cell for cell in product(*(range(len(a)-1) for a in axes)) if filled(*cell)}
    vertices, faces = {}, []
    for cell in sorted(cells):
        for i in range(3):
            for sign in (-1, 1):
                neighbor = list(cell)
                neighbor[i] += sign
                if tuple(neighbor) in cells:
                    continue
                corners = []
                for u, v in ((0,0), (1,0), (1,1), (0,1)):
                    idx = list(cell)
                    idx[i] += sign > 0
                    idx[(i+1)%3] += u
                    idx[(i+2)%3] += v
                    p = tuple(a[k] for a, k in zip(axes, idx))
                    corners.append(vertices.setdefault(p, len(vertices)))
                a, b, c, d = corners
                faces.extend(((a,b,c), (a,c,d)))
    return list(vertices), faces


def stamp(dash, top=8, bottom=6):
    path = TOOLS.parent / "dev" / "measured-code-stamp" / "blank.obj"
    rows = [s.split() for s in path.read_text(encoding="utf-8").splitlines()]
    stock = ([tuple(map(int, r[1:])) for r in rows if r[0] == 'v'],
             [tuple(int(v)-1 for v in r[1:]) for r in rows if r[0] == 'f'])
    pads = [box((x-2,-y,bottom if x == -10 else 6), (x+2,y,z)) for x, y, z in
            [(-10,2,top), (0,6 if dash else 2,8), (10,2,8)]]
    return model(Stock=stock, Code=join(*pads))


def steps(rear, dent=False, shift=0):
    grid = blocks([-120,0,120], [0,40+shift,80+shift,120], [0,14,15,30,rear],
                  lambda x,y,z: z <= y+1 - int(dent and x == y == 0))
    return model(.01, Riser=grid)


def city(tower, outside=45, base=0, edge=5):
    grid = blocks([-20,-12,-edge,edge,12,20], [-3,3], [base,10,40],
                  lambda x,y,z: z == 0 or x in (0,2) and z == 1)
    points, faces = grid
    upper = [(x,y, (outside if x<=-12 else tower) if z == 40 else z) for x,y,z in points]
    return model(Waking=(upper,faces), Dream=([(x,y,-z) for x,y,z in upper],faces))


def tooth(tip, flaw=None):
    def filled(x,y,z):
        if z == 4:
            return True
        if x < 3:
            return not (flaw == "hollow" and x == y == 1)
        return x == 4 and z >= 1 or flaw == "cross" and x == 3 and z == 1 and y == 0
    p, f = blocks([-6,-5,-4,-2,2,4], [-2,-1,1,2], [tip,-10,-9,-6,-4,2], filled)
    if flaw in ("tangent", "touch", "near"):
        z = -6 if flaw == "tangent" else -9
        p[p.index((-2,-1,z))] = (-.001 if flaw == "near" else 0,-1,z)
    return model(Molar=(p,f))


def hush(low=False):
    a = [box((i*2,0,2),(i*2+1,1,3)) for i in (1,2,3)]
    z = -3 if low else 2
    return model(Jaw=box((0,0,-2),(5,1,0)), Echoes=join(*a, box((8,0,z), (9,1,z+1))))


def comb(beats, cap=False):
    xs = [-7] + [14*i+v for i in range(6) for v in (-4,4)] + [77]
    breaker = blocks(xs, [-2,1,2], [-7,-4,4,7],
                     lambda x,y,z: x%2==0 or z != 1 or cap and x >= 9 and y==1)

    # The front and back spans alternate. The return runs above the windows.
    def cord(x,y,z):
        if z == 2:
            return y == 0
        if z == 1:
            return y == 0 and x in (0,2*beats-2)
        if x%2 == 0:
            return True
        return y == (2 if x%4 == 1 else 0)

    hum = blocks([14*i+v for i in range(beats) for v in (-1,1)],
                 [-7,-5,5,7], [-1,1,10,12], cord)
    return model(Breaker=breaker, Hum=hum)


class Measurements(GradeCase):
    def test_order_and_empty_selections(self):
        # Open blade. Its sloping edge reaches exactly 1/3 mm at X = 1.
        data = model(Blade=([(0,0,0), (3,0,1), (3,1,0)], [(0,1,2)]))
        item = check("extent", 1, "Blade", axis="z", stat="max", units="count",
                     region={"x": [None,1]}, compare={"op":"gt", "value":.3333333333333333})
        rows = self.assert_rows(data, [
            item,
            dict(item, name="reversed", compare={"op":"lt", "value":.3333333333333333}),
            dict(item, name="tie", compare={"op":"ge", "stat":"max", "region":{"x":[1,1]}}),
            dict(item, name="global", target=0, compare={"op":"ge", "stat":"max"}),
            dict(item, name="empty", target=0, region={"x":[5,None]}),
            dict(item, name="both empty", target=0, region={"x":[5,None]},
                 compare={"op":"gt", "stat":"span", "region":{"y":[5,None]}})],
            ["pass", "fail", "pass", "pass", "pass", "no_evidence"])
        self.assertEqual(rows[0]["operands"]["left"], ["1/3"])
        self.assertEqual(rows[2]["operands"]["right"], "1/3")
        self.assertEqual(rows[4]["operands"]["left"], [None])
        self.assertIn("empty right", rows[5]["reason"])
        self.assert_rows(model(Elsewhere=box()), [dict(item, target=0)], ["no_evidence"])

    def test_each_shell_before_clip(self):
        # A U-shaped surface splits in two above Z = 1, but remains one selection.
        arch = blocks([0,1,2,3], [0,1], [0,1,2], lambda x,y,z: z == 0 or x != 1)
        sheet = ([(4,0,3),(4,1,3),(5,0,3)], [(0,1,2)])
        low = box((6,0,-2),(7,1,-1))
        support = box((-2,0,0),(-1,1,2))
        item = check("extent", 1, "Chimes", "Stand", units="count", axis="z", stat="max",
                     region={"z":[1.5,None]}, compare={"op":"gt", "stat":"max", "each":"shell"})
        for pieces in (join(arch, sheet, low), join(low, sheet, arch)):
            rows = self.assert_rows(model(.01, Chimes=pieces, Stand=support), [
                item, check("extent", 2, "Stand", name="height", axis="z", stat="span", units="cm")])
            self.assertEqual(rows[0]["operands"], dict(left=["2", "3", None], op="gt",
                                                       right="2", units="cm"))
        self.assert_rows(model(Chimes=arch), [dict(item, target=0)], ["no_evidence"])

    def test_complete_loops(self):
        item = check("contours", 1, plane="z", at=0, select="outer", region={"x":[None,0]})
        right = dict(item, name="right", region={"x":[0,None]})
        # A tangent loop lies entirely on the left. Straddling counts on neither side.
        tangent = box((-2,0,-1),(0,1,1))
        self.assert_rows(model(A=tangent), [item, dict(right, target=0)])
        self.assert_rows(model(A=box((-2,0,-1),(1,1,1))), [item, right], ["fail", "fail"])
        both_left = join(tangent, box((-6,2,-1),(-4,3,1)))
        rows = self.assert_rows(model(A=both_left), [item, right], ["fail", "fail"])
        self.assertEqual([r["value"] for r in rows], [2, 0])
        # Union and nesting precede filtering. The wall lies outside the region.
        self.assert_rows(model(A=tube()), [
            dict(item, select="inner", region={"x":[-2,2],"y":[-2,2]}),
            dict(right, select="outer", target=0, region={"x":[-2,2]})])
        invalid = (tangent[0], tangent[1][1:])
        self.assert_rows(model(A=invalid), [dict(item, target=0)], ["no_evidence"])

    def test_contour_plane_and_cyclic_coordinates(self):
        data = model(A=box((1,2,3),(5,6,7)))
        for i, axis in enumerate("xyz"):
            at = i + 3
            region = dict(x=[1,5], y=[2,6], z=[3,7])
            region[axis] = [at,at]
            item = check("contours", 1, plane=axis, at=at, select="outer", region=region)
            other = dict(region, **{axis:[None,at-1]})
            self.assert_rows(data, [item, dict(item, name="excluded", target=0, region=other)])

    def test_handles_on_stored_surface(self):
        ring, faces = tube()
        second = ([(x+6,y+6,z+2) for x,y,z in ring], [f[::-1] for f in reversed(faces)])
        data = model(Vent=join((ring, faces), second))
        minimum = between(check("handles", 0, "Vent"), 1, None)
        rows = self.assert_rows(data, [minimum, check("shells", 2, "Vent")])
        self.assertEqual((rows[0]["accepted"], rows[0]["value"]), ([1, None], 2))
        # Two distant corners of one closed shell share a position but no edge.
        p, f = blocks(range(4), range(4), range(4), lambda *cell: True)
        for corner in ((0,0,0), (3,3,3)):
            p[p.index(corner)] = (1.5,1.5,1.5)
        self.assert_rows(model(A=(p,f)), [check("handles", 0), check("volume", 0)],
                         ["pass", "no_evidence"])
        open_ring = (ring, faces[1:])
        branched = join(box(), box((1,1,0),(2,2,1)))
        for shape in (open_ring, branched, join(second, open_ring)):
            row = self.assert_rows(model(A=shape), [check("handles", 0)], ["no_evidence"])[0]
            self.assertIsNone(row["value"])
            self.assertIn("two triangles per edge", row["reason"])

    def test_bad_combinations(self):
        part = check("extent", 1, units="count", axis="z", stat="max",
                     compare={"op":"ge","stat":"min"})
        contour = check("contours", 1, plane="z", at=0, select="inner", region={"x":[0,1]})
        invalid = [dict(part, compare=rhs) for rhs in (
            None, {}, {"op":"lt"}, {"op":"le","value":1}, {"op":"ge","value":True},
            {"op":"ge","stat":"max","value":1}, {"op":"lt","value":1,"region":{}},
            {"op":"lt","stat":"max","each":"face"}, {"op":"lt","stat":"mean"},
            {"op":"gt","stat":"max","region":{"x":[1,0]}}, {"op":"gt","stat":"max","part":"B"})]
        invalid.extend([
            dict(part, units="mm"), dict(part, section={}), dict(part, parts=["A","A"]),
            dict(part, parts=["A","B","C"]), dict(part, target=1.1), dict(part, tolerance=1),
            dict(part, parts=["A","B"], compare={"op":"lt","value":1}),
            dict(contour, region=[]), dict(contour, region={"x":[False,1]}),
            dict(contour, through=True), dict(contour, units="mm"), dict(contour, tolerance=1),
            check("handles", 0, "A", "B"), check("handles", 0, region={}),
            check("handles", 0, units="mm"), check("handles", 0, tolerance=1),
            between(check("handles", 0), None, 2), between(check("handles", 0), .5, None),
            between(check("shells", 0), 1, None), between(contour.copy(), 1, None),
            between(part.copy(), 0, None)])
        for item in invalid:
            with self.subTest(item=item), self.assertRaises(ValueError):
                self.run_grade(checks([item]), model(A=box()))
        with self.assertRaises(ValueError):
            self.run_grade(checks([], [dict(part, against="initial")]), model(A=box()))

    def assert_assignment(self, task, first, second, failures=()):
        doc = self.run_grade(task, first, second)
        for name in ("initial", "revision"):
            phase = doc[name]
            self.assertEqual(phase["accepted"], not failures, phase)
            self.assertEqual(phase["counts"]["no_evidence"], 0, phase)
            self.assertEqual({r["name"] for r in phase["results"] if r["status"] == "fail"},
                             set(failures))
        return doc

    def test_local_pad_height(self):
        for top in (8, 7.981, 7.85):
            self.assert_assignment("measured-code-stamp", stamp(False, top), stamp(True, top),
                                   ["left z max"] if top == 7.85 else [])
        # Within the pad tolerance, beyond the tighter protected-surface limit.
        doc = self.run_grade("measured-code-stamp", stamp(False), stamp(True, 7.981))
        self.assertEqual([r["name"] for r in doc["revision"]["results"] if r["status"] != "pass"],
                         ["left pad"])

    def test_seats_in_both_editions(self):
        for bottom in (5.99, 6.01):
            doc = self.assert_assignment("measured-code-stamp", stamp(False, bottom=bottom),
                                         stamp(True, bottom=bottom), ["seated footprints"])
            for phase in ("initial", "revision"):
                row = next(r for r in doc[phase]["results"] if r["name"] == "seated footprints")
                self.assertEqual(row["value"], 2)

        def ridge(height):
            points, faces = blocks([-3,0,3], [-1,1], [0,height], lambda *cell: True)
            upper = [(x,y,z or abs(x)) for x,y,z in points]
            return model(Waking=(upper,faces), Dream=([(x,y,-z) for x,y,z in upper],faces))

        self.assert_assignment("invented-undercity", ridge(70), ridge(90), ["joined foundations"])

    def test_dented_steps_and_allowed_rise_shift(self):
        for dent, shift in ((False,0), (False,.09), (True,0)):
            self.assert_assignment("measured-choir-steps", steps(45, dent, shift),
                                   steps(55, dent, shift), ["front tread minimum"] if dent else [])

    def test_streets_and_outlying_roofs(self):
        task = "invented-undercity"
        self.assert_assignment(task, city(70), city(90))
        self.assert_assignment(task, city(70, base=-.04), city(90, base=-.04),
                               ["street", "dream street", "joined foundations"])
        for tower, roof, edge, failures in [
            (69.8,70.2,5, ["west peak outside tower"]),
            (70,70,5, ["west peak outside tower"]),
            (70,45,10, ["west peak outside tower","east peak outside tower"]),
            (69.80001,69.8,9.999, [])]:
            phase = self.run_grade(task, city(tower, roof, edge=edge))["initial"]
            self.assertEqual([r["name"] for r in phase["results"] if r["status"] != "pass"],
                             failures)

    def test_hollow_and_crossing_roots(self):
        for flaw, failures in ((None, []), ("tangent", []), ("near", []),
                               ("hollow", ["solid sections"]), ("touch", ["divider below fork"]),
                               ("cross", ["divider below fork"])):
            self.assert_assignment("organic-molar", tooth(-14, flaw), tooth(-12, flaw), failures)

    def test_one_low_sound(self):
        doc = self.assert_assignment("invented-hushmark", hush(True), hush(True),
                                     ["sounds above stone bottom"])
        row = next(r for r in doc["initial"]["results"] if r["status"] == "fail")
        self.assertEqual(row["value"], 3)

    def test_capped_windows(self):
        task = "invented-thunder-comb"
        self.assert_assignment(task, comb(4), comb(6))
        phase = self.run_grade(task, comb(4, cap=True))["initial"]
        self.assertEqual([(r["name"], r["value"]) for r in phase["results"]
                          if r["status"] != "pass"], [("through passages", 4)])
