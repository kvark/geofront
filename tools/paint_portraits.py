#!/usr/bin/env python3
"""Paint the Nori and Vesper cut-in busts (neutral and stress).

Original procedural painting: layered soft-brush strokes, skin gradients,
rim light, tapered hair strands clipped to the hair masses, iris gradients,
and plugsuit highlights. No image inputs and no traced references.
Writes assets/portraits/{nori,vesper}{,-stress}.png at 512x640.
"""
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageChops

SS = 2
W, H = 512, 640
OUT = Path(__file__).resolve().parents[1] / "assets" / "portraits"


def bez(p0, p1, p2, p3, n=24):
    pts = []
    for i in range(n + 1):
        t = i / n
        u = 1 - t
        pts.append((
            u**3 * p0[0] + 3 * u**2 * t * p1[0] + 3 * u * t**2 * p2[0] + t**3 * p3[0],
            u**3 * p0[1] + 3 * u**2 * t * p1[1] + 3 * u * t**2 * p2[1] + t**3 * p3[1],
        ))
    return pts


def curve(points, n=18):
    """Catmull-like chain of quadratics through points."""
    if len(points) < 2:
        return list(points)
    out = [points[0]]
    for i in range(len(points) - 1):
        a = points[i]
        b = points[i + 1]
        out.extend(bez(a, a, b, b, 4)[1:])
    return out


