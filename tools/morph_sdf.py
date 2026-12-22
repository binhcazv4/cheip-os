#!/usr/bin/env python3
"""The shapes of the MORPH eyes as one small signed distance atlas.

Every shape an eye can become (heart, star, the clock's digits...) is kept as
a 96x96 field of "how far is the outline": the GPU mixes two fields and the
outline flows from one shape to the other, sharp at any size, with nothing
computed on the phone. Run it only when a shape changes:
    python3 tools/morph_sdf.py
Writes shell/src/morph_atlas.bin (8x6 cells, one byte per texel) and prints
the widths of the digits for morph_engine.rs. Needs Pillow and numpy.
"""
import math, os, sys
import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CELL, INNER, SS = 96, 64, 8      # texels, texels of the 100x100 box, supersampling
SPREAD = 16                      # texels from the outline to 0 or 255
N = CELL * SS
U = INNER * SS / 100.0           # one unit of the 100x100 box in fine pixels
O = (CELL - INNER) / 2 * SS
W = 17.4                         # stroke width, units

def pt(x, y): return (O + x * U, O + y * U)

def stroke(pts, w=W):
    im = Image.new("L", (N, N), 0); d = ImageDraw.Draw(im)
    p = [pt(*a) for a in pts]; r = w * U / 2
    for a, b in zip(p, p[1:]):
        dx, dy = b[0] - a[0], b[1] - a[1]; l = math.hypot(dx, dy) or 1
        nx, ny = -dy / l * r, dx / l * r
        d.polygon([(a[0]+nx, a[1]+ny), (b[0]+nx, b[1]+ny), (b[0]-nx, b[1]-ny), (a[0]-nx, a[1]-ny)], fill=255)
    for a in p: d.ellipse([a[0]-r, a[1]-r, a[0]+r, a[1]+r], fill=255)
    return im

def join(*ims):
    out = np.zeros((N, N), np.uint8)
    for i in ims: out = np.maximum(out, np.asarray(i))
    return Image.fromarray(out)

def fill(pts, rnd=0):
    im = Image.new("L", (N, N), 0)
    ImageDraw.Draw(im).polygon([pt(*a) for a in pts], fill=255)
    return join(im, stroke(pts + pts[:1], rnd)) if rnd else im

def quad(a, c, b, n=40):
    return [((1-t)**2*a[0]+2*t*(1-t)*c[0]+t*t*b[0], (1-t)**2*a[1]+2*t*(1-t)*c[1]+t*t*b[1]) for t in (i/n for i in range(n+1))]

def cubic(a, c, e, b, n=24):
    return [tuple((1-t)**3*a[k]+3*t*(1-t)**2*c[k]+3*t*t*(1-t)*e[k]+t**3*b[k] for k in (0, 1)) for t in (i/n for i in range(n+1))]

def heart():
    p = [(50, 90), (12, 52)]
    for s in [((12,52),(-2,36),(12,8),(33,12)), ((33,12),(42,14),(47,20),(50,28)), ((50,28),(53,20),(58,14),(67,12)), ((67,12),(88,8),(102,36),(88,52))]:
        p += cubic(*s)
    return fill(p)

def star(n, r1, r2, rnd):
    return fill([(50 + (r1 if i % 2 == 0 else r2) * math.sin(math.pi*i/n), 50 - (r1 if i % 2 == 0 else r2) * math.cos(math.pi*i/n)) for i in range(2*n)], rnd)

def spiral():
    p = []
    for i in range(161):
        t = i / 160 * 2.15 * 2 * math.pi
        r = 2 + 38 * i / 160
        p.append((50 + r * math.cos(t), 50 + r * math.sin(t)))
    return stroke(p, 11)

