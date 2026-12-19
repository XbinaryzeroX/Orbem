"""orbem logo kit: final Gem mark, small-size cut, wordmark, lockups, colour versions and app icon art.
Run from this folder:  python -I build_final.py   (writes into final/)"""
import math, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lib_shapes import clip, rounded, rounded_rect, arc_cubics   # every curve is a cubic Bezier

VIOLET = "#5B4DFF"      # Orbem Violet (primary)
INK = "#14121F"         # near-black for text and one-colour dark
OUT = "final"
os.makedirs(OUT, exist_ok=True)

def gem_path(gap=24, R=114, flat=22, r_out=30, r_cut=10, cx=128, cy=128, ang_deg=75):
    dia = [(cx, cy - R), (cx + R, cy), (cx, cy + R), (cx - R, cy)]
    a = math.radians(ang_deg)
    nx, ny = math.sin(a), math.cos(a)
    c0 = nx * cx + ny * cy
    d = ""
    for h in (clip(dia, nx, ny, c0 - gap / 2), clip(dia, -nx, -ny, -(c0 + gap / 2))):
        h = clip(h, 0, -1, -(cy - R + flat))
        h = clip(h, 0, 1, cy + R - flat)
        rad = [r_out if any(abs(p[0] - q[0]) < .01 and abs(p[1] - q[1]) < .01 for q in dia) else r_cut for p in h]
        d += rounded(h, rad)
    return d

def svg(body, title, vb="0 0 256 256"):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}"><title>{title}</title>{body}</svg>\n'

def write(name, text):
    open(os.path.join(OUT, name), "w", encoding="utf-8").write(text)

GEM = gem_path()
# small-size cut (16-32 px): wider slash and flatter tips so the gap stays open
GEM_SMALL = gem_path(gap=34, R=116, flat=28, r_out=26, r_cut=10)

write("orbem-symbol.svg", svg(f'<path fill="{VIOLET}" d="{GEM}"/>', "orbem logo"))
write("orbem-symbol-black.svg", svg(f'<path d="{GEM}"/>', "orbem logo"))
write("orbem-symbol-white.svg", svg(f'<path fill="#fff" d="{GEM}"/>', "orbem logo"))
write("orbem-symbol-small.svg", svg(f'<path fill="{VIOLET}" d="{GEM_SMALL}"/>', "orbem logo (small sizes)"))

# app icon: white gem on a violet rounded tile (Windows squircle-ish radius), small cut for small sizes
def tile(gem_d, scale=0.66, radius=56, bg=VIOLET, fg="#fff"):
    s = scale; off = 128 * (1 - s)
    return svg(f'<path fill="{bg}" d="{rounded_rect(0, 0, 256, 256, radius)}"/>'
               f'<path fill="{fg}" transform="translate({off:.2f} {off:.2f}) scale({s})" d="{gem_d}"/>', "orbem app icon")
write("orbem-app-icon.svg", tile(GEM))
write("orbem-app-icon-small.svg", tile(GEM_SMALL, scale=0.74, radius=48))

# ---- wordmark "orbem": geometric lowercase built from rings and bars (outlines, no live text)
X, W, BASE = 116, 25, 200          # x-height, stroke, baseline
R = X / 2                          # bowl outer radius
TOPX, ASC = BASE - X, BASE - 172   # x-height top, ascender top
f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")

def circle(cx, cy, r, reverse=False):
    """A full circle as four cubic Bezier segments (reverse = counter-clockwise, for counters)."""
    a0, a1 = (0, -360) if reverse else (0, 360)
    return f"M{f(cx + r)} {f(cy)}" + arc_cubics(cx, cy, r, a0, a1) + "Z"

def ring(cx, cy, ro, ri):
    return circle(cx, cy, ro) + circle(cx, cy, ri, reverse=True)