class Canvas:
    def __init__(self):
        self.im = Image.new("RGBA", (W * SS, H * SS), (0, 0, 0, 0))

    def P(self, pts):
        return [(x * SS, y * SS) for x, y in pts]

    def layer(self):
        return Image.new("RGBA", self.im.size, (0, 0, 0, 0))

    def over(self, layer, mask=None):
        if mask is not None:
            r, g, b, a = layer.split()
            a = Image.fromarray((np.array(a).astype(np.uint16) * np.array(mask) // 255).astype(np.uint8))
            layer = Image.merge("RGBA", (r, g, b, a))
        self.im = Image.alpha_composite(self.im, layer)

    def poly(self, pts, fill, mask=None):
        layer = self.layer()
        ImageDraw.Draw(layer).polygon(self.P(pts), fill=fill)
        self.over(layer, mask)

    def ellipse(self, box, fill, mask=None, blur=0):
        layer = self.layer()
        ImageDraw.Draw(layer).ellipse([v * SS for v in box], fill=fill)
        if blur:
            layer = layer.filter(ImageFilter.GaussianBlur(blur * SS))
        self.over(layer, mask)

    def soft_poly(self, pts, fill, blur, mask=None):
        layer = self.layer()
        ImageDraw.Draw(layer).polygon(self.P(pts), fill=fill)
        layer = layer.filter(ImageFilter.GaussianBlur(blur * SS))
        self.over(layer, mask)

    def stroke(self, pts, width, color, alpha=255, soft=0.4, taper=0.0, mask=None):
        layer = self.layer()
        d = ImageDraw.Draw(layer)
        n = max(1, len(pts) - 1)
        col = (*color, int(alpha))
        for i in range(n):
            t = i / n
            w = max(0.5, width * (1.0 - taper * t)) * SS
            a = (pts[i][0] * SS, pts[i][1] * SS)
            b = (pts[i + 1][0] * SS, pts[i + 1][1] * SS)
            d.line([a, b], fill=col, width=max(1, int(round(w))))
            r = w / 2
            d.ellipse([a[0] - r, a[1] - r, a[0] + r, a[1] + r], fill=col)
        if soft:
            layer = layer.filter(ImageFilter.GaussianBlur(soft * SS))
        self.over(layer, mask)

    def mask(self, pts):
        m = Image.new("L", self.im.size, 0)
        ImageDraw.Draw(m).polygon(self.P(pts), fill=255)
        return m

    def gradient(self, pts, top, bot, alpha=255):
        mask = self.mask(pts)
        arr = np.zeros((H * SS, W * SS, 4), np.uint8)
        ys = np.linspace(0, 1, H * SS)[:, None]
        for i in range(3):
            arr[:, :, i] = (top[i] + (bot[i] - top[i]) * ys).astype(np.uint8)
        arr[:, :, 3] = (np.array(mask).astype(np.uint16) * alpha // 255).astype(np.uint8)
        self.im = Image.alpha_composite(self.im, Image.fromarray(arr, "RGBA"))

    def finish(self):
        return self.im.resize((W, H), Image.Resampling.LANCZOS)


PILOTS = {
    "nori": dict(
        hair=(18, 28, 58), hair_mid=(36, 56, 102), hair_hi=(126, 164, 214),
        suit=(36, 140, 186), suit_dk=(14, 62, 102), suit_hi=(164, 224, 238),
        eye=(42, 132, 214), eye_dk=(12, 40, 88), long=False,
    ),
    "vesper": dict(
        hair=(118, 28, 32), hair_mid=(168, 46, 44), hair_hi=(238, 138, 108),
        suit=(172, 58, 134), suit_dk=(92, 26, 74), suit_hi=(238, 164, 208),
        eye=(206, 104, 36), eye_dk=(104, 38, 16), long=True,
    ),
}

# 3/4 head, turned toward screen right. The nose is part of the contour.
FACE = [
    (168, 184), (206, 132), (274, 118), (330, 146),
    (356, 190), (360, 232), (368, 262),
    (404, 292), (416, 306), (382, 316),
    (368, 326), (362, 346),
    (350, 372), (326, 402), (296, 422),
    (252, 406), (208, 366), (178, 316),
    (158, 262), (156, 216),
]


def paint(name, stress):
    p = PILOTS[name]
    c = Canvas()
    skin_lit = (252, 224, 204)
    skin = (236, 186, 166)
    skin_sh = (188, 122, 116)

    # ---- back hair ----
    if p["long"]:
        back = [
            (128, 230), (136, 132), (196, 68), (286, 50), (362, 82),
            (414, 150), (436, 250), (430, 390), (408, 530), (378, 636),
            (346, 560), (358, 400), (340, 250), (250, 176), (176, 230),
            (132, 330), (112, 280),
        ]
    else:
        back = [
            (118, 236), (128, 142), (188, 74), (276, 50), (354, 80),
            (404, 148), (416, 236), (400, 318), (372, 366),
            (350, 328), (322, 372), (292, 326), (258, 374),
            (226, 328), (192, 368), (156, 322), (122, 286),
        ]
    c.gradient(back, p["hair_mid"], p["hair"])
    hair_back = c.mask(back)

    # ---- suit ----
    suit = [
        (28, 640), (48, 528), (108, 470), (176, 446),
        (236, 438), (304, 444), (376, 474), (438, 536), (482, 640),
    ]
    c.gradient(suit, tuple(min(255, v + 22) for v in p["suit"]), p["suit_dk"])
    suit_mask = c.mask(suit)
    c.soft_poly([(62, 512), (150, 468), (176, 512), (92, 566)], (*p["suit_hi"], 120), 10, suit_mask)
    c.stroke(bez((70, 500), (118, 472), (156, 476), (188, 498)), 8, p["suit_hi"], 130, 3.0, mask=suit_mask)
    c.stroke(bez((330, 500), (380, 520), (420, 560), (446, 620)), 6, p["suit_dk"], 120, 3.0, mask=suit_mask)
    panel = [(198, 506), (296, 498), (308, 640), (186, 640)]
    c.gradient(panel, (248, 248, 252), (168, 176, 192))
    c.ellipse((228, 552, 270, 594), (202, 40, 38, 255))
    c.ellipse((236, 558, 252, 574), (255, 184, 168, 230))
    c.poly([(190, 454), (308, 446), (300, 498), (186, 506)], (*p["suit_dk"], 255))
    c.stroke([(198, 474), (294, 466)], 3.0, tuple(min(255, v + 50) for v in p["suit"]), 170, 0.7)

    # ---- neck ----
    neck = [(216, 368), (286, 360), (294, 462), (208, 468)]
    c.gradient(neck, skin, skin_sh)
    c.soft_poly([(216, 368), (286, 360), (290, 408), (212, 414)], (150, 88, 86, 130), 6, c.mask(neck))

    # ---- face ----
    c.gradient(FACE, skin_lit, skin)
    fm = c.mask(FACE)
    # warm subsurface on the near cheek
    c.ellipse((178, 292, 262, 366), (226, 132, 118, 70), fm, blur=12)
    # shadow on the turned cheek and under the jaw
    c.soft_poly([(332, 176), (366, 220), (372, 300), (348, 356), (322, 300), (326, 220)], (156, 88, 90, 100), 9, fm)
    c.soft_poly([(214, 376), (282, 414), (248, 428), (198, 396)], (160, 96, 94, 90), 7, fm)
    # forehead light
    c.ellipse((196, 160, 300, 236), (255, 240, 226, 70), fm, blur=14)
    # near ear
    c.ellipse((148, 248, 182, 318), (*skin_sh, 255))
    c.ellipse((156, 260, 174, 304), (204, 128, 120, 190))

    draw_eye(c, 232, 274, 38, 24, p, near=True, stress=stress)
    draw_eye(c, 338, 266, 16, 14, p, near=False, stress=stress)

    brow = p["hair"]
    if stress:
        c.stroke(bez((184, 236), (204, 230), (228, 240), (250, 252)), 5.4, brow, 235, 0.45, 0.35)
        c.stroke(bez((304, 250), (318, 238), (334, 232), (348, 236)), 4.0, brow, 225, 0.45, 0.3)
    else:
        c.stroke(bez((184, 242), (206, 228), (230, 226), (252, 234)), 5.0, brow, 225, 0.45, 0.4)
        c.stroke(bez((306, 234), (320, 226), (334, 224), (348, 230)), 3.6, brow, 215, 0.45, 0.35)

    # nose: bridge highlight and underside shadow, sitting on the turned side
    c.stroke(bez((300, 250), (330, 268), (366, 284), (392, 294)), 3.0, (255, 232, 216), 90, 1.2)
    c.stroke(bez((318, 292), (348, 306), (372, 308), (390, 300)), 2.6, (164, 96, 92), 170, 0.8)
    c.ellipse((352, 300, 366, 312), (176, 104, 98, 150), blur=1.2)

    if stress:
        c.poly([(274, 354), (326, 346), (320, 380), (278, 384)], (86, 28, 38, 255))
        c.stroke([(282, 360), (316, 354)], 2.2, (238, 216, 208), 220, 0.35)
        c.stroke(bez((272, 352), (298, 344), (316, 344), (328, 348)), 2.0, (112, 46, 54), 210, 0.35)
    else:
        c.stroke(bez((268, 358), (294, 366), (314, 360), (332, 350)), 3.0, (150, 64, 72), 230, 0.45)
        c.stroke(bez((276, 363), (298, 370), (316, 364), (328, 354)), 1.5, (210, 116, 112), 130, 0.5)

    # ---- front hair: smooth mass, then a few curved locks ----
    if p["long"]:
        front = [
            (150, 230), (142, 140), (196, 74), (280, 52), (354, 88),
            (398, 154), (386, 206), (350, 188), (318, 214),
            (286, 184), (250, 216), (214, 182), (180, 210), (158, 176),
        ]
        side = [(368, 176), (416, 226), (428, 360), (406, 510), (372, 600), (352, 440), (358, 270)]
    else:
        front = [
            (146, 226), (136, 138), (188, 72), (272, 50), (350, 82),
            (398, 146), (386, 204), (348, 184), (314, 212),
            (280, 180), (244, 214), (208, 180), (176, 208), (154, 174),
        ]
        side = [(364, 172), (408, 214), (402, 306), (374, 348), (354, 292), (356, 214)]
    c.gradient(front, p["hair_hi"], p["hair_mid"])
    c.gradient(side, p["hair_mid"], p["hair"])
    front_mask = ImageChops.lighter(c.mask(front), c.mask(side))
    hair_mask = ImageChops.lighter(hair_back, front_mask)

    locks = []
    # Broad curved locks across the crown, not parallel pinstripes.
    locks += [
        bez((250, 58), (210, 90), (176, 140), (156, 210)),
        bez((268, 56), (250, 100), (236, 150), (226, 206)),
        bez((286, 56), (310, 96), (332, 146), (346, 200)),
        bez((300, 60), (346, 100), (376, 150), (388, 206)),
        bez((230, 64), (196, 104), (168, 150), (150, 206)),
    ]
    if p["long"]:
        locks += [
            bez((150, 160), (128, 260), (122, 380), (136, 500)),
            bez((176, 150), (150, 280), (146, 420), (160, 560)),
            bez((390, 150), (418, 260), (416, 400), (392, 540)),
            bez((370, 170), (396, 300), (388, 440), (360, 580)),
            bez((404, 200), (426, 330), (414, 470), (386, 600)),
        ]
    else:
        locks += [
            bez((146, 170), (128, 230), (124, 290), (136, 340)),
            bez((176, 160), (156, 230), (150, 290), (158, 348)),
            bez((372, 160), (400, 220), (402, 280), (384, 336)),
            bez((348, 176), (376, 230), (374, 290), (356, 340)),
        ]
    for i, pts in enumerate(locks):
        c.stroke(pts, 11 if i < 5 else 9, p["hair"], 105, 1.6, 0.45, hair_mask)
        hi = [(x + 4, y - 1) for x, y in pts]
        c.stroke(hi, 3.2, p["hair_hi"], 120, 1.1, 0.7, hair_mask)
    # A few finer strands inside the locks.
    for i, pts in enumerate(locks[::2]):
        fine = [(x - 5, y + 2) for x, y in pts]
        c.stroke(fine, 1.6, p["hair_hi"], 90, 0.5, 0.8, hair_mask)
    c.stroke(bez((190, 108), (236, 78), (296, 72), (348, 102)), 12, p["hair_hi"], 70, 5.0, mask=hair_mask)

    # headset clips
    for (x, y, flip) in ((146, 200, -1), (376, 190, 1)):
        clip = [(x, y), (x + flip * 36, y + 6), (x + flip * 32, y + 32), (x - flip * 2, y + 24)]
        c.gradient(clip, (238, 70, 56), (132, 20, 26))
        c.ellipse((x + flip * 14 - 5, y + 11, x + flip * 14 + 5, y + 21), (255, 216, 188, 255))
        c.stroke([(x + flip * 4, y + 5), (x + flip * 28, y + 10)], 2.0, (255, 176, 156), 150, 0.4)

    # rim light
    rim = (255, 72, 58) if stress else (255, 220, 196)
    ra = 220 if stress else 140
    c.stroke(bez((350, 150), (372, 210), (404, 270), (392, 310)), 4.5, rim, ra, 1.1)
    c.stroke(bez((368, 330), (350, 370), (322, 400), (292, 416)), 3.2, rim, int(ra * 0.7), 1.2)
    if p["long"]:
        c.stroke(bez((408, 180), (430, 280), (420, 420), (392, 560)), 4.0, rim, int(ra * 0.65), 1.6)
    if stress:
        for (x, y, s) in ((346, 292, 1.0), (352, 328, 0.72), (196, 300, 0.68)):
            c.ellipse((x - 4.5 * s, y - 7.5 * s, x + 4.5 * s, y + 7.5 * s), (198, 228, 248, 225))
            c.ellipse((x - 1.8 * s, y - 4.2 * s, x + 0.6 * s, y - 0.6 * s), (255, 255, 255, 235))
        arr = np.array(c.im).astype(np.float32)
        arr[:, :, 0] = np.clip(arr[:, :, 0] * 1.05, 0, 255)
        arr[:, :, 1] *= 0.95
        arr[:, :, 2] *= 0.93
        c.im = Image.fromarray(arr.astype(np.uint8), "RGBA")
    return c.finish()


def draw_eye(c, cx, cy, ew, eh, p, near, stress):
    drop = 3.5 if stress else 0
    pts = [
        (cx - ew, cy + 2),
        (cx - ew * 0.3, cy - eh + drop),
        (cx + ew * 0.5, cy - eh * 0.72 + drop * 0.3),
        (cx + ew, cy + 1),
        (cx + ew * 0.28, cy + eh * 0.62),
        (cx - ew * 0.42, cy + eh * 0.5),
    ]
    c.poly(pts, (252, 248, 246, 255) if not stress else (255, 238, 234, 255))
    em = c.mask(pts)
    ir = eh * (0.82 if near else 0.66)
    iris = c.layer()
    d = ImageDraw.Draw(iris)
    for i in range(9, 0, -1):
        t = i / 9
        col = tuple(int(p["eye_dk"][k] + (p["eye"][k] - p["eye_dk"][k]) * (1 - t)) for k in range(3))
        rr = ir * t
        d.ellipse([(cx - rr * 0.82) * SS, (cy - rr) * SS, (cx + rr * 0.82) * SS, (cy + rr) * SS], fill=(*col, 255))
    pr = ir * 0.40
    d.ellipse([(cx - pr * 0.75) * SS, (cy - pr) * SS, (cx + pr * 0.75) * SS, (cy + pr) * SS], fill=(14, 10, 18, 255))
    c.over(iris, em)
    hr = ir * (0.30 if near else 0.22)
    c.ellipse((cx - ir * 0.34 - hr, cy - ir * 0.40 - hr, cx - ir * 0.34 + hr, cy - ir * 0.40 + hr), (255, 255, 255, 245), em)
    if near:
        c.ellipse((cx + ir * 0.16, cy + ir * 0.18, cx + ir * 0.34, cy + ir * 0.34), (255, 255, 255, 170), em)
    c.stroke(
        bez((cx - ew * 1.02, cy + 2 + drop), (cx - ew * 0.25, cy - eh * 1.08 + drop),
            (cx + ew * 0.45, cy - eh * 0.86 + drop * 0.3), (cx + ew * 1.06, cy - eh * 0.05)),
        3.8 if near else 2.6, (26, 16, 22), 245, 0.3,
    )


def save(im, path):
    q = im.quantize(colors=220, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.FLOYDSTEINBERG)
    q.save(path, optimize=True)
    return path.stat().st_size


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for name in ("nori", "vesper"):
        for stress in (False, True):
            im = paint(name, stress)
            path = OUT / f"{name}{'-stress' if stress else ''}.png"
            print(f"{path.name}: {save(im, path)} bytes")


if __name__ == "__main__":
    main()
