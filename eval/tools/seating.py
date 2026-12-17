"""Planar contact of ordered solids, in exact delivery grid coordinates."""

from collections import defaultdict
from fractions import Fraction as Q
from itertools import product
from typing import NamedTuple

from geometry import Tree, bounds, cross, cut, dot, edges, polygon_edges, require, sub
from sections import det, side


MAX_TESTS = 1_000_000
MAX_FRAGMENTS = 4096


class Budget:
    def __init__(self):
        self.remaining = MAX_TESTS

    def spend(self, n=1):
        self.remaining -= n
        require(self.remaining >= 0, "seat polygon test budget exhausted")


def within_seat_bounds(a, b, at, limit2):
    """Bound each plane offset and the gap or penetration independently."""
    return (a-at)**2 <= limit2 and (b-at)**2 <= limit2 and (b-a)**2 <= limit2


def in_band(face, axis, extremum, limit2):
    return all((p[axis]-extremum)**2 <= limit2 for p in face)


class Plane(NamedTuple):
    """u*x + v*y + w*height = d, with w nonzero for a facing triangle."""
    u: int
    v: int
    w: int
    d: int

    def height(self, point):
        if not self.u and not self.v:
            return Q(self.d, self.w)
        return Q(self.d - self.u*point[0] - self.v*point[1], self.w)


class Face(NamedTuple):
    poly: tuple
    plane: Plane
    in_band: bool
    extremum: int
    rectangle: tuple

    def flat_over_part(self, limit2):
        return all((self.plane.height(p)-self.extremum)**2 <= limit2 for p in self.rectangle)


def projections(solids, box, axis, sign, limit2):
    """Project all faces pointing to the specified side, counterclockwise."""
    i, j = (axis+1) % 3, (axis+2) % 3
    extremum = box[int(sign > 0)][axis]
    corners = tuple(product((box[0][i], box[1][i]), (box[0][j], box[1][j])))
    for solid in solids:
        for a, b, c in solid.faces:
            n = cross(sub(b, a), sub(c, a))
            if sign*n[axis] <= 0:
                continue
            face = (a, b, c) if sign > 0 else (a, c, b)
            poly = tuple((p[i], p[j]) for p in face)
            plane = Plane(n[i], n[j], n[axis], dot(n, a))
            yield Face(poly, plane, in_band(face, axis, extremum, limit2), extremum, corners)


def intersection(poly, triangle):
    for a, b in edges(triangle):
        poly = cut(poly, lambda p: side(a, b, p))
        if len(poly) < 3:
            return None
    if sum(det(a, b) for a, b in polygon_edges(poly)) > 0:
        return poly
    return None


class Support:
    """Index positive-facing triangles in the first part's band once for all shells."""

    def __init__(self, faces, allowance):
        self.allowance = allowance
        self.budget = Budget()
        self.tops = defaultdict(list)
        for face in faces:
            if face.in_band:
                self.tops[face.poly].append(face)
        self.tree = Tree(list(self.tops)) if self.tops else None

    def kept_overlaps(self, bottom):
        """Both faces must be in band and close across a positive-area overlap."""
        if not bottom.in_band:
            return
        box = bounds(bottom.poly)
        for other in self.tree.nearby(box, 0):
            self.budget.spend()
            if any(x >= v or y <= u for x, y, u, v in zip(*box, *bounds(other))):
                continue
            common = intersection(bottom.poly, other)
            if common:
                for top in self.tops[other]:
                    self.budget.spend()
                    if all((top.plane.height(p)-bottom.plane.height(p))**2 <= self.allowance.squared
                           for p in common):
                        # Equal projections may have different planes. A later
                        # one could be the flat pair needed by patch mode.
                        yield top


def grow(poly, radius):
    """Convex hull of translations by the four corners of the allowance square."""
    offsets = list(product((-radius, radius), repeat=2))
    points = sorted({(x+dx, y+dy) for x, y in poly for dx, dy in offsets})

    def chain(order):
        result = []
        for p in order:
            while len(result) > 1 and side(result[-2], result[-1], p) <= 0:
                result.pop()
            result.append(p)
        return result[:-1]

    return chain(points) + chain(reversed(points))


