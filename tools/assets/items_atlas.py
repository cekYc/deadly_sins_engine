"""Eşya ikonları + otomasyon blokları (block.png atlasının devamı).

İkonlar 4x çözünürlükte vektör olarak çizilir, yumuşatılarak 32 px'e indirilir
ve okunabilirlik için 1 px koyu kontur alır (modern piksel-ikon görünümü).
"""

import math

import numpy as np

from blocks_atlas import TILES, metal_rgb, planks, stone_rgb, tile
from texlib import (T, Icon, bevel_mask, c, mix, ramp, rgba, shade, tile_from_rgb,
                    tile_noise, white)

# Malzeme renkleri: (koyu, orta, açık, parlama)
MATS = {
    "flint": ("#2b2d33", "#4a4e57", "#7a808c", "#c9d0dc"),
    "copper": ("#7a3414", "#c0642c", "#ec9a58", "#ffe0b8"),
    "iron": ("#5a6068", "#9aa2ab", "#d2d8de", "#ffffff"),
    "obsidian": ("#120a1c", "#2e1b47", "#5a3a8a", "#c8a8ff"),
}

HANDLE = ("#4a2e17", "#8a5a30", "#b98450")


def handle(ic, x0, y0, x1, y1, w=2.6):
    ic.paint(ic.mask_line(x0, y0, x1, y1, w), ic.gradient(c(HANDLE[2]), c(HANDLE[0]), 45))
    ic.paint(ic.mask_line(x0 + 0.4, y0 - 0.4, x1 + 0.4, y1 - 0.4, w * 0.35), c(HANDLE[2]), 0.6)


def mat_grad(ic, mat, angle=135):
    m = MATS[mat]
    return ic.gradient(c(m[2]), c(m[0]), angle)


def sword(mat):
    ic = Icon()
    m = MATS[mat]
    # bıçak (sağ üst → sol alt çapraz)
    blade = [(26.5, 3.0), (29.0, 5.5), (12.5, 22.0), (10.0, 19.5)]
    ic.paint(ic.mask_poly(blade), mat_grad(ic, mat))
    ic.paint(ic.mask_line(27.0, 5.0, 11.8, 20.2, 0.9), c(m[3]), 0.8)  # sırt parlaması
    # siper
    ic.paint(ic.mask_line(7.5, 17.0, 15.0, 24.5, 3.0), ic.gradient(c("#e8c86a"), c("#8a6a24")))
    handle(ic, 10.5, 21.5, 5.0, 27.0, 3.0)
    ic.paint(ic.mask_ellipse(4.2, 27.8, 2.0, 2.0), c("#e8c86a"))
    return ic.to_tile()


def axe(mat):
    ic = Icon()
    m = MATS[mat]
    handle(ic, 8, 29, 23, 5)
    head = [(16.5, 4.0), (25.5, 3.0), (29.5, 9.0), (27.0, 15.5), (20.5, 12.0), (17.5, 9.5)]
    ic.paint(ic.mask_poly(head), mat_grad(ic, mat, 160))
    ic.paint(ic.mask_line(26.0, 3.8, 29.2, 9.5, 1.0), c(m[3]), 0.85)
    return ic.to_tile()


def pickaxe(mat):
    ic = Icon()
    m = MATS[mat]
    handle(ic, 6, 28, 22, 8)
    head = [(7.0, 6.5), (14.0, 3.0), (22.0, 2.8), (29.0, 7.0), (29.5, 10.0), (23.5, 7.5), (18.5, 7.2), (12.0, 9.5), (7.5, 9.0)]
    ic.paint(ic.mask_poly(head), mat_grad(ic, mat, 100))
    ic.paint(ic.mask_line(14.0, 3.8, 22.0, 3.6, 0.9), c(m[3]), 0.8)
    return ic.to_tile()


def shovel(mat):
    ic = Icon()
    m = MATS[mat]
    handle(ic, 5, 29, 19, 13)
    ic.paint(ic.mask_line(3.5, 27.5, 7.5, 31.0, 2.2), c(HANDLE[0]))
    blade = [(18.0, 10.5), (23.5, 3.5), (28.5, 3.0), (28.5, 8.0), (21.0, 14.0)]
    ic.paint(ic.mask_poly(blade), mat_grad(ic, mat, 120))
    ic.paint(ic.mask_line(24.0, 4.2, 27.6, 4.0, 0.9), c(m[3]), 0.8)
    return ic.to_tile()