FONT = os.path.join(ROOT, "shell/fonts/GoogleSansRounded-Bold.ttf")
def glyph(ch, ref="0"):
    """A character, the height of a digit = 100 units, in the middle"""
    f = ImageFont.truetype(FONT, 700)
    b = f.getbbox(ref); k = 100 * U / (b[3] - b[1])
    f = ImageFont.truetype(FONT, 700 * k)
    r = f.getbbox(ref); g = f.getbbox(ch)
    im = Image.new("L", (N, N), 0)
    top = r[1] if ch != "z" else (g[1] + g[3]) / 2 - (r[3] - r[1]) / 2
    ImageDraw.Draw(im).text((N/2 - (g[0]+g[2])/2, N/2 - (r[3]-r[1])/2 - top), ch, font=f, fill=255)
    return im, f.getlength(ch) / U / 100

def sdf(im):
    a = np.asarray(im) > 127
    e = np.zeros_like(a)
    e[:, 1:] |= a[:, 1:] != a[:, :-1]; e[1:, :] |= a[1:, :] != a[:-1, :]
    ys, xs = np.nonzero(e); P = np.stack([xs, ys], 1).astype(np.float32)
    c = (np.arange(CELL) + 0.5) * SS
    out = np.zeros((CELL, CELL), np.uint8)
    for j in range(CELL):
        q = np.stack([c, np.full(CELL, c[j])], 1).astype(np.float32)
        d = np.sqrt(((q[:, None, :] - P[None, :, :]) ** 2).sum(2).min(1)) / SS
        s = a[int(c[j]), c.astype(int)]
        out[j] = np.clip(127.5 + np.where(s, 1, -1) * d / SPREAD * 127.5, 0, 255).round()
    return out

def cut(a, b):
    return Image.fromarray(np.where(np.asarray(b) > 127, 0, np.asarray(a)).astype(np.uint8))

def disc(x, y, rx, ry=None):
    im = Image.new("L", (N, N), 0); ry = ry or rx
    ImageDraw.Draw(im).ellipse([*pt(x-rx, y-ry), *pt(x+rx, y+ry)], fill=255)
    return im

def polar(f, n=240):
    return fill([(50 + f(t) * math.sin(t), 50 - f(t) * math.cos(t)) for t in (2*math.pi*i/n for i in range(n))])

def drop():
    # a round bottom, two curves up to the tip
    return fill([(50, 2)] + cubic((50, 2), (56, 24), (82, 42), (82, 64)) + cubic((82, 64), (82, 86), (66, 98), (50, 98))
                + cubic((50, 98), (34, 98), (18, 86), (18, 64)) + cubic((18, 64), (18, 42), (44, 24), (50, 2)))

def flame():
    return fill(cubic((54, 0), (58, 22), (88, 36), (86, 66)) + cubic((86, 66), (84, 88), (68, 100), (50, 100))
                + cubic((50, 100), (28, 100), (14, 86), (14, 66)) + cubic((14, 66), (14, 50), (24, 42), (28, 30))
                + cubic((28, 30), (34, 36), (36, 40), (38, 46)) + cubic((38, 46), (46, 34), (52, 20), (54, 0)))

def almond(k):
    return fill(quad((2, 50), (50, 50 - k), (98, 50)) + quad((98, 50), (50, 50 + k), (2, 50)), 5)

def snow():
    out = []
    for i in range(3):
        c, s = math.cos(math.pi*i/3), math.sin(math.pi*i/3)
        r = lambda x, y: (50 + x*s + y*c, 50 - x*c + y*s)
        out.append(stroke([r(-44, 0), r(44, 0)], 10))
        for d in (1, -1): out.append(stroke([r(d*42, -15), r(d*27, 0), r(d*42, 15)], 8))
    return join(*out)

def note():
    return join(disc(26, 80, 18, 15), disc(76, 72, 18, 15), stroke([(39, 80), (39, 16), (89, 8), (89, 72)], 10),
                stroke([(39, 22), (89, 14)], 17))