def subtract(poly, cover):
    """Emit only positive-area convex pieces outside a counterclockwise cover."""
    for a, b in polygon_edges(cover):
        values = [side(a, b, p) for p in poly]
        if max(values) <= 0:
            yield poly
            return
        if min(values) < 0:
            # Only a strict straddle splits the current piece into two areas.
            yield cut(poly, lambda p: side(b, a, p))
            poly = cut(poly, lambda p: side(a, b, p))


def covered(poly, covers, budget):
    pending = [poly]
    for cover in covers:
        budget.spend(len(pending))
        pending = [piece for p in pending for piece in subtract(p, cover)]
        if not pending:
            return True
        require(len(pending) <= MAX_FRAGMENTS, "seat fragment budget exhausted")
    # The union is closed. Missing even a boundary point of a triangle
    # would leave a positive-area neighborhood uncovered within it.
    return False


def expanded_coverage(remaining, patches, radii, budget):
    """Prove coverage with the smaller square or a miss with the larger."""
    tree = Tree(patches)

    def expanded_covers(radius):
        for poly in remaining:
            # The square is symmetric. Growing the query box finds all
            # patches whose expanded hulls could reach this triangle.
            (x, y), (u, v) = bounds(poly)
            box = (x-radius, y-radius), (u+radius, v+radius)
            covers = (grow(p, radius) for p in tree.nearby(box, 0))
            if not covered(poly, covers, budget):
                return False
        return True

    low, high = radii
    if expanded_covers(low):
        return True
    require(low == high or not expanded_covers(high), "unresolved seat expansion at diagonal cap")
    return False


def footprint(support, pairs):
    """Cover all negative-facing projections with the union of kept overlaps."""
    patches, remaining = [], []
    for bottom, tops in pairs:
        # Even faces outside the band need support. Skipping them here
        # would let a small foot hide the overhang of a wider pad.
        poly = bottom.poly
        local = [top.poly for top in tops]
        # Within this triangle the original integer edges remove exactly
        # the same points as the clipped overlap. Keep a complete union
        # as one triangle and reconstruct only partial intersections.
        if covered(poly, local, support.budget):
            patches.append(poly)
        else:
            support.budget.spend(len(local))
            patches.extend(intersection(poly, other) for other in local)
            remaining.append(poly)
    if not patches:
        return False
    if not remaining:
        return True
    return expanded_coverage(remaining, patches, support.allowance.radii, support.budget)


def patch(support, pairs):
    """Prefer a flat pair. Rounding on small facets may require full coverage."""
    pending = []
    found = False
    limit2 = support.allowance.squared
    for bottom, tops in pairs:
        local = []
        for top in tops:
            if bottom.flat_over_part(limit2) and top.flat_over_part(limit2):
                return True
            found = True
            local.append(top)
        # Keep face references for the fallback, not all clipped vertices.
        pending.append((bottom, local))
    if not found:
        return False
    require(footprint(support, pending),
            "contact lies within the allowance on faces that are not flat over their part")
    return True


SEAT_MODES = {"patch": patch, "footprint": footprint}


def seated(parts, axis, at, coverage, allowance):
    base, load = parts
    # Resolve both solids before using any bound to declare a miss.
    solids, shells = base.solids, load.solids
    a = base.box[1][axis]
    support = None
    test = SEAT_MODES[coverage]
    count = 0
    for shell in shells:
        b = shell.box[0][axis]
        if not within_seat_bounds(a, b, at, allowance.squared):
            continue
        if support is None:
            support = Support(projections(solids, base.box, axis, 1, allowance.squared), allowance)
            if not support.tops:
                return 0
        faces = projections([shell], shell.box, axis, -1, allowance.squared)
        count += test(support, ((face, support.kept_overlaps(face)) for face in faces))
    return count