def hoe(mat):
    ic = Icon()
    m = MATS[mat]
    handle(ic, 7, 29, 21, 6)
    blade = [(17.0, 5.0), (29.0, 4.0), (29.5, 8.5), (25.5, 8.0), (19.0, 8.8)]
    ic.paint(ic.mask_poly(blade), mat_grad(ic, mat, 90))
    ic.paint(ic.mask_line(19.0, 5.2, 28.6, 4.6, 0.8), c(m[3]), 0.8)
    return ic.to_tile()


for idx, (fn, mat) in {
    73: (sword, "flint"), 74: (axe, "flint"), 75: (pickaxe, "flint"),
    96: (sword, "copper"), 97: (axe, "copper"), 98: (pickaxe, "copper"),
    99: (sword, "iron"), 100: (axe, "iron"), 101: (pickaxe, "iron"),
    103: (sword, "obsidian"), 104: (axe, "obsidian"), 105: (pickaxe, "obsidian"),
    145: (shovel, "flint"), 146: (shovel, "copper"), 147: (shovel, "iron"), 148: (shovel, "obsidian"),
    149: (hoe, "flint"), 150: (hoe, "copper"), 151: (hoe, "iron"), 152: (hoe, "obsidian"),
}.items():
    TILES[idx] = ((lambda f, m: (lambda i: f(m)))(fn, mat), idx)


# ----------------------------------------------------------------------------
#  Zırh
# ----------------------------------------------------------------------------

def armor(mat, piece):
    ic = Icon()
    m = MATS[mat]
    g = mat_grad(ic, mat, 120)
    if piece == "helmet":
        ic.paint(ic.mask_ellipse(16, 17, 12, 11) * (ic.yy < 20), g)
        ic.paint(ic.mask_poly([(4, 17), (28, 17), (28, 24), (24, 24), (24, 20), (8, 20), (8, 24), (4, 24)]), g)
        ic.paint(ic.mask_line(9, 9, 15, 7, 1.2), c(m[3]), 0.7)
        ic.paint(ic.mask_line(16, 6, 16, 18, 1.4), shade(c(m[0])[None, None, :], 0.1)[0, 0], 0.6)
    elif piece == "chest":
        body = [(6, 5), (12, 4), (16, 7), (20, 4), (26, 5), (30, 11), (26, 14), (25, 29), (7, 29), (6, 14), (2, 11)]
        ic.paint(ic.mask_poly(body), g)
        ic.paint(ic.mask_line(16, 8, 16, 28, 1.0), c(m[0]), 0.6)
        ic.paint(ic.mask_line(9, 12, 13, 22, 1.0), c(m[3]), 0.55)
    elif piece == "legs":
        ic.paint(ic.mask_poly([(7, 4), (25, 4), (26, 29), (19, 29), (16, 13), (13, 29), (6, 29)]), g)
        ic.paint(ic.mask_poly([(7, 4), (25, 4), (25, 8), (7, 8)]), shade(c(m[1])[None, None, :], -0.2)[0, 0])
        ic.paint(ic.mask_line(9, 10, 9, 26, 1.0), c(m[3]), 0.55)
    else:  # kolluk (bileklik çifti)
        for x in (10, 22):
            ic.paint(ic.mask_poly([(x - 5, 9), (x + 5, 8), (x + 5.5, 24), (x - 5.5, 25)]), g)
            ic.paint(ic.mask_line(x - 4.5, 12, x + 4.5, 11.5, 1.2), c(m[0]), 0.6)
            ic.paint(ic.mask_line(x - 4.5, 21, x + 4.5, 20.5, 1.2), c(m[0]), 0.6)
            ic.paint(ic.mask_line(x - 3, 14, x - 3, 19, 0.9), c(m[3]), 0.6)
    return ic.to_tile()


for base, mat in ((106, "copper"), (110, "iron")):
    for k, piece in enumerate(("helmet", "chest", "legs", "bracers")):
        TILES[base + k] = ((lambda m, p: (lambda i: armor(m, p)))(mat, piece), base + k)


# ----------------------------------------------------------------------------
#  Malzemeler
# ----------------------------------------------------------------------------

def nugget(seed, cols, glint, n=1, size=8.5):
    ic = Icon()
    rng = np.random.default_rng(seed)
    centers = [(16, 17)] if n == 1 else [(12, 19), (20, 14), (21, 22)][:n]
    for (cx, cy) in centers:
        pts = []
        k = 9
        for j in range(k):
            a = j * 2 * math.pi / k + rng.random() * 0.3
            r = size * (0.75 + rng.random() * 0.35) * (1.0 if n == 1 else 0.62)
            pts.append((cx + math.cos(a) * r, cy + math.sin(a) * r * 0.85))
        ic.paint(ic.mask_poly(pts), ic.gradient(c(cols[2]), c(cols[0]), 135))
        ic.paint(ic.mask_poly([(cx - 1, cy - 2), (cx + 3, cy - 4), (cx + 1, cy + 1)]), c(cols[1]), 0.7)
        ic.paint(ic.mask_ellipse(cx - size * 0.3 * (1 if n == 1 else 0.6), cy - size * 0.3 * (1 if n == 1 else 0.6), 1.2, 0.9), c(glint), 0.9)
    return ic.to_tile()