def paw():
    return join(disc(50, 72, 29, 24), disc(14, 45, 11, 14), disc(36, 22, 12, 16), disc(64, 22, 12, 16), disc(86, 45, 11, 14))

# --- the 30 shapes of an eye (0 is the plain rounded eye, drawn by the GPU)
shapes = [
    None,
    stroke([(12, 72), (50, 30), (88, 72)]),                                  # 1 ^
    stroke(quad((10, 40), (50, 92), (90, 40))),                              # 2 u
    heart(),                                                                 # 3
    join(stroke([(18, 18), (82, 82)]), stroke([(82, 18), (18, 82)])),        # 4 X
    star(5, 45, 21, 9),                                                      # 5 star
    stroke([(18, 18), (80, 50), (18, 82)]),                                  # 6 >
    stroke([(82, 18), (20, 50), (82, 82)]),                                  # 7 <
    spiral(),                                                                # 8
    stroke([(8, 50), (92, 50)]),                                             # 9 line
    stroke(quad((10, 68), (50, 18), (90, 68))),                              # 10 arc
    fill([(6, 38), (94, 38)] + [(50 + 44*math.cos(t), 38 + 46*math.sin(t)) for t in (math.pi*i/60 for i in range(61))], 8),  # 11 half lid
    cut(disc(48, 50, 46), disc(70, 38, 38)),                                 # 12 crescent moon
    drop(),                                                                  # 13 drop
    fill([(50, 4), (90, 50), (50, 96), (10, 50)], 8),                        # 14 diamond
    star(4, 50, 15, 4),                                                      # 15 sparkle
    join(polar(lambda t: 35 + 13 * math.cos(5 * t))),                        # 16 flower
    join(disc(26, 62, 24), disc(74, 62, 24), disc(46, 42, 27), disc(66, 50, 22), fill([(26, 62), (74, 62), (74, 86), (26, 86)])),  # 17 cloud
    fill([(60, 4), (18, 56), (46, 56), (38, 96), (82, 40), (54, 40)], 6),    # 18 bolt
    flame(),                                                                 # 19 flame
    join(stroke([(50, 12), (50, 88)], 24), stroke([(12, 50), (88, 50)], 24)),  # 20 plus
    cut(disc(50, 50, 48), disc(50, 50, 27)),                                 # 21 ring
    cut(disc(48, 50, 47), fill([(50, 50), (110, 12), (110, 88)])),           # 22 pac
    join(fill(quad((50, 0), (92, 50), (50, 100)) + quad((50, 100), (8, 50), (50, 0)), 3)),  # 23 cat
    almond(66),                                                              # 24 almond
    fill([(50, 12), (92, 84), (8, 84)], 14),                                 # 25 triangle
    snow(),                                                                  # 26 snowflake
    stroke([(6 + 88*i/60, 50 + 15*math.sin(i/60*4*math.pi)) for i in range(61)], 15),  # 27 wave
    note(),                                                                  # 28 note
    paw(),                                                                   # 29 paw
    cut(heart(), stroke([(50, 14), (40, 34), (60, 50), (42, 66), (52, 98)], 9)),  # 30 broken heart
]
adv = []
for ch in "0123456789":
    g, a = glyph(ch); shapes.append(g); adv.append(a)                        # 31..40
for ch in "?!z": shapes.append(glyph(ch)[0])                                 # 41..43
ROWS = 6
atlas = np.zeros((ROWS * CELL, 8 * CELL), np.uint8)
for i, s in enumerate(shapes):
    if s is None: continue
    y, x = i // 8 * CELL, i % 8 * CELL
    atlas[y:y+CELL, x:x+CELL] = sdf(s)
out = os.path.join(ROOT, "shell/src/morph_atlas.bin")
open(out, "wb").write(atlas.tobytes())
print(out, atlas.size, "bytes; digit widths:", [round(a, 3) for a in adv])
if len(sys.argv) > 1: Image.fromarray(atlas).save(sys.argv[1])
