"""Planar contact of ordered solids, in exact delivery grid coordinates."""

from collections import defaultdict
from fractions import Fraction as Q
from itertools import product

from geometry import Tree, bounds, cross, cut, dot, edges, require, sub
from sections import det, side


MAX_TESTS = 1_000_000
MAX_FRAGMENTS = 4096


class Budget:
    def __init__(self):
        self.remaining = MAX_TESTS

    def spend(self, n=1):
        self.remaining -= n
        require(self.remaining >= 0, "seat polygon test budget exhausted")


def height(plane, point):
    u, v, w, d = plane
    if not u and not v:
        return Q(d, w)
    return Q(d - u*point[0] - v*point[1], w)


def projections(solids, box, axis, sign, limit2):
    """Counterclockwise projections facing sign, with a plane only if flat enough."""
    i, j = (axis+1) % 3, (axis+2) % 3
    extremum = box[int(sign > 0)][axis]
    corners = list(product((box[0][i], box[1][i]), (box[0][j], box[1][j])))
    for solid in solids:
        for a, b, c in solid.faces:
            n = cross(sub(b, a), sub(c, a))
            if sign*n[axis] <= 0:
                continue
            face = (a, b, c) if sign > 0 else (a, c, b)
            poly = tuple((p[i], p[j]) for p in face)
            plane = n[i], n[j], n[axis], dot(n, a)
            # Extrapolate even a tiny facet over the whole part or shell.
            flat = all((height(plane, p)-extremum)**2 <= limit2 for p in corners)
            yield poly, plane if flat else None


def intersection(poly, triangle):
    for a, b in edges(triangle):
        poly = cut(poly, lambda p: side(a, b, p))
        if len(poly) < 3:
            return None
    if sum(det(a, b) for a, b in zip(poly, poly[1:]+poly[:1])) > 0:
        return poly
    return None


def overlaps(poly, plane, support, tree, limit2, budget):
    if plane is None:
        return
    box = bounds(poly)
    for other in tree.nearby(box, 0):
        budget.spend()
        if any(x >= v or y <= u for x, y, u, v in zip(*box, *bounds(other))):
            continue
        common = intersection(poly, other)
        if common:
            for top in support[other]:
                budget.spend()
                if all((height(top, p)-height(plane, p))**2 <= limit2 for p in common):
                    yield other, common
                    break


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
    for a, b in zip(cover, cover[1:]+cover[:1]):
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


def footprint(pairs, radii, budget):
    # On a closed oriented shell a generic line through the projection
    # crosses as many positive as negative faces. Taking the closure, the
    # negative faces alone cover the projection, including vertical walls.
    patches, remaining = [], []
    for poly, overlaps_here in pairs:
        local = list(overlaps_here)
        # Within poly the original triangle and its intersection remove
        # exactly the same points. Use the simpler integer edges here.
        if covered(poly, (other for other, _ in local), budget):
            # A complete local union is exactly this triangle. Avoid growing
            # and re-clipping all the seams of an already covered flat base.
            patches.append(poly)
        else:
            patches.extend(common for _, common in local)
            remaining.append(poly)
    if not patches:
        return False
    if not remaining:
        return True

    # Expand the query box to find nearby patches before constructing hulls.
    tree = Tree(patches)

    def expanded_covers(radius):
        for poly in remaining:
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


def seated(parts, axis, at, coverage, limit2, radii):
    base, load = parts
    # Resolve both solids before using any bound to declare a miss.
    solids, shells = base.solids, load.solids
    a = base.box[1][axis]
    if (a-at)**2 > limit2:
        return 0
    support = defaultdict(list)
    for poly, plane in projections(solids, base.box, axis, 1, limit2):
        if plane is not None:
            support[poly].append(plane)
    if not support:
        return 0
    tree = Tree(list(support))
    budget = Budget()
    count = 0
    for shell in shells:
        b = shell.box[0][axis]
        if (b-at)**2 > limit2 or (b-a)**2 > limit2:
            continue
        faces = projections([shell], shell.box, axis, -1, limit2)
        pairs = ((poly, overlaps(poly, plane, support, tree, limit2, budget))
                 for poly, plane in faces)
        if coverage == "patch":
            count += any(any(patches) for _, patches in pairs)
        else:
            count += footprint(pairs, radii, budget)
    return count
