"""Build the three aicoder logo concepts as clean single-colour SVGs (viewBox 256)."""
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

def rounded(poly, radii):
    """Path for a convex polygon with each corner filleted by its radius."""
    n, d = len(poly), ""
    pts = []
    for i in range(n):
        p, v, q = poly[i - 1], poly[i], poly[(i + 1) % n]
        a1 = math.atan2(p[1] - v[1], p[0] - v[0]); a2 = math.atan2(q[1] - v[1], q[0] - v[0])
        ang = abs((a2 - a1 + math.pi) % (2 * math.pi) - math.pi)          # interior angle
        r = radii[i]
        t = r / math.tan(ang / 2)                                           # tangent distance
        lp = math.hypot(p[0] - v[0], p[1] - v[1]); lq = math.hypot(q[0] - v[0], q[1] - v[1])
        t = min(t, lp * 0.45, lq * 0.45); r = t * math.tan(ang / 2)
        s = (v[0] + (p[0] - v[0]) * t / lp, v[1] + (p[1] - v[1]) * t / lp)
        e = (v[0] + (q[0] - v[0]) * t / lq, v[1] + (q[1] - v[1]) * t / lq)
        pts.append((s, e, r))
    f = lambda x: f"{x:.2f}".rstrip("0").rstrip(".")
    d = f"M{f(pts[0][1][0])} {f(pts[0][1][1])}"
    for i in range(1, n + 1):
        s, e, r = pts[i % n]
        d += f"L{f(s[0])} {f(s[1])}A{f(r)} {f(r)} 0 0 1 {f(e[0])} {f(e[1])}"
    return d + "Z"

def svg(body, title):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256"><title>{title}</title>{body}</svg>\n'

# ---- A: Gem -- rounded diamond split by a 75-degree slash into two wedges (< / >)
def gem(gap=24, R=112, r_out=30, r_cut=7, cx=128, cy=128):
    dia = [(cx, cy - R), (cx + R, cy), (cx, cy + R), (cx - R, cy)]
    ang = math.radians(75)                      # slash direction: up-right at 75 deg
    nx, ny = math.sin(ang), math.cos(ang)       # normal to the slash line (pointing right/down)
    c0 = nx * cx + ny * cy
    left = clip(dia, nx, ny, c0 - gap / 2)
    right = clip(dia, -nx, -ny, -(c0 + gap / 2))
    def radii(poly):  # big radius on the diamond's own corners, small where the cut made a corner
        return [r_out if any(abs(p[0] - q[0]) < .01 and abs(p[1] - q[1]) < .01 for q in dia) else r_cut for p in poly]
    return f'<path d="{rounded(left, radii(left))}{rounded(right, radii(right))}"/>'

# ---- B: Cursor a -- ring bowl + a detached, taller cursor bar
def cursor_a(cx=100, cy=144, ro=70, w=34, gap=15, top=46):
    ri = ro - w
    bx = cx + ro + gap
    bar_bottom = cy + ro
    ring = (f"M{cx-ro} {cy}a{ro} {ro} 0 1 0 {2*ro} 0a{ro} {ro} 0 1 0 {-2*ro} 0Z"
            f"M{cx-ri} {cy}a{ri} {ri} 0 1 1 {2*ri} 0a{ri} {ri} 0 1 1 {-2*ri} 0Z")
    bar = f'<rect x="{bx}" y="{top}" width="{w}" height="{bar_bottom-top}" rx="{w/2}"/>'
    return f'<path fill-rule="evenodd" d="{ring}"/>{bar}'

# ---- C: Core -- solid core in a ring cut once along a slash
def core(ro=108, w=34, rc=34, gap=22, cx=128, cy=128):
    ri = ro - w
    ang = math.radians(60)
    # the ring as two arcs, each ending at the cut band's edges (offset +-gap/2 from the slash line)
    def pt(r, side, far):
        # point on circle radius r where the line parallel to the slash at offset side*gap/2 crosses it
        ux, uy = math.cos(ang), -math.sin(ang)         # slash direction (up-right)
        nx, ny = -uy, ux                                 # normal
        off = side * gap / 2
        along = math.sqrt(r * r - off * off) * far
        return (cx + nx * off + ux * along, cy + ny * off + uy * along)
    f = lambda v: f"{v:.2f}"
    paths = ""
    for side in (1, -1):
        o1, o2 = pt(ro, side, 1), pt(ro, side, -1)
        i1, i2 = pt(ri, side, 1), pt(ri, side, -1)
        sweep_o = 1 if side == 1 else 0
        paths += (f"M{f(o1[0])} {f(o1[1])}A{ro} {ro} 0 1 {sweep_o} {f(o2[0])} {f(o2[1])}"
                  f"L{f(i2[0])} {f(i2[1])}A{ri} {ri} 0 1 {1-sweep_o} {f(i1[0])} {f(i1[1])}Z")
    return f'<path d="{paths}"/><circle cx="{cx}" cy="{cy}" r="{rc}"/>'

