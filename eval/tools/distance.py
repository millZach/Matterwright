"""Bound distances using exact closest features and convex triangle patches."""

import heapq
from fractions import Fraction as Q
from functools import lru_cache
from itertools import count, groupby, product
from math import isqrt

from geometry import (Tree, Undefined, bounds, box_distance, cross, cut, dot, edges,
                      face_distance, mix, norm2, point_face, sub)


def inside(p, solid):
    """Parity in a generic direction. Only used after excluding surface contact."""
    if any(x < a or x > b for x, a, b in zip(p, *solid.box)):
        return False
    for k in range(64):
        direction = (1, k, k*k)
        hits = 0
        for a, b, c in solid.faces:
            u, v = sub(b, a), sub(c, a)
            n, w = cross(u, v), sub(p, a)
            den, side = dot(direction, n), dot(w, n)
            if not den:
                if not side:
                    break
                continue
            if side*den >= 0:
                continue
            s = dot(direction, cross(w, v))
            t = dot(direction, cross(u, w))
            signs = (s*den, t*den, (den-s-t)*den)
            if min(signs) == 0:
                break
            if min(signs) > 0:
                hits += 1
        else:
            return bool(hits % 2)
    raise Undefined("could not isolate a ray away from shell edges")


def gap2(left, right, contact_only=False):
    """Solid distance squared. A positive surface distance still allows containment."""
    lower = box_distance(left.box, right.box)
    if lower and contact_only:
        return lower
    best = norm2(sub(left.box_point, right.box_point))
    if lower:
        # Parallel support faces often attain the box bound at a shared projection.
        axis = next(i for i in range(3) if left.box[1][i] < right.box[0][i]
                    or right.box[1][i] < left.box[0][i])
        side = int(left.box[1][axis] < right.box[0][axis])
        p = min(p for f in left.faces for p in f if p[axis] == left.box[side][axis])
        q = min(p for f in right.faces for p in f if p[axis] == right.box[1-side][axis])
        best = min(best, norm2(sub(p, q)))
    if best == lower:
        return best
    serial = count()
    queue = [(lower, next(serial), left.tree, right.tree)]
    while queue:
        d, _, a, b = heapq.heappop(queue)
        if d >= best or (contact_only and d):
            break
        if a.children or b.children:
            if not a.children or (b.children and
                                  norm2(sub(*a.box)) < norm2(sub(*b.box))):
                a, b = b, a
            for child in a.children:
                bound = box_distance(child.box, b.box)
                if bound < best and (not contact_only or not bound):
                    heapq.heappush(queue, (bound, next(serial), child, b))
        else:
            for f in a.faces:
                box = bounds(f)
                for g in b.faces:
                    bound = box_distance(box, bounds(g))
                    if bound < best and (not contact_only or not bound):
                        best = min(best, face_distance(f, g))
                        if best == lower:
                            return best
    if not lower and (inside(left.box_point, right) or inside(right.box_point, left)):
        return 0
    return best


# Shared by every part and both directions of one surface_error row.
SURFACE_LIMITS = {
    "triangle": 2_000_000,
    "assessment": 600_000,
    "search": 9_000_000,
    "point-to-triangle": 2_000_000,
    "projection": 150_000,
    "refinement": 12_000,
}


class SurfaceBudget:
    def __init__(self):
        self.remaining = SURFACE_LIMITS.copy()

    def spend(self, kind, n=1):
        self.remaining[kind] -= n
        if self.remaining[kind] < 0:
            raise Undefined(f"surface {kind} budget exhausted")

    def visit(self, faces=0):
        if faces:
            self.spend("point-to-triangle", faces)
        else:
            self.spend("search")


def projections_cover(face, tree, limit, budget):
    """Subtract prisms projecting into target triangles within a squared distance.

    The uncovered fragments stay convex. The test may give up, in which case
    the caller can still subdivide. In particular this proves zero distance
    across different planar triangulations without an infinite refinement.
    """
    pending = [face]
    for i, target in enumerate(tree.nearby(bounds(face), limit, budget.visit)):
        if i >= 128 or len(pending) > 128:
            return False
        budget.spend("projection")
        a, b, c = target
        n = cross(sub(b, a), sub(c, a))
        if not any(n) or any(dot(n, sub(p, a))**2 > limit*norm2(n) for p in face):
            continue
        rest = []
        for poly in pending:
            budget.spend("projection", len(poly))
            for u, v in edges(target):
                inward = cross(n, sub(v, u))

                def side(p):
                    return dot(sub(p, u), inward)

                if any(side(p) < 0 for p in poly):
                    rest.append(cut(poly, lambda p: -side(p)))
                poly = cut(poly, side)
                if not poly:
                    break
        if not rest:
            return True
        pending = rest
    return False


def canonical(faces):
    # Surface distance ignores multiplicity as well as winding.
    return [f for f, _ in groupby(sorted(tuple(sorted(f)) for f in faces))]


def parallelogram(faces):
    """Recognize a convex patch independently of its chosen diagonal."""
    a, b = map(set, faces)
    if len(a) == len(b) == 3 and len(a | b) == 4:
        u, v = a & b
        p, q = a ^ b
        # The two diagonals bisect each other, so the patch fills its hull.
        if sub(u, p) == sub(q, v):
            return sorted(a | b)


