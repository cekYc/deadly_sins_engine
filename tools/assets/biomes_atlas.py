"""Yeni dünya üreticisinin biyom blokları (hücre 192+).

Kuru çimen (savan), çam toprağı (tayga), kumtaşı (çöl). Hücre numaraları
src/blocks.rs'teki BLOCKS tablosuyla birebir aynıdır.
"""

import math

import numpy as np

from blocks_atlas import TILES, dirt_rgb, tile  # noqa: F401
from texlib import T, Icon, c, emboss, hue_jitter, mix, ramp, rgba, shade, tile_noise, white, worley


def fringe_side(top_rgb, seed, depth=6.0):
    """Toprak yan yüzü + üstte dalgalı örtü saçağı (çimen yan yüzüyle aynı kalıp)."""
    rgb = dirt_rgb(200)
    yy, xx = np.mgrid[0:T, 0:T]
    edge = depth + 1.6 * np.sin(xx * 2 * math.pi / 32 * 3 + 0.5 + seed) + 1.2 * np.sin(xx * 2 * math.pi / 32 * 5 + 2.0)
    drip = white(T, seed)[0] > 0.72
    edge = edge + np.where(drip[None, :].repeat(T, 0), 2.5, 0)
    top = yy < edge
    out = np.where(top[..., None], top_rgb, rgb)
    shadow = (yy >= edge) & (yy < edge + 2)
    return np.where(shadow[..., None], shade(out, -0.28), out)


def dry_grass_rgb(seed):
    n = tile_noise(T, 4, seed, octaves=4)
    blades = white(T, seed + 1)
    rgb = ramp(n, [(0.0, c("#7a6f2e")), (0.4, c("#988a3c")), (0.75, c("#b3a34e")), (1.0, c("#cbbb66"))])
    # Kuru sap uçları ve arada yeşil kalmış tutamlar
    rgb = shade(rgb, np.where(blades > 0.92, 0.2, 0.0) + np.where(blades < 0.07, -0.25, 0.0))
    green = tile_noise(T, 3, seed + 5, octaves=2) > 0.68
    rgb = np.where(green[..., None], mix(rgb, c("#6f8a34"), 0.45), rgb)
    return hue_jitter(rgb, 0.04, seed + 3)


@tile(192)
def dry_grass_top(i):
    return rgba(dry_grass_rgb(19200))


@tile(193)
def dry_grass_side(i):
    return rgba(fringe_side(dry_grass_rgb(19200), 19301, depth=5.0))


def podzol_rgb(seed):
    n = tile_noise(T, 4, seed, octaves=4)
    rgb = ramp(n, [(0.0, c("#3b2616")), (0.5, c("#5a3a20")), (1.0, c("#76502c"))])
    # Dökülmüş çam iğneleri: ince, çapraz kısa çizgiler
    rng = np.random.default_rng(seed + 1)
    needles = np.zeros((T, T))
    for _ in range(46):
        x0, y0 = rng.integers(0, T, 2)
        ang = rng.random() * math.pi
        length = rng.integers(3, 6)
        for t in range(length):
            x = int(round(x0 + math.cos(ang) * t)) % T
            y = int(round(y0 + math.sin(ang) * t)) % T
            needles[y, x] = 1.0
    tone = white(T, seed + 2)
    needle_col = np.where((tone > 0.5)[..., None], c("#8a6a33"), c("#5f7a35"))
    rgb = np.where((needles > 0)[..., None], mix(rgb, needle_col, 0.85), rgb)
    rgb = shade(rgb, emboss(n * 3, 0.9) * 0.22)
    return rgb


@tile(194)
def podzol_top(i):
    return rgba(podzol_rgb(19400))


@tile(195)
def podzol_side(i):
    return rgba(fringe_side(podzol_rgb(19400), 19501, depth=4.0))