@tile(86)
def coal(i):
    return nugget(8600, ("#09090b", "#26262c", "#45454f"), "#9a9aae", n=1, size=9)


@tile(87)
def raw_copper(i):
    return nugget(8700, ("#7a3414", "#c0642c", "#f0a060"), "#ffe2c2", n=3, size=9)


@tile(88)
def raw_iron(i):
    return nugget(8800, ("#6e5a48", "#b39378", "#e6cdb4"), "#ffffff", n=3, size=9)


@tile(89)
def obsidian_shard(i):
    ic = Icon()
    ic.paint(ic.mask_poly([(10, 28), (6, 15), (14, 4), (24, 9), (27, 22), (18, 29)]), ic.gradient(c("#5a3a8a"), c("#0e0816"), 120))
    ic.paint(ic.mask_poly([(14, 4), (18, 16), (10, 28), (6, 15)]), c("#2e1b47"), 0.5)
    ic.paint(ic.mask_line(14.5, 6, 17.5, 15, 1.0), c("#c8a8ff"), 0.8)
    return ic.to_tile()


@tile(102)
def sharp_obsidian(i):
    ic = Icon()
    ic.paint(ic.mask_poly([(6, 27), (26, 4), (28, 6), (9, 29)]), ic.gradient(c("#6a4a9a"), c("#120a1c"), 135))
    ic.paint(ic.mask_line(25.5, 5.8, 8.0, 26.5, 0.8), c("#e0ccff"), 0.85)
    return ic.to_tile()


@tile(69)
def flint(i):
    ic = Icon()
    ic.paint(ic.mask_poly([(8, 24), (6, 14), (13, 6), (24, 7), (27, 17), (20, 26)]), ic.gradient(c("#6a707c"), c("#1f2126"), 135))
    for (a, b) in [((13, 6), (15, 16)), ((15, 16), (8, 24)), ((15, 16), (27, 17))]:
        ic.paint(ic.mask_line(a[0], a[1], b[0], b[1], 0.8), c("#9aa2b0"), 0.6)
    return ic.to_tile()


@tile(84)
def sharp_flint(i):
    ic = Icon()
    ic.paint(ic.mask_poly([(7, 26), (24, 5), (27, 8), (12, 27)]), ic.gradient(c("#7d8491"), c("#22252b"), 135))
    ic.paint(ic.mask_line(24.0, 6.5, 8.5, 25.5, 0.8), c("#d6dde8"), 0.85)
    return ic.to_tile()


@tile(70)
def pebble(i):
    ic = Icon()
    ic.paint(ic.mask_ellipse(16, 19, 9, 6.5, rot=-0.2), ic.gradient(c("#a5a9ae"), c("#55595e"), 120))
    ic.paint(ic.mask_ellipse(13, 16.5, 3, 1.6, rot=-0.2), c("#d4d8dc"), 0.7)
    return ic.to_tile()


@tile(71)
def stick(i):
    ic = Icon()
    handle(ic, 7, 27, 25, 5, 2.8)
    ic.paint(ic.mask_line(16, 16, 20, 17.5, 1.4), c(HANDLE[1]))
    return ic.to_tile()


@tile(72)
def plant_rope(i):
    ic = Icon()
    for k, (r, col) in enumerate([(11, "#3f7a2e"), (8, "#5a9a3a"), (5, "#7ab54a")]):
        ic.paint(ic.mask_ellipse(16, 16, r + 1.4, r + 1.4) - ic.mask_ellipse(16, 16, r - 1.0, r - 1.0), c(col))
    ic.paint(ic.mask_line(25, 18, 30, 27, 2.0), c("#5a9a3a"))
    return ic.to_tile()


@tile(142)
def leather(i):
    ic = Icon()
    pts = [(6, 8), (12, 5), (20, 6), (27, 4), (28, 13), (25, 21), (27, 28), (17, 26), (9, 28), (5, 20), (7, 14)]
    ic.paint(ic.mask_poly(pts), ic.gradient(c("#c48a52"), c("#6e4222"), 120))
    n = Icon()
    ic.paint(ic.mask_line(9, 9, 24, 24, 0.7), c("#e8b07a"), 0.35)
    return ic.to_tile()


# ----------------------------------------------------------------------------
#  Kullanım eşyaları
# ----------------------------------------------------------------------------