def radius(squared, divisor=1):
    # Round up, even for fractional vertices introduced by clipping.
    r = isqrt(squared // divisor)
    return r + (divisor*r*r < squared)


def corner_bound(f, distance2):
    # With barycentric weights w, the mean squared distance from a point
    # to the corners is sum(i<j) w_i w_j |v_i-v_j|² <= longest²/3.
    # Thus some corner is that close. Add the largest corner-to-witness
    # distance to bound distance to the target over the entire triangle.
    edge = max(norm2(sub(a, b)) for a, b in edges(f))
    return (radius(edge, 3) + radius(distance2))**2


def vertex_cover(faces, targets, limit):
    """Try nearby target vertices as witnesses. A miss proves nothing."""
    step = max(1, isqrt(limit // 16))

    def cell(p):
        return p[0]//step, p[1]//step, p[2]//step

    # One witness per cell keeps even coincident layers constant work per probe.
    cells = {cell(p): p for f in faces for p in f}

    def closest(p, reach):
        best = None
        for key in product(*(range(x-reach, x+reach+1) for x in cell(p))):
            q = cells.get(key)
            if q is not None:
                d = norm2(sub(p, q))
                if best is None or d < best[0]:
                    best = d, q
                if not d:
                    break
        return best

    @lru_cache(maxsize=65536)
    def witness(p):
        best = closest(p, 1)
        if best is None or best[0] > step*step:
            return closest(p, 2)
        return best

    def upper(f):
        hits = [witness(p) for p in f]
        if None not in hits:
            d = max(d for d, _ in hits)
            bound = corner_bound(f, d)
            # Even a long, thin patch is covered if its witnesses form a
            # target face. Transport the same barycentric weights onto it.
            if bound > limit and tuple(sorted(q for _, q in hits)) in targets:
                return d
            return bound

    return upper


def hausdorff2(left, right, limits, outer=None, budget=None):
    """Enclose the squared symmetric Hausdorff distance in common grid units."""
    low, high = limits
    below, above = outer if outer is not None else limits
    if budget is None:
        budget = SurfaceBudget()
        budget.spend("triangle", len(left) + len(right))
    a, b = canonical(left), canonical(right)
    if a == b:
        return 0, 0
    boxes = [bounds(p for f in faces for p in f) for faces in (a, b)]
    # Each coordinate extremum is 1-Lipschitz. Any bijection of triangles
    # gives a valid upper bound by transporting barycentric coordinates.
    lo = max((x-y)**2 for l, r in zip(*boxes) for x, y in zip(l, r))
    hi = norm2(sub(*bounds(p for box in boxes for p in box)))
    if len(a) == len(b):
        hi = min(hi, max(norm2(sub(p, q)) for f, g in zip(a, b) for p, q in zip(f, g)))
        if len(a) == 2:
            # The same transport on whole convex patches keeps the exact
            # translation distance even when the export flips the diagonal.
            u, v = parallelogram(a), parallelogram(b)
            if u and v:
                hi = min(hi, max(norm2(sub(p, q)) for p, q in zip(u, v)))

    def decided(upper):
        return upper == lo or lo > above or upper < below or (low <= lo and upper <= high)

    if decided(hi):
        return lo, hi

    @lru_cache(maxsize=65536)
    def nearest(tree, p):
        return tree.nearest(p, visit=budget.visit)

    queue = []
    serial = count()
    # Patches proved within tolerance need no more work, but their upper
    # bounds still contribute to the interval even after the queue empties.
    settled = 0

    def assess(f, tree, parent_upper):
        nonlocal lo, settled
        probes = []
        farthest = 0
        for p in f:
            d, g = nearest(tree, p)
            lo = max(lo, d)
            if decided(parent_upper):
                return
            farthest = max(farthest, d)
            if g not in probes:
                probes.append(g)
        upper = min(parent_upper, corner_bound(f, farthest))
        if upper <= lo or (low <= lo and upper <= high):
            settled = max(settled, upper)
            return
        # Distance to a *single* convex target is convex on the entire patch.
        for g in probes:
            budget.visit(len(f))
            upper = min(upper, max(point_face(p, g) for p in f))
            if upper <= lo or (low <= lo and upper <= high):
                settled = max(settled, upper)
                return
        heapq.heappush(queue, (-upper, next(serial), f, tree))

    for src, dst in ((a, b), (b, a)):
        targets = set(dst)
        remaining = [f for f in src if f not in targets]
        if not remaining:
            continue
        cover = vertex_cover(dst, targets, high) if high > 0 and low <= lo else None
        tree = None
        for f in remaining:
            budget.spend("assessment")
            if cover:
                upper = cover(f)
                if upper is not None and upper <= high:
                    settled = max(settled, upper)
                    continue
            if tree is None:
                tree = Tree(dst)
            assess(f, tree, hi)
            if decided(hi):
                return lo, hi

    while True:
        top = max(lo, settled, -queue[0][0] if queue else 0)
        if not queue or decided(top):
            return lo, top
        _, _, f, tree = heapq.heappop(queue)
        # A patch the target already covers leaves the queue without a round.
        if projections_cover(f, tree, lo, budget):
            continue
        budget.spend("refinement")
        if low <= lo < high < top and projections_cover(f, tree, high, budget):
            settled = high
            continue
        a, b, c = max((f, f[1:]+f[:1], f[2:]+f[:2]),
                      key=lambda t: norm2(sub(t[0], t[1])))
        m = mix(a, b, Q(1, 2))
        for child in ((a, m, c), (m, b, c)):
            budget.spend("assessment")
            assess(child, tree, top)
            if decided(top):
                return lo, top