def sandstone_rgb(seed, layered):
    n = tile_noise(T, 4, seed, octaves=3)
    yy, xx = np.mgrid[0:T, 0:T]
    rgb = ramp(n, [(0.0, c("#c4a46a")), (0.5, c("#d6ba82")), (1.0, c("#e6cf9c"))])
    if layered:
        # Yatay katmanlar: dalgalı sınırlı, farklı tonda bantlar
        wave = 1.3 * np.sin(xx * 2 * math.pi / 32 * 2 + 0.7) + 0.8 * np.sin(xx * 2 * math.pi / 32 * 5)
        band = ((yy + wave) // 8).astype(int) % 4
        tones = np.array([0.0, 0.08, -0.06, 0.03])
        rgb = shade(rgb, tones[band])
        seam = ((yy + wave) % 8) < 1.0
        rgb = np.where(seam[..., None], shade(rgb, -0.22), rgb)
        lit = (((yy + wave) % 8) >= 1.0) & (((yy + wave) % 8) < 2.0)
        rgb = np.where(lit[..., None], shade(rgb, 0.1), rgb)
    else:
        # Üst yüz: kumlu, hafif rüzgâr izli
        w1, w2, _ = worley(T, 9, seed + 3)
        rgb = shade(rgb, -0.12 * np.clip(1.0 - (w2 - w1) / 1.5, 0, 1))
    grain = white(T, seed + 4)
    rgb = shade(rgb, np.where(grain > 0.93, 0.1, 0.0) + np.where(grain < 0.06, -0.12, 0.0))
    return rgb


@tile(196)
def sandstone_top(i):
    return rgba(sandstone_rgb(19600, False))


@tile(197)
def sandstone_side(i):
    return rgba(sandstone_rgb(19700, True))


# ============================================================================
#  YERALTI KAYAÇLARI (mağaralar ve cevherler aşaması)
# ============================================================================

@tile(198)
def granite(i):
    """Granit: pembe-turuncu zemin üzerinde koyu ve açık mineral benekleri."""
    n = tile_noise(T, 4, 19800, octaves=4)
    rgb = ramp(n, [(0.0, c("#8a5a4a")), (0.5, c("#a87563")), (1.0, c("#c0907c"))])
    w1, w2, idx = worley(T, 40, 19801)
    rng = np.random.default_rng(19802)
    kind = rng.random(40)[idx]
    grain = np.clip(1.0 - w1 / 2.2, 0, 1)
    rgb = np.where(((kind < 0.25) & (grain > 0.35))[..., None], mix(rgb, c("#3e3532"), 0.75), rgb)
    rgb = np.where(((kind > 0.82) & (grain > 0.4))[..., None], mix(rgb, c("#eadad0"), 0.7), rgb)
    rgb = shade(rgb, emboss(n * 4, 1.0) * 0.14)
    return rgba(rgb)


@tile(199)
def andesite(i):
    """Andezit: düzgün gri, ince açık-koyu kristal noktaları."""
    n = tile_noise(T, 4, 19900, octaves=5, persistence=0.55)
    rgb = ramp(n, [(0.0, c("#6e7072")), (0.5, c("#86888a")), (1.0, c("#9fa1a2"))])
    sp = white(T, 19901)
    rgb = shade(rgb, np.where(sp > 0.94, 0.22, 0.0) + np.where(sp < 0.05, -0.25, 0.0))
    w1, w2, _ = worley(T, 6, 19902)
    rgb = shade(rgb, -0.12 * np.clip(1.0 - (w2 - w1) / 1.1, 0, 1) ** 2)
    rgb = shade(rgb, emboss(n * 4, 1.0) * 0.12)
    return rgba(rgb)


@tile(200)
def slate(i):
    """Koyu kayrak: derinlerin koyu, yatay yapraklanmalı taşı."""
    n = tile_noise(T, 4, 20000, octaves=4)
    yy, xx = np.mgrid[0:T, 0:T]
    rgb = ramp(n, [(0.0, c("#2c2e33")), (0.5, c("#3b3e44")), (1.0, c("#4c5058"))])
    wave = 1.0 * np.sin(xx * 2 * math.pi / 32 * 2 + 1.3)
    cleave = ((yy + wave) % 5) < 1.0
    rgb = np.where(cleave[..., None], shade(rgb, -0.2), rgb)
    chip = (white(T, 20001) > 0.9) & ~cleave
    rgb = np.where(chip[..., None], shade(rgb, 0.16), rgb)
    rgb = shade(rgb, emboss(n * 3, 1.0) * 0.15)
    return rgba(rgb)


# ============================================================================
#  BİTKİ ÖRTÜSÜ (ağaçlar ve bitkiler aşaması)
# ============================================================================

def stem_with_leaves(ic, x0, x1, top_y, rng, green="#3f8f36"):
    ic.paint(ic.mask_line(x0, 32, x1, top_y, 1.3), c("#2f7429"))
    for t in (0.35, 0.6):
        px = x0 + (x1 - x0) * t
        py = 32 + (top_y - 32) * t
        side = 1 if rng.random() > 0.5 else -1
        ic.paint(ic.mask_ellipse(px + side * 2.4, py, 2.6, 1.1, rot=-0.6 * side), c(green))


def flower_icon(seed, petal, center, petals=5, petal_len=3.2, petal_w=1.7, heads=((10, 13), (21, 9), (16, 17))):
    rng = np.random.default_rng(seed)
    ic = Icon()
    for hx, hy in heads:
        base = hx + (rng.random() - 0.5) * 3
        stem_with_leaves(ic, base, hx, hy + 2, rng)
    for hx, hy in heads:
        rot0 = rng.random() * math.pi
        for k in range(petals):
            a = rot0 + k * 2 * math.pi / petals
            px = hx + math.cos(a) * petal_len * 0.8
            py = hy + math.sin(a) * petal_len * 0.8
            col = shade(c(petal)[None, None, :], (rng.random() - 0.5) * 0.12)[0, 0]
            ic.paint(ic.mask_ellipse(px, py, petal_len * 0.75, petal_w, rot=a), col)
        ic.paint(ic.mask_ellipse(hx, hy, 1.4, 1.4), c(center))
    return ic.to_tile(outline=False)


@tile(201)
def poppy(i):
    return flower_icon(20100, "#d8282e", "#2a1a14", petals=4, petal_len=3.6, petal_w=2.3)


@tile(202)
def daisy(i):
    return flower_icon(20200, "#f4f4ee", "#f2c22e", petals=8, petal_len=3.0, petal_w=1.1)


@tile(203)
def dandelion(i):
    rng = np.random.default_rng(20300)
    ic = Icon()
    heads = ((10, 14), (21, 10), (16, 19))
    for hx, hy in heads:
        stem_with_leaves(ic, hx + (rng.random() - 0.5) * 3, hx, hy + 2, rng)
    for hx, hy in heads:
        ic.paint(ic.mask_ellipse(hx, hy, 3.0, 2.6), c("#e8b818"))
        ic.paint(ic.mask_ellipse(hx - 0.6, hy - 0.7, 1.6, 1.3), c("#ffe066"))
    return ic.to_tile(outline=False)


@tile(204)
def lavender(i):
    rng = np.random.default_rng(20400)
    ic = Icon()
    for x0, lean, h in ((8, -2, 24), (13, -1, 27), (18, 1, 25), (23, 2, 22)):
        tip = (x0 + lean, 32 - h)
        ic.paint(ic.mask_line(x0, 32, tip[0], tip[1], 1.1), c("#4f7a3a"))
        for t in np.linspace(0.0, 0.42, 7):
            px = tip[0] + (x0 - tip[0]) * t
            py = tip[1] + (32 - tip[1]) * t
            col = c("#8a5cc8") if rng.random() > 0.35 else c("#b48ae6")
            ic.paint(ic.mask_ellipse(px - 0.9, py, 1.1, 0.9), col)
            ic.paint(ic.mask_ellipse(px + 0.9, py + 0.6, 1.1, 0.9), col)
    return ic.to_tile(outline=False)


@tile(205)
def cornflower(i):
    return flower_icon(20500, "#3f6fe0", "#26306e", petals=7, petal_len=3.0, petal_w=1.0, heads=((11, 12), (21, 15)))


@tile(206)
def dead_bush(i):
    rng = np.random.default_rng(20600)
    ic = Icon()

    def branch(x, y, ang, length, depth):
        x1 = x + math.cos(ang) * length
        y1 = y - math.sin(ang) * length
        ic.paint(ic.mask_line(x, y, x1, y1, 1.4 if depth == 0 else 1.0), c("#7a5532") if depth else c("#6a4628"))
        if depth < 3:
            for s in (-1, 1):
                branch(x1, y1, ang + s * (0.35 + rng.random() * 0.4), length * (0.62 + rng.random() * 0.12), depth + 1)

    for x0, a in ((14, 1.75), (18, 1.4)):
        branch(x0, 32, a, 8.0, 0)
    return ic.to_tile(outline=False)


def cactus_rgb(seed, top):
    n = tile_noise(T, 4, seed, octaves=3)
    yy, xx = np.mgrid[0:T, 0:T]
    rgb = ramp(n, [(0.0, c("#2f6a2a")), (0.5, c("#3f8a35")), (1.0, c("#55a544"))])
    if top:
        r = np.sqrt((xx - 15.5) ** 2 + (yy - 15.5) ** 2)
        rgb = shade(rgb, np.where((r % 5) < 1.0, -0.22, 0.0) + np.where(r < 3, 0.12, 0.0))
    else:
        rib = (xx % 8) < 2
        rgb = np.where(rib[..., None], shade(rgb, -0.25), rgb)
        rgb = np.where(((xx % 8) == 3)[..., None], shade(rgb, 0.12), rgb)
    spines = (white(T, seed + 1) > 0.965)
    rgb = np.where(spines[..., None], c("#e8e2b0"), rgb)
    return rgb


@tile(207)
def cactus_top(i):
    return rgba(cactus_rgb(20700, True))


@tile(208)
def cactus_side(i):
    return rgba(cactus_rgb(20800, False))