@tile(114)
def lighter(i):
    ic = Icon()
    ic.paint(ic.mask_poly([(7, 13), (17, 13), (17, 29), (7, 29)]), ic.gradient(c("#d0d6dc"), c("#5a6068"), 120))
    ic.paint(ic.mask_poly([(7, 13), (17, 13), (17, 16), (7, 16)]), c("#3a3e44"))
    ic.paint(ic.mask_ellipse(12, 10, 2.2, 2.2), c("#2b2d33"))
    # alev
    ic.paint(ic.mask_poly([(19, 14), (21, 6), (24, 2), (26, 8), (25, 14)]), c("#ff7a1a"))
    ic.paint(ic.mask_poly([(20.5, 14), (22, 8), (24, 6), (24.5, 14)]), c("#ffe27a"))
    return ic.to_tile()


def bucket(mat, water):
    ic = Icon()
    m = MATS[mat]
    ic.paint(ic.mask_poly([(6, 10), (26, 10), (23, 29), (9, 29)]), ic.gradient(c(m[2]), c(m[0]), 0))
    ic.paint(ic.mask_ellipse(16, 10, 10, 3.2), c(m[0]))
    if water:
        ic.paint(ic.mask_ellipse(16, 10.4, 8.6, 2.4), ic.gradient(c("#6ab8ff"), c("#1c5aa8"), 90))
        ic.paint(ic.mask_ellipse(13, 9.8, 3, 0.8), c("#d8f0ff"), 0.8)
    else:
        ic.paint(ic.mask_ellipse(16, 10.4, 8.6, 2.4), shade(c(m[0])[None, None, :], -0.4)[0, 0])
    # sap
    ic.paint(ic.mask_ellipse(16, 9, 11, 7.5) * (ic.yy < 9) - ic.mask_ellipse(16, 9, 9.8, 6.4) * (ic.yy < 9), c(m[1]))
    ic.paint(ic.mask_line(9, 14, 9.6, 26, 0.9), c(m[3]), 0.6)
    return ic.to_tile()


@tile(115)
def copper_bucket(i):
    return bucket("copper", False)


@tile(116)
def iron_bucket(i):
    return bucket("iron", False)


@tile(143)
def copper_bucket_water(i):
    return bucket("copper", True)


@tile(144)
def iron_bucket_water(i):
    return bucket("iron", True)


@tile(117)
def shears(i):
    ic = Icon()
    for s in (-1, 1):
        ic.paint(ic.mask_line(16, 16, 16 + s * 6.5, 4, 2.6), ic.gradient(c("#e4e9ee"), c("#7a828c")))
        ic.paint(ic.mask_ellipse(16 - s * 6, 24, 4.2, 4.2) - ic.mask_ellipse(16 - s * 6, 24, 2.4, 2.4), c("#c0392b"))
        ic.paint(ic.mask_line(16, 16, 16 - s * 4.5, 21, 2.2), c("#c0392b"))
    ic.paint(ic.mask_ellipse(16, 16, 1.6, 1.6), c("#2b2d33"))
    return ic.to_tile()


@tile(170)
def spyglass(i):
    ic = Icon()
    ic.paint(ic.mask_line(7, 25, 25, 7, 6.0), ic.gradient(c("#e9b26a"), c("#7a4a1e")))
    ic.paint(ic.mask_line(5.5, 26.5, 10.5, 21.5, 7.2), ic.gradient(c("#5a5f66"), c("#2a2d32")))
    ic.paint(ic.mask_line(18, 14, 22, 10, 7.0), ic.gradient(c("#5a5f66"), c("#2a2d32")))
    ic.paint(ic.mask_ellipse(26.2, 5.8, 2.6, 2.6), c("#9fd8ff"))
    ic.paint(ic.mask_line(9, 21, 21, 9, 1.0), c("#fff0d0"), 0.5)
    return ic.to_tile()


@tile(171)
def map_item(i):
    ic = Icon()
    ic.paint(ic.mask_poly([(4, 6), (28, 4), (29, 27), (5, 28)]), ic.gradient(c("#f3e6c4"), c("#c8b48a"), 120))
    rng = np.random.default_rng(17100)
    for k in range(5):
        x, y = 8 + rng.random() * 16, 8 + rng.random() * 16
        ic.paint(ic.mask_ellipse(x, y, 3 + rng.random() * 2, 2 + rng.random() * 2), c("#7fb069"), 0.7)
    ic.paint(ic.mask_ellipse(19, 20, 4, 2.5), c("#6a9ed8"), 0.8)
    for t in np.linspace(0, 1, 7):
        x = 8 + t * 15
        y = 22 - t * 12 + math.sin(t * 9) * 2
        ic.paint(ic.mask_ellipse(x, y, 0.7, 0.7), c("#b23a2a"))
    ic.paint(ic.mask_line(21, 9, 25, 13, 1.2), c("#b23a2a"))
    ic.paint(ic.mask_line(25, 9, 21, 13, 1.2), c("#b23a2a"))
    ic.paint(ic.mask_line(4, 6, 28, 4, 1.0), c("#9a855f"))
    return ic.to_tile()