def sector(cx, cy, ro, ri, a0, a1):
    """Annulus from angle a0 to a1 (degrees, screen coords: 0 = right, 90 = down), clockwise, all Bezier."""
    if a1 < a0:
        a1 += 360
    p = lambda r, a: (cx + r * math.cos(math.radians(a)), cy + r * math.sin(math.radians(a)))
    (x0, y0), (x2, y2) = p(ro, a0), p(ri, a1)
    return (f"M{f(x0)} {f(y0)}" + arc_cubics(cx, cy, ro, a0, a1) +
            f"L{f(x2)} {f(y2)}" + arc_cubics(cx, cy, ri, a1, a0) + "Z")

def bar(x, y0, y1, w=W):
    return f"M{f(x)} {f(y0)}H{f(x+w)}V{f(y1)}H{f(x)}Z"

def letters():
    """"orbem": each letter as nonzero paths (overlaps unite, counters are reversed sub-paths), optical spacing."""
    cy = BASE - R
    out, x = [], 0.0
    def put(d, width, gap_after):
        nonlocal x
        out.extend(d if isinstance(d, list) else [d]); x += width + gap_after
    ri = R - W
    rr = R * 0.92                                   # r shoulder radius
    # o
    put(ring(x + R, cy, R, ri), 2 * R, 17)
    # r: stem + shoulder growing out of the stem
    put([bar(x, TOPX, BASE), sector(x + rr, TOPX + rr, rr, rr - W, 180, 292)], rr * 1.55, 7)
    # b: ascender stem + bowl (mirror of d)
    put([bar(x, ASC, BASE), ring(x + R, cy, R, ri)], 2 * R, 15)
    # e: open ring + crossbar inside the counter
    put([sector(x + R, cy, R, ri, 28, 360), f"M{f(x+R-ri-0.5)} {f(cy-W/2)}H{f(x+2*R-5)}V{f(cy+W/2)}H{f(x+R-ri-0.5)}Z"], 2 * R, 24)
    # m: stem + two arches sharing the middle stem
    ra = 44
    put([bar(x, TOPX, BASE),
         sector(x + ra, TOPX + ra, ra, ra - W, 180, 360), bar(x + 2 * ra - W, TOPX + ra - 2, BASE),
         sector(x + 3 * ra - W, TOPX + ra, ra, ra - W, 180, 360), bar(x + 4 * ra - 2 * W, TOPX + ra - 2, BASE)],
        4 * ra - W, 0)
    return out, x

paths, width = letters()
WORD = "".join(f'<path fill="{{c}}" d="{d}"/>' for d in paths)   # filled per use below
word = lambda colour: WORD.replace("{c}", colour)
write("orbem-wordmark.svg", svg(word(INK), "orbem", f"-8 16 {f(width+16)} 196"))

# lockups. Letters run from the ascender (y=28) to the baseline (y=200): centre 114, height 172.
def horizontal(sym_fill, word_fill):
    s = 1.04                                  # gem ~10% taller than the ascender height
    tx, ty = -14 * s, 114 - 128 * s           # gem's left edge at 0, centred on the word
    wx = 242 * s + tx + 46                    # word starts after a gap of ~0.4 x-height
    return svg(f'<path fill="{sym_fill}" transform="translate({f(tx)} {f(ty)}) scale({s})" d="{GEM}"/>'
               f'<g transform="translate({f(wx)} 0)">{word(word_fill)}</g>', "orbem", f"-6 16 {f(wx + width + 12)} 196")
write("orbem-horizontal.svg", horizontal(VIOLET, INK))
write("orbem-horizontal-reversed.svg", horizontal("#fff", "#fff"))
write("orbem-horizontal-black.svg", horizontal("#000", "#000"))
ws = 0.6
write("orbem-stacked.svg", svg(
    f'<path fill="{VIOLET}" transform="translate({f((width*ws-256)/2)} 0)" d="{GEM}"/>'
    f'<g transform="translate(0 {f(236)}) scale({ws})">{word(INK)}</g>',
    "orbem", f"-10 20 {f(width*ws+20)} {f(236+200*ws)}"))
print("wrote", sorted(os.listdir(OUT)))
