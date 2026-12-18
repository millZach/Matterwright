"""Exact vector operations. World vertices share an integer grid within a file."""

from fractions import Fraction as Q
from math import gcd, isqrt


class Undefined(ValueError):
    """The requested evidence is unavailable."""


def require(condition, reason):
    if not condition:
        raise Undefined(reason)


def sqrt_bounds(x):
    """Enclose a square root, recognizing perfect squares before rounding."""
    a, b = x.numerator, x.denominator
    p, q = isqrt(a), isqrt(b)
    if p*p == a and q*q == b:
        return Q(p, q), Q(p, q)
    scale = 10 ** max(60, 60 + (b.bit_length() - a.bit_length()) // 6)
    n = isqrt(a * scale**2 // b)
    return Q(n, scale), Q(n + 1, scale)


def sub(a, b):
    return a[0]-b[0], a[1]-b[1], a[2]-b[2]


def dot(a, b):
    return a[0]*b[0] + a[1]*b[1] + a[2]*b[2]


def norm2(a):
    return dot(a, a)


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return y*w-z*v, z*u-x*w, x*v-y*u


def mix(a, b, t):
    return tuple(x + t*(y-x) for x, y in zip(a, b))


def edges(face):
    a, b, c = face
    return ((a, b), (b, c), (c, a))


def polygon_edges(poly):
    return zip(poly, poly[1:]+poly[:1])


def line_key(a, b):
    """Canonical integer direction and moment for a < b."""
    d = sub(b, a)
    g = gcd(*d)
    d = tuple(x // g for x in d)
    return d, cross(a, d)


def bounds(points):
    it = iter(points)
    p = next(it)
    low, high = list(p), list(p)
    for p in it:
        for i, x in enumerate(p):
            if x < low[i]:
                low[i] = x
            if x > high[i]:
                high[i] = x
    return tuple(low), tuple(high)


def box_distance(a, b):
    return sum(max(0, x-v, u-y)**2 for x, y, u, v in zip(*a, *b))


def cut(poly, signed):
    """Clip a closed convex polygon to signed >= 0, retaining points and lines."""
    if not poly:
        return []
    result = []
    a = poly[-1]
    u = signed(a)
    for b in poly:
        v = signed(b)
        if u*v < 0:
            result.append(mix(a, b, Q(u, u-v)))
        if v >= 0:
            result.append(b)
        a, u = b, v
    return result


def clip(faces, region):
    if not region:
        yield from faces
        return
    # Clear plane denominators once. Until a cut creates a new vertex,
    # all the signed distances on the delivery grid are then integers.
    planes = [(i, sign*x.denominator, sign*x.numerator)
              for i, pair in region.items() for x, sign in zip(pair, (1, -1))
              if x is not None]
    for face in faces:
        poly = face
        for i, k, offset in planes:
            poly = cut(poly, lambda p: k*p[i]-offset)
            if not poly:
                break
        if poly:
            while len(poly) < 3:
                poly.append(poly[-1])
            for j in range(2, len(poly)):
                yield poly[0], poly[j-1], poly[j]


def point_edge(p, a, b):
    u, v = sub(b, a), sub(p, a)
    h, n = dot(u, v), norm2(u)
    if h <= 0:
        return norm2(v)
    if h >= n:
        return norm2(sub(p, b))
    return norm2(v) - Q(h*h, n)


def point_face(p, face):
    """Squared distance to a filled triangle (possibly clipped to a line)."""
    a, b, c = face
    n = cross(sub(b, a), sub(c, a))
    if norm2(n) and all(dot(cross(sub(v, u), sub(p, u)), n) >= 0
                        for u, v in edges(face)):
        return Q(dot(sub(p, a), n)**2, norm2(n))
    return min(point_edge(p, u, v) for u, v in edges(face))


def pierces(a, b, face):
    """Segment through a face. Coplanar cases are covered by edge distances."""
    p, q, r = face
    n = cross(sub(q, p), sub(r, p))
    u, v = dot(sub(a, p), n), dot(sub(b, p), n)
    if u*v > 0 or u == v:
        return False
    d = sub(b, a)
    signs = [dot(d, cross(sub(x, a), sub(y, a))) for x, y in edges(face)]
    return min(signs) >= 0 or max(signs) <= 0


def face_distance(f, g):
    if any(pierces(a, b, g) for a, b in edges(f)) or any(
            pierces(a, b, f) for a, b in edges(g)):
        return 0
    best = min(*(point_face(p, g) for p in f), *(point_face(p, f) for p in g))
    for a, b in edges(f):
        u = sub(b, a)
        for c, d in edges(g):
            v, w = sub(d, c), sub(c, a)
            n = cross(u, v)
            k = norm2(n)
            if k and 0 < dot(cross(w, v), n) < k and 0 < dot(cross(w, u), n) < k:
                best = min(best, Q(dot(n, w)**2, k))
    return best


class Tree:
    """Median split on the longest box axis. All pruning uses exact box gaps."""

    __slots__ = ("box", "faces", "children")

    def __init__(self, faces):
        self.box = bounds(p for f in faces for p in f)
        self.faces, self.children = (), ()
        if len(faces) <= 5:
            self.faces = faces
        else:
            low, high = self.box
            axis = max(range(len(low)), key=lambda i: high[i]-low[i])
            # Sums order triangles by their means. Clipped polygons may
            # have different corner counts, so compare exact means there.
            if len(low) == 2 and any(len(f) != 3 for f in faces):
                order = sorted(faces, key=lambda f: Q(sum(p[axis] for p in f), len(f)))
            else:
                order = sorted(faces, key=lambda f: sum(p[axis] for p in f))
            mid = len(order)//2
            self.children = Tree(order[:mid]), Tree(order[mid:])

    def nearby(self, box, limit, visit=None):
        if visit is not None:
            visit()
        if box_distance(self.box, box) <= limit:
            yield from self.faces
            for child in self.children:
                yield from child.nearby(box, limit, visit)

    def nearest(self, p, best=None, visit=None):
        if visit is not None:
            visit()
        if best and box_distance(self.box, (p, p)) >= best[0]:
            return best
        if visit is not None and self.faces:
            visit(len(self.faces))
        for f in self.faces:
            d = point_face(p, f)
            if best is None or d < best[0]:
                best = d, f
        for child in sorted(self.children, key=lambda t: box_distance(t.box, (p, p))):
            best = child.nearest(p, best, visit)
        return best