# ----------------------------------------------------------------------------
#  Yiyecekler
# ----------------------------------------------------------------------------

@tile(61)
def apple(i):
    ic = Icon()
    body = ic.mask_ellipse(12, 18, 8.5, 9.5) + ic.mask_ellipse(20, 18, 8.5, 9.5)
    ic.paint(np.clip(body, 0, 1), ic.gradient(c("#ff5a4a"), c("#9a1418"), 120))
    ic.paint(ic.mask_ellipse(10.5, 14, 2.4, 3.2, rot=0.4), c("#ffd0c8"), 0.75)
    ic.paint(ic.mask_line(16, 10, 17.5, 4, 1.6), c("#5a3a1e"))
    ic.paint(ic.mask_ellipse(21, 6, 4.2, 2.0, rot=-0.5), c("#4f9a3a"))
    return ic.to_tile()


@tile(136)
def wheat(i):
    ic = Icon()
    # çapraz duran üç başak demeti: saplar sol altta toplanır, başaklar sağ üstte
    for k, (tx, ty) in enumerate(((19, 4), (24, 7), (27, 12))):
        ic.paint(ic.mask_line(6, 27, tx - 3, ty + 6, 1.3), c("#b8922e"))
        ax, ay = tx - 3, ty + 6
        for j in range(4):
            t = j / 4
            px = ax + (tx - ax) * t
            py = ay + (ty - ay) * t
            for s in (-1, 1):
                ic.paint(ic.mask_ellipse(px + s * 1.3, py + s * 1.3, 1.5, 2.2, rot=0.8),
                         c("#f2d06a") if (j + k) % 2 else c("#dcb24a"))
        ic.paint(ic.mask_ellipse(tx, ty, 1.3, 2.0, rot=0.8), c("#f6dc84"))
    ic.paint(ic.mask_line(8.5, 21, 12.5, 25, 2.2), c("#8a5a2a"))  # bağ
    return ic.to_tile()


@tile(137)
def seeds(i):
    ic = Icon()
    rng = np.random.default_rng(13700)
    for k in range(7):
        x, y = 9 + rng.random() * 14, 9 + rng.random() * 14
        ic.paint(ic.mask_ellipse(x, y, 2.4, 1.5, rot=rng.random() * 3), ic.gradient(c("#c9e07a"), c("#5a8a2a")))
    return ic.to_tile()


@tile(138)
def potato(i):
    ic = Icon()
    ic.paint(ic.mask_ellipse(16, 17, 11, 8, rot=-0.3), ic.gradient(c("#e2b878"), c("#8a5e2e"), 120))
    for (x, y) in [(11, 15), (19, 13), (21, 20), (14, 21)]:
        ic.paint(ic.mask_ellipse(x, y, 0.9, 0.7), c("#6a4422"))
    return ic.to_tile()


@tile(139)
def tomato(i):
    ic = Icon()
    ic.paint(ic.mask_ellipse(16, 18, 11, 9.5), ic.gradient(c("#ff6a4a"), c("#a8141a"), 120))
    ic.paint(ic.mask_ellipse(12, 14.5, 2.6, 1.6, rot=0.4), c("#ffd8cc"), 0.7)
    for a in range(5):
        ang = a * 2 * math.pi / 5 - math.pi / 2
        ic.paint(ic.mask_line(16, 9.5, 16 + math.cos(ang) * 5, 9.5 + math.sin(ang) * 2.4, 1.4), c("#3f8a2e"))
    return ic.to_tile()


@tile(140)
def bread(i):
    ic = Icon()
    ic.paint(ic.mask_ellipse(16, 18, 13, 8, rot=-0.15), ic.gradient(c("#e8b366"), c("#8a4e1e"), 100))
    for k in range(3):
        x = 10 + k * 6
        ic.paint(ic.mask_line(x - 1.5, 14 + k * 0.4, x + 2.5, 17 + k * 0.4, 1.4), c("#f3d39a"))
    return ic.to_tile()