open("a-gem.svg", "w").write(svg(gem(), "aicoder concept A: Gem"))
open("b-cursor-a.svg", "w").write(svg(cursor_a(), "aicoder concept B: Cursor a"))
open("c-core.svg", "w").write(svg(core(), "aicoder concept C: Core"))
print("built")

# ---- B (v2): Prompt bubble -- chat bubble with a ">" prompt and cursor cut out (real holes)
def thick_polyline(pts, h):
    """Outline of a 2-segment polyline (chevron) of half-width h with a mitred joint and round caps."""
    (ax, ay), (vx, vy), (bx, by) = pts
    def unit(x, y): l = math.hypot(x, y); return x / l, y / l
    u1 = unit(vx - ax, vy - ay); u2 = unit(bx - vx, by - vy)
    n1 = (u1[1], -u1[0]); n2 = (u2[1], -u2[0])          # left normals in y-down coords
    # outer side is where the two normals agree with the bisector away from the inside
    bis = unit(n1[0] + n2[0], n1[1] + n2[1])
    cosh = n1[0] * bis[0] + n1[1] * bis[1]
    mo = (vx + bis[0] * h / cosh, vy + bis[1] * h / cosh)
    mi = (vx - bis[0] * h / cosh, vy - bis[1] * h / cosh)
    f = lambda v: f"{v:.2f}"
    a_o = (ax + n1[0] * h, ay + n1[1] * h); a_i = (ax - n1[0] * h, ay - n1[1] * h)
    b_o = (bx + n2[0] * h, by + n2[1] * h); b_i = (bx - n2[0] * h, by - n2[1] * h)
    return (f"M{f(a_o[0])} {f(a_o[1])}L{f(mo[0])} {f(mo[1])}L{f(b_o[0])} {f(b_o[1])}"
            f"A{h} {h} 0 0 1 {f(b_i[0])} {f(b_i[1])}L{f(mi[0])} {f(mi[1])}L{f(a_i[0])} {f(a_i[1])}"
            f"A{h} {h} 0 0 1 {f(a_o[0])} {f(a_o[1])}Z")

def bubble():
    body = rounded([(24, 32), (232, 32), (232, 196), (24, 196)], [52, 52, 52, 52])
    tail = rounded([(52, 168), (116, 184), (40, 236)], [6, 6, 10])
    chev = thick_polyline([(78, 76), (118, 114), (78, 152)], 15)
    cursor = rounded([(134, 136), (182, 136), (182, 160), (134, 160)], [12, 12, 12, 12])
    return f'<path fill-rule="evenodd" d="{body}{chev}{cursor}"/><path d="{tail}"/>'

open("b-bubble.svg", "w").write(svg(bubble(), "aicoder concept B: Prompt bubble"))

# ---- A (v2): Gem with the slivers trimmed: steeper cut (80 deg), wider gap, cut tips rounded more
open("a-gem-v2.svg", "w").write(svg(gem(gap=26, R=112, r_out=30, r_cut=12), "aicoder concept A: Gem").replace("<path", "<path", 1))
print("built v2")

def gem3(gap=24, R=114, flat=22, r_out=30, r_cut=10, cx=128, cy=128, ang_deg=72):
    dia = [(cx, cy - R), (cx + R, cy), (cx, cy + R), (cx - R, cy)]
    ang = math.radians(ang_deg)
    nx, ny = math.sin(ang), math.cos(ang)
    c0 = nx * cx + ny * cy
    halves = [clip(dia, nx, ny, c0 - gap / 2), clip(dia, -nx, -ny, -(c0 + gap / 2))]
    out = ""
    for h in halves:
        h = clip(h, 0, -1, -(cy - R + flat))     # keep y >= top + flat
        h = clip(h, 0, 1, cy + R - flat)         # keep y <= bottom - flat
        rad = [r_out if any(abs(p[0] - q[0]) < .01 and abs(p[1] - q[1]) < .01 for q in dia) else r_cut for p in h]
        out += rounded(h, rad)
    return f'<path d="{out}"/>'

open("a-gem-v3.svg", "w").write(svg(gem3(), "aicoder concept A: Gem"))
print("built v3")

def bubble2():
    body = rounded([(24, 32), (232, 32), (232, 196), (24, 196)], [52, 52, 52, 52])
    tail = rounded([(52, 168), (116, 168 + 64 * math.tan(math.radians(15))), (40, 236)], [6, 6, 10])
    chev = thick_polyline([(78, 76), (116, 114), (78, 152)], 15)          # exact 45-degree arms
    cursor = rounded([(132, 136), (182, 136), (182, 160), (132, 160)], [12, 12, 12, 12])
    return f'<path fill-rule="evenodd" d="{body}{chev}{cursor}"/><path d="{tail}"/>'
open("b-bubble-v2.svg", "w").write(svg(bubble2(), "aicoder concept B: Prompt bubble"))
open("c-core-v2.svg", "w").write(svg(core(ro=100, w=32, rc=32, gap=22), "aicoder concept C: Core"))
print("built final concepts")
