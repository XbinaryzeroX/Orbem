"""Geometry helpers for the Orbem logo: half-plane clipping and filleted (rounded) polygons."""

import math

def clip(poly, nx, ny, c):
    """Keep the part of polygon where nx*x + ny*y <= c (Sutherland-Hodgman, one half-plane)."""
    out = []
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        da, db = nx * a[0] + ny * a[1] - c, nx * b[0] + ny * b[1] - c
        if da <= 0: out.append(a)
        if (da <= 0) != (db <= 0):
            t = da / (da - db)
            out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
    return out

SMOOTH = 0.3   # corner smoothing: how far (share of the radius) each corner curve starts earlier

def fmt(v):
    return f"{v:.2f}".rstrip("0").rstrip(".")

def rounded(poly, radii, smooth=SMOOTH):
    """Path for a convex polygon whose corners are smooth cubic Bezier curves.
    Each corner starts (1 + smooth) x the fillet's tangent distance from the vertex and pulls its two
    control points toward the vertex, so curvature builds up gradually (a "squircle" corner) instead of
    jumping from a straight edge to a circular arc."""
    n = len(poly)
    corners = []
    for i in range(n):
        p, v, q = poly[i - 1], poly[i], poly[(i + 1) % n]
        a1 = math.atan2(p[1] - v[1], p[0] - v[0]); a2 = math.atan2(q[1] - v[1], q[0] - v[0])
        ang = abs((a2 - a1 + math.pi) % (2 * math.pi) - math.pi)          # interior angle
        lp = math.hypot(p[0] - v[0], p[1] - v[1]); lq = math.hypot(q[0] - v[0], q[1] - v[1])
        t = radii[i] / math.tan(ang / 2) * (1 + smooth)                    # where the curve starts
        t = min(t, lp * 0.48, lq * 0.48)
        s = (v[0] + (p[0] - v[0]) * t / lp, v[1] + (p[1] - v[1]) * t / lp)
        e = (v[0] + (q[0] - v[0]) * t / lq, v[1] + (q[1] - v[1]) * t / lq)
        # control points on the edges toward the vertex: further in for sharper corners
        k = 0.55 + 0.25 * smooth + 0.1 * (1 - ang / math.pi)
        c1 = (s[0] + (v[0] - s[0]) * k, s[1] + (v[1] - s[1]) * k)
        c2 = (e[0] + (v[0] - e[0]) * k, e[1] + (v[1] - e[1]) * k)
        corners.append((s, c1, c2, e))
    d = f"M{fmt(corners[0][3][0])} {fmt(corners[0][3][1])}"
    for i in range(1, n + 1):
        s, c1, c2, e = corners[i % n]
        d += f"L{fmt(s[0])} {fmt(s[1])}C{fmt(c1[0])} {fmt(c1[1])} {fmt(c2[0])} {fmt(c2[1])} {fmt(e[0])} {fmt(e[1])}"
    return d + "Z"

def arc_cubics(cx, cy, r, a0, a1):
    """Circular arc from angle a0 to a1 (degrees; y down, so increasing = clockwise) as cubic Bezier
    segments of at most 90 degrees each (control length 4/3 tan(delta/4) r: within 0.03% of a circle)."""
    n = max(1, math.ceil(abs(a1 - a0) / 90 - 1e-9))
    step = (a1 - a0) / n
    out = ""
    for i in range(n):
        t0, t1 = math.radians(a0 + i * step), math.radians(a0 + (i + 1) * step)
        h = 4 / 3 * math.tan((t1 - t0) / 4) * r
        p0 = (cx + r * math.cos(t0), cy + r * math.sin(t0)); p1 = (cx + r * math.cos(t1), cy + r * math.sin(t1))
        c1 = (p0[0] - h * math.sin(t0), p0[1] + h * math.cos(t0))
        c2 = (p1[0] + h * math.sin(t1), p1[1] - h * math.cos(t1))
        out += f"C{fmt(c1[0])} {fmt(c1[1])} {fmt(c2[0])} {fmt(c2[1])} {fmt(p1[0])} {fmt(p1[1])}"
    return out

def rounded_rect(x, y, w, h, r, smooth=SMOOTH):
    return rounded([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], [r] * 4, smooth)