def meat(kind, cooked):
    ic = Icon()
    raw = {"chicken": ("#f4b8a8", "#c97a6a"), "pork": ("#f29aa0", "#c25a64"),
           "beef": ("#d8424a", "#8a1a22"), "mutton": ("#d85a5a", "#8e2a2e")}[kind]
    cook = {"chicken": ("#e8a85a", "#8a4e1e"), "pork": ("#d8945a", "#7a3e1e"),
            "beef": ("#9a5a32", "#4a2210"), "mutton": ("#b06a3e", "#5a2a14")}[kind]
    hi, lo = cook if cooked else raw
    if kind == "chicken":
        ic.paint(ic.mask_line(9, 24, 15, 18, 3.0), c("#f2ece0"))
        ic.paint(ic.mask_ellipse(7.5, 25.5, 2.2, 2.2), c("#f2ece0"))
        ic.paint(ic.mask_ellipse(19, 13, 9, 7.5, rot=-0.7), ic.gradient(c(hi), c(lo), 120))
    else:
        ic.paint(ic.mask_ellipse(16, 16, 12, 9, rot=-0.3), ic.gradient(c(hi), c(lo), 120))
        fat = "#f6e8d8" if not cooked else "#e8c89a"
        ic.paint(ic.mask_ellipse(16, 16, 12, 9, rot=-0.3) - ic.mask_ellipse(16.6, 15.4, 10.4, 7.4, rot=-0.3), c(fat), 0.9)
        if kind == "beef" or kind == "mutton":
            ic.paint(ic.mask_ellipse(11, 18, 2.4, 2.4), c("#f2ece0"))
            ic.paint(ic.mask_ellipse(11, 18, 1.0, 1.0), c("#c9b8a0"))
    if cooked:
        for k in range(3):
            ic.paint(ic.mask_line(10 + k * 5, 11 + k, 14 + k * 5, 18 + k, 1.0), c("#3a1a0a"), 0.45)
    return ic.to_tile()


for base, kind in ((153, "chicken"), (155, "pork"), (157, "beef"), (159, "mutton")):
    TILES[base] = ((lambda k: (lambda i: meat(k, False)))(kind), base)
    TILES[base + 1] = ((lambda k: (lambda i: meat(k, True)))(kind), base + 1)


# ============================================================================
#  YENİ HÜCRELER (172+): öğütülmüş ürünler, kemik, otomasyon blokları
# ============================================================================

@tile(172)
def bone(i):
    ic = Icon()
    ic.paint(ic.mask_line(9, 23, 23, 9, 4.0), ic.gradient(c("#fbf6ea"), c("#c9bea6")))
    for (x, y) in ((7, 21.5), (10.5, 25), (21.5, 7), (25, 10.5)):
        ic.paint(ic.mask_ellipse(x, y, 3.2, 3.2), ic.gradient(c("#fbf6ea"), c("#c9bea6")))
    return ic.to_tile()


def powder(cols, seed, sack=False):
    ic = Icon()
    if sack:
        ic.paint(ic.mask_poly([(8, 12), (24, 12), (27, 28), (5, 28)]), ic.gradient(c("#e8dcc0"), c("#9a8a68"), 120))
        ic.paint(ic.mask_poly([(11, 7), (21, 7), (24, 12), (8, 12)]), c("#d8c8a4"))
        ic.paint(ic.mask_line(9, 12.5, 23, 12.5, 1.4), c("#8a6a3a"))
        ic.paint(ic.mask_ellipse(16, 8, 4.5, 1.6), c(cols[2]))
        return ic.to_tile()
    ic.paint(ic.mask_ellipse(16, 23, 12, 6.5), ic.gradient(c(cols[2]), c(cols[0]), 100))
    ic.paint(ic.mask_ellipse(16, 18, 8, 6), ic.gradient(c(cols[2]), c(cols[1]), 100))
    rng = np.random.default_rng(seed)
    for k in range(14):
        x, y = 6 + rng.random() * 20, 14 + rng.random() * 14
        ic.paint(ic.mask_ellipse(x, y, 0.8, 0.8), c(cols[2]) if rng.random() < 0.5 else c(cols[0]), 0.8)
    return ic.to_tile()


@tile(173)
def bone_meal(i):
    return powder(("#b9b2a2", "#ddd6c6", "#fbf8f0"), 17300)


@tile(174)
def flour(i):
    return powder(("#c9bfa8", "#efe8d8", "#ffffff"), 17400, sack=True)


@tile(175)
def coal_dust(i):
    return powder(("#08080a", "#24242a", "#4a4a54"), 17500)


@tile(176)
def crushed_copper(i):
    return powder(("#6a2c10", "#b05a26", "#f09a5a"), 17600)


@tile(177)
def crushed_iron(i):
    return powder(("#5e4c3c", "#a08670", "#e0c8b0"), 17700)


def copper_rgb(seed):
    n = tile_noise(T, 4, seed, octaves=3)
    rgb = ramp(n, [(0, c("#8a3c18")), (0.5, c("#c0642c")), (1, c("#e89058"))])
    patina = tile_noise(T, 4, seed + 1) > 0.7
    return np.where(patina[..., None], mix(rgb, c("#4fae96"), 0.45), rgb)


@tile(178)
def copper_pipe(i):
    rgb = copper_rgb(17800)
    yy, xx = np.mgrid[0:T, 0:T]
    # yatay boru gövdesi + flanşlar
    tube = (yy >= 8) & (yy < 24)
    cyl = np.cos((yy - 15.5) / 8.0 * 1.4)
    rgb = np.where(tube[..., None], shade(rgb, (cyl - 0.6) * 0.6), shade(rgb, -0.35))
    flange = ((xx < 3) | (xx >= 29)) & (yy >= 5) & (yy < 27)
    rgb = np.where(flange[..., None], shade(copper_rgb(17801), 0.1), rgb)
    rgb = shade(rgb, bevel_mask(T, 0, 5, 3, 27, 1) * 0.3 + bevel_mask(T, 29, 5, 32, 27, 1) * 0.3)
    for y in (7, 24):
        for x in (1, 30):
            rgb[y, x] = c("#3a2a20")
    return rgba(rgb)


def lamp(on):
    yy, xx = np.mgrid[0:T, 0:T]
    frame_rgb = metal_rgb(17900, "#3a3d42", "#5a5e64", "#8a9098")
    if on:
        n = tile_noise(T, 2, 17901)
        glass = ramp(np.clip(1 - np.hypot(xx - 15.5, yy - 15.5) / 16 + n * 0.2, 0, 1),
                     [(0, c("#ffb23a")), (0.6, c("#ffe48a")), (1, c("#fffbe6"))])
    else:
        glass = ramp(tile_noise(T, 2, 17902), [(0, c("#5a5236")), (1, c("#8a8058"))])
    rgb = glass
    frame = (xx < 3) | (xx >= 29) | (yy < 3) | (yy >= 29) | (np.abs(xx - 15.5) < 1) | (np.abs(yy - 15.5) < 1)
    rgb = np.where(frame[..., None], frame_rgb, rgb)
    rgb = shade(rgb, bevel_mask(T, 0, 0, T, T, 2) * 0.25)
    return rgba(rgb)


@tile(179)
def lamp_off(i):
    return lamp(False)


@tile(180)
def lamp_on(i):
    return lamp(True)


@tile(181)
def copper_cable(i):
    yy, xx = np.mgrid[0:T, 0:T]
    strands = 0.5 + 0.5 * np.sin((xx + yy * 0.6) * 2 * math.pi / 5)
    rgb = ramp(strands, [(0, c("#7a3414")), (0.5, c("#c8702e")), (1, c("#f6b070"))])
    return rgba(rgb)


def machine_side(seed, accent, stripe=False):
    rgb = metal_rgb(seed, "#3a3e44", "#585d64", "#7e848c")
    rgb = shade(rgb, bevel_mask(T, 0, 0, T, T, 2) * 0.3)
    yy, xx = np.mgrid[0:T, 0:T]
    panel = (xx >= 6) & (xx < 26) & (yy >= 6) & (yy < 26)
    rgb = np.where(panel[..., None], shade(rgb, -0.12), rgb)
    rgb = shade(rgb, bevel_mask(T, 6, 6, 26, 26, 1) * -0.3)
    for (x, y) in ((3, 3), (28, 3), (3, 28), (28, 28)):
        rgb[y - 1:y + 1, x - 1:x + 1] = c("#c8ced6")
        rgb[y, x] = c("#2a2d32")
    if stripe:
        hz = (((xx + yy) // 4) % 2 == 0) & (yy >= 26) & (yy < 30) & (xx > 2) & (xx < 29)
        rgb = np.where(hz[..., None], c("#e8b830"), rgb)
    rgb[14:18, 13:19] = c(accent)
    return rgb


@tile(182)
def generator_top(i):
    rgb = machine_side(18200, "#3a3d42")
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    d = np.hypot(xx - 16, yy - 16)
    coil = (d < 9) & (d > 4)
    rgb = np.where(coil[..., None], ramp(0.5 + 0.5 * np.sin(d * 3.2), [(0, c("#8a3c18")), (1, c("#f0a060"))]), rgb)
    rgb = np.where((d <= 4)[..., None], c("#2a2d32"), rgb)
    return rgba(rgb)


@tile(183)
def generator_side(i):
    rgb = machine_side(18300, "#ffd84a", stripe=True)
    yy, xx = np.mgrid[0:T, 0:T]
    coils = (xx >= 7) & (xx < 25) & (yy >= 8) & (yy < 24) & ((yy % 3) != 0)
    rgb = np.where(coils[..., None], ramp((xx - 7) / 18.0, [(0, c("#8a3c18")), (0.5, c("#e08a48")), (1, c("#8a3c18"))]), rgb)
    rgb[14:18, 13:19] = c("#ffd84a")
    return rgba(rgb)


@tile(184)
def crusher_top(i):
    rgb = machine_side(18400, "#2a2d32")
    yy, xx = np.mgrid[0:T, 0:T]
    pit = (xx >= 6) & (xx < 26) & (yy >= 6) & (yy < 26)
    rgb = np.where(pit[..., None], c("#16181b"), rgb)
    # iki silindirik öğütücü merdane, dişli yüzeyli
    for y0 in (7, 17):
        roll = pit & (yy >= y0) & (yy < y0 + 8)
        cyl = np.cos((yy - (y0 + 3.5)) / 4.0 * 1.3)
        tooth = ((xx + (y0 // 10)) % 3) == 0
        col = ramp(np.clip(cyl, 0, 1), [(0, c("#3a3e44")), (1, c("#b8c0c8"))])
        col = np.where(tooth[..., None], shade(col, -0.35), col)
        rgb = np.where(roll[..., None], col, rgb)
    return rgba(rgb)


@tile(185)
def crusher_side(i):
    return rgba(machine_side(18500, "#e8b830", stripe=True))


@tile(186)
def saw_top(i):
    rgb = machine_side(18600, "#2a2d32")
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    ang = np.arctan2(yy - 16, xx - 16)
    d = np.hypot(xx - 16, yy - 16)
    teeth_r = 11 + 1.6 * ((ang * 12 / (2 * math.pi)) % 1.0)
    blade = d < teeth_r
    rgb = np.where(blade[..., None], ramp(np.clip(d / 12, 0, 1), [(0, c("#e9eef3")), (1, c("#8a929c"))]), rgb)
    rgb = np.where((d < 2.5)[..., None], c("#3a3d42"), rgb)
    return rgba(rgb)


@tile(187)
def saw_side(i):
    rgb = machine_side(18700, "#d84a3a", stripe=True)
    yy, xx = np.mgrid[0:T, 0:T]
    slot = (yy >= 2) & (yy < 5) & (xx >= 6) & (xx < 26)
    rgb = np.where(slot[..., None], c("#16181b"), rgb)
    return rgba(rgb)


@tile(188)
def conveyor_top(i):
    yy, xx = np.mgrid[0:T, 0:T]
    belt = ramp(tile_noise(T, 4, 18800), [(0, c("#1c1d20")), (1, c("#34363a"))])
    treads = (yy % 8) < 2
    rgb = np.where(treads[..., None], shade(belt, 0.25), belt)
    arrow = (np.abs(xx - 15.5) < (8 - (yy % 16)) * 0.9) & ((yy % 16) < 8) & ((yy % 16) > 1)
    rgb = np.where(arrow[..., None], mix(rgb, c("#e8b830"), 0.6), rgb)
    rails = (xx < 3) | (xx >= 29)
    rgb = np.where(rails[..., None], metal_rgb(18801), rgb)
    return rgba(rgb)


@tile(189)
def conveyor_side(i):
    rgb = metal_rgb(18900, "#3a3e44", "#585d64", "#7e848c")
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    for cx in (8, 24):
        d = np.hypot(xx - cx, yy - 18)
        rgb = np.where((d < 6)[..., None], ramp(d / 6, [(0, c("#2a2d32")), (1, c("#9aa2ab"))]), rgb)
        rgb = np.where((d < 1.6)[..., None], c("#c8ced6"), rgb)
    band = (yy < 7)
    rgb = np.where(band[..., None], c("#1c1d20"), rgb)
    return rgba(rgb)


@tile(190)
def pump_top(i):
    rgb = machine_side(19000, "#2a2d32")
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    d = np.hypot(xx - 16, yy - 16)
    rgb = np.where((d < 8)[..., None], copper_rgb(19001), rgb)
    rgb = np.where((d < 5)[..., None], ramp(d / 5, [(0, c("#0c2a4a")), (1, c("#2a6cc0"))]), rgb)
    return rgba(rgb)


@tile(191)
def pump_side(i):
    rgb = machine_side(19100, "#4fa8e8", stripe=True)
    yy, xx = np.mgrid[0:T, 0:T]
    pipe = (np.abs(yy - 15.5) < 3) & ((xx < 6) | (xx >= 26))
    rgb = np.where(pipe[..., None], copper_rgb(19101), rgb)
    return rgba(rgb)
