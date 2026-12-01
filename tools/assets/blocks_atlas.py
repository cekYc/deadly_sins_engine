"""Blok/eşya atlası (block.png): 16x16 hücre, her hücre 32x32 piksel.

Hücre numaraları src/blocks.rs (BLOCKS tablosu, face_tex/cross_tex) ve
src/shaders/ui.frag (get_tex_id) ile birebir aynıdır. Yeni hücreler 172+.
"""

import math

import numpy as np

from texlib import (T, Icon, bevel_mask, c, emboss, hue_jitter, mix, ramp, rgba, shade,
                    tile_from_rgb, tile_noise, white, worley)

TILES = {}


def tile(*indices):
    def deco(fn):
        for i in indices:
            TILES[i] = (fn, i)
        return fn
    return deco


# ============================================================================
#  DOĞAL MALZEMELER
# ============================================================================

def grass_rgb(seed):
    n = tile_noise(T, 4, seed, octaves=4)
    blades = white(T, seed + 1)
    rgb = ramp(n, [(0.0, c("#2f6e2a")), (0.45, c("#3f8f36")), (0.75, c("#5aae44")), (1.0, c("#7cc653"))])
    # tek tük açık ve koyu çim uçları
    rgb = shade(rgb, np.where(blades > 0.93, 0.22, 0.0) + np.where(blades < 0.06, -0.22, 0.0))
    return hue_jitter(rgb, 0.05, seed + 3)


@tile(0)
def grass_top(i):
    return rgba(grass_rgb(100))


def dirt_rgb(seed):
    n = tile_noise(T, 4, seed, octaves=4)
    w1, w2, _ = worley(T, 14, seed + 5)
    rgb = ramp(n, [(0.0, c("#4e3220")), (0.5, c("#6e4a2e")), (1.0, c("#8c6340"))])
    pebble = (w1 < 1.6) & (white(T, seed + 9) > 0.35)
    rgb = np.where(pebble[..., None], mix(rgb, c("#9a8d7c"), 0.55), rgb)
    rgb = shade(rgb, emboss(n * 3, 0.9) * 0.25)
    speck = white(T, seed + 11)
    rgb = shade(rgb, np.where(speck > 0.95, 0.18, 0.0) + np.where(speck < 0.05, -0.2, 0.0))
    return rgb


@tile(2)
def dirt(i):
    return rgba(dirt_rgb(200))


@tile(3)
def grass_side(i):
    rgb = dirt_rgb(200)
    g = grass_rgb(100)
    yy, xx = np.mgrid[0:T, 0:T]
    # Dalgalı çim saçağı (döşenebilir: sinüsler 32 periyotlu)
    edge = 6 + 1.6 * np.sin(xx * 2 * math.pi / 32 * 3 + 0.5) + 1.2 * np.sin(xx * 2 * math.pi / 32 * 5 + 2.0)
    drip = white(T, 301)[0] > 0.7
    edge = edge + np.where(drip[None, :].repeat(T, 0), 2.5, 0)
    top = yy < edge
    out = np.where(top[..., None], g, rgb)
    # saçak altında hafif gölge
    shadow = (yy >= edge) & (yy < edge + 2)
    out = np.where(shadow[..., None], shade(out, -0.28), out)
    return rgba(out)


def stone_rgb(seed, base=("#5f646a", "#7f858b", "#9ea4a9"), cracks=True):
    n = tile_noise(T, 4, seed, octaves=5, persistence=0.55)
    rgb = ramp(n, [(0.0, c(base[0])), (0.55, c(base[1])), (1.0, c(base[2]))])
    if cracks:
        w1, w2, _ = worley(T, 7, seed + 2)
        crack = np.clip(1.0 - (w2 - w1) / 1.3, 0, 1)
        rgb = shade(rgb, -0.32 * crack ** 2)
    rgb = shade(rgb, emboss(n * 4, 1.0) * 0.18)
    sp = white(T, seed + 4)
    rgb = shade(rgb, np.where(sp > 0.96, 0.25, 0.0))
    return rgb


@tile(1)
def stone(i):
    return rgba(stone_rgb(110))


@tile(6)
def sand(i):
    n = tile_noise(T, 4, 600, octaves=3)
    yy, xx = np.mgrid[0:T, 0:T]
    ripple = 0.5 + 0.5 * np.sin((yy + 2.0 * np.sin(xx * 2 * math.pi / 32)) * 2 * math.pi / 8)
    rgb = ramp(n * 0.7 + ripple * 0.3, [(0.0, c("#c9ad73")), (0.5, c("#dcc58d")), (1.0, c("#eedca8"))])
    g = white(T, 601)
    rgb = shade(rgb, np.where(g > 0.9, 0.12, 0.0) + np.where(g < 0.1, -0.1, 0.0))
    return rgba(rgb)


@tile(7)
def water(i):
    n = tile_noise(T, 4, 700, octaves=3)
    w1, w2, _ = worley(T, 10, 701)
    caustic = np.clip(1.0 - (w2 - w1) / 2.2, 0, 1) ** 3
    rgb = ramp(n, [(0.0, c("#1d4f9a")), (0.6, c("#2a6cc0")), (1.0, c("#3d86d6"))])
    rgb = mix(rgb, c("#a9dcff"), caustic * 0.55)
    return rgba(rgb)


def leaves(seed, dark, mid, light, accent=None, cells=30, drop=0.17):
    """Yaprak kümesi: her Worley hücresi bir yaprak; kenarları koyu, ortası
    açık. Bazı yapraklar ve yaprak araları saydam → taç yaprağı arkası görünür."""
    n = tile_noise(T, 8, seed, octaves=3)
    w1, w2, idx = worley(T, cells, seed + 1)
    rng = np.random.default_rng(seed + 2)
    tone = rng.random(cells)[idx]
    dropped = (rng.random(cells) < drop)[idx]
    rgb = ramp(tone * 0.65 + n * 0.35, [(0.0, c(dark)), (0.55, c(mid)), (1.0, c(light))])
    edge = np.clip(1.0 - (w2 - w1) / 1.4, 0, 1)
    center = np.clip(1 - w1 / 3.2, 0, 1)
    rgb = shade(rgb, -0.3 * edge + 0.18 * center)
    if accent is not None:
        rgb = mix(rgb, c(accent), (white(T, seed + 3) > 0.94) * 0.6)
    gaps = (edge > 0.62) & (white(T, seed + 4) < 0.6)
    alpha = np.where(dropped & (w1 > 1.0), 0.0, 1.0)
    alpha = np.where(gaps, 0.0, alpha)
    return tile_from_rgb(rgb, alpha)


@tile(8)
def oak_leaves(i):
    return leaves(800, "#2b5d22", "#438a33", "#74b54c")


@tile(59)
def birch_leaves(i):
    return leaves(590, "#4b7322", "#77a23a", "#a7cb5c", accent="#d6e27a")


@tile(60)
def pine_leaves(i):
    # iğne yapraklar: çapraz kısa çizgiler
    rng = np.random.default_rng(600)
    rgb = ramp(tile_noise(T, 4, 601), [(0.0, c("#163a2c")), (0.6, c("#23503a")), (1.0, c("#2f6a47"))])
    alpha = np.ones((T, T))
    holes = white(T, 602) < 0.14
    out = rgb.copy()
    for _ in range(90):
        x, y = rng.integers(0, T, 2)
        dx, dy = (1, 1) if rng.random() < 0.5 else (1, -1)
        col = c("#4e8f5e") if rng.random() < 0.5 else c("#0f2a1f")
        for k in range(3):
            out[(y + dy * k) % T, (x + dx * k) % T] = col
    alpha = np.where(holes, 0.0, alpha)
    return tile_from_rgb(out, alpha)


@tile(165)
def crimson_leaves(i):
    return leaves(1650, "#5a1219", "#9a2430", "#d1474d", accent="#f08a5d")


@tile(9)
def glass(i):
    rgb = np.ones((T, T, 3)) * c("#cfe6f2")
    alpha = np.zeros((T, T))
    yy, xx = np.mgrid[0:T, 0:T]
    frame = (xx < 2) | (yy < 2) | (xx >= T - 2) | (yy >= T - 2)
    alpha[frame] = 1.0
    rgb = np.where(frame[..., None], mix(rgb, c("#8fb3c7"), ((xx >= T - 2) | (yy >= T - 2))[..., None] * 0.6), rgb)
    # parlama çizgileri
    shine = ((xx - yy == 6) | (xx - yy == 7) | (xx - yy == 11)) & (xx > 3) & (xx < 16)
    alpha[shine] = 0.9
    rgb[shine] = c("#ffffff")
    return tile_from_rgb(rgb, alpha)


@tile(10)
def glowstone(i):
    w1, w2, idx = worley(T, 11, 1000)
    lum = np.random.default_rng(1001).random(11)[idx]
    rgb = ramp(lum * 0.7 + np.clip(1 - w1 / 6, 0, 1) * 0.3,
               [(0.0, c("#b0661c")), (0.4, c("#f0a830")), (0.8, c("#ffd96a")), (1.0, c("#fff6c8"))])
    edge = np.clip(1.0 - (w2 - w1) / 1.4, 0, 1)
    rgb = shade(rgb, -0.45 * edge)
    return rgba(rgb)


@tile(11)
def gravel(i):
    w1, w2, idx = worley(T, 30, 1100)
    rng = np.random.default_rng(1101)
    tone = rng.random(30)[idx]
    rgb = ramp(tone, [(0.0, c("#5a5652")), (0.35, c("#7b7570")), (0.7, c("#958c80")), (1.0, c("#b3aa9c"))])
    edge = np.clip(1.0 - (w2 - w1) / 1.2, 0, 1)
    rgb = shade(rgb, -0.45 * edge + 0.2 * np.clip(1 - w1 / 2.5, 0, 1))
    return rgba(rgb)


@tile(12)
def clay(i):
    n = tile_noise(T, 2, 1200, octaves=3)
    yy, _ = np.mgrid[0:T, 0:T]
    layers = 0.5 + 0.5 * np.sin(yy * 2 * math.pi / 16 + n * 3)
    rgb = ramp(n * 0.6 + layers * 0.4, [(0.0, c("#77808c")), (0.5, c("#8e98a4")), (1.0, c("#a8b1bc"))])
    return rgba(shade(rgb, (white(T, 1201) > 0.96) * 0.15))


@tile(13)
def mud(i):
    n = tile_noise(T, 4, 1300, octaves=4)
    rgb = ramp(n, [(0.0, c("#2e2117")), (0.5, c("#43301f")), (1.0, c("#5a412a"))])
    wet = tile_noise(T, 2, 1301) > 0.62
    rgb = np.where(wet[..., None], shade(rgb, 0.18), rgb)
    rgb = shade(rgb, emboss(n * 3, 1.0) * 0.3)
    return rgba(rgb)


@tile(14)
def limestone(i):
    n = tile_noise(T, 4, 1400, octaves=4)
    yy, _ = np.mgrid[0:T, 0:T]
    bands = ((yy % 11) == 0).astype(float)
    rgb = ramp(n, [(0.0, c("#bdb29c")), (0.5, c("#d2c8b2")), (1.0, c("#e4dcc8"))])
    rgb = shade(rgb, -0.12 * bands)
    fossil = white(T, 1401) > 0.975
    rgb = np.where(fossil[..., None], c("#f3eee2"), rgb)
    return rgba(rgb)


@tile(15)
def snow(i):
    n = tile_noise(T, 4, 1500, octaves=3)
    rgb = ramp(n, [(0.0, c("#c6d6ea")), (0.5, c("#e2ecf7")), (1.0, c("#ffffff"))])
    sparkle = white(T, 1501) > 0.985
    rgb = np.where(sparkle[..., None], c("#ffffff"), rgb)
    return rgba(rgb)


@tile(16)
def ice(i):
    n = tile_noise(T, 2, 1600, octaves=3)
    rgb = ramp(n, [(0.0, c("#7fb8e6")), (0.6, c("#a9d6f5")), (1.0, c("#d8f0ff"))])
    w1, w2, _ = worley(T, 5, 1601)
    crack = np.clip(1.0 - (w2 - w1) / 0.9, 0, 1)
    rgb = mix(rgb, c("#ffffff"), crack * 0.7)
    yy, xx = np.mgrid[0:T, 0:T]
    streak = ((xx + yy) % 13 == 0) & (xx < 20)
    rgb = np.where(streak[..., None], mix(rgb, c("#ffffff"), 0.5), rgb)
    return rgba(rgb, np.full((T, T), 0.78))


def ore(seed, blob_cols, glint, count=6, size=2.2):
    base = stone_rgb(110)
    rng = np.random.default_rng(seed)
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    out = base.copy()
    for _ in range(count):
        cx, cy = rng.random(2) * T
        r = size * (0.7 + rng.random() * 0.6)
        dx = np.abs(xx - cx)
        dx = np.minimum(dx, T - dx)
        dy = np.abs(yy - cy)
        dy = np.minimum(dy, T - dy)
        d = np.sqrt(dx ** 2 + (dy * 1.15) ** 2)
        m = d < r
        col = ramp(np.clip(1 - d / r, 0, 1), [(0.0, c(blob_cols[0])), (0.6, c(blob_cols[1])), (1.0, c(blob_cols[2]))])
        out = np.where(m[..., None], col, out)
        hl = (np.abs(xx - (cx - r * 0.35)) < 0.8) & (np.abs(yy - (cy - r * 0.35)) < 0.8)
        out = np.where((hl & m)[..., None], c(glint), out)
    return rgba(out)


@tile(17)
def coal_ore(i):
    return ore(1700, ("#0d0d10", "#1f1f24", "#3a3a42"), "#8a8a99", count=9, size=2.9)


@tile(18)
def copper_ore(i):
    return ore(1800, ("#8a3f1c", "#c86a2e", "#ef9a55"), "#ffd3a0", count=6)


@tile(19)
def iron_ore(i):
    return ore(1900, ("#7a5e45", "#b89574", "#e0c6a8"), "#fff1e0", count=6)


@tile(20)
def obsidian(i):
    n = tile_noise(T, 4, 2000, octaves=4)
    w1, w2, _ = worley(T, 9, 2001)
    rgb = ramp(n, [(0.0, c("#0b0712")), (0.6, c("#1b1029")), (1.0, c("#2e1b45"))])
    facet = np.clip(1.0 - (w2 - w1) / 1.6, 0, 1)
    rgb = mix(rgb, c("#6a3fa8"), facet * 0.45)
    rgb = mix(rgb, c("#c9a6ff"), (white(T, 2002) > 0.985) * 0.8)
    return rgba(rgb)


@tile(83)
def lonsdaleite(i):
    n = tile_noise(T, 4, 8300, octaves=4)
    w1, w2, idx = worley(T, 12, 8301)
    tone = np.random.default_rng(8302).random(12)[idx]
    rgb = ramp(tone * 0.6 + n * 0.4, [(0.0, c("#1e2b38")), (0.5, c("#3a5468")), (1.0, c("#7fa6bf"))])
    edge = np.clip(1.0 - (w2 - w1) / 1.3, 0, 1)
    rgb = mix(rgb, c("#c6ecff"), edge * 0.6)
    return rgba(rgb)


@tile(161)
def basalt(i):
    n = tile_noise(T, 4, 16100, octaves=4)
    xx = np.mgrid[0:T, 0:T][1]
    cols = ((xx % 8) == 0).astype(float)
    rgb = ramp(n, [(0.0, c("#1c1d21")), (0.5, c("#2c2e33")), (1.0, c("#44464c"))])
    rgb = shade(rgb, -0.35 * cols + 0.12 * ((xx % 8) == 1))
    rgb = shade(rgb, (white(T, 16101) > 0.95) * 0.2)
    return rgba(rgb)


@tile(162)
def lava(i):
    n = tile_noise(T, 4, 16200, octaves=4)
    w1, w2, _ = worley(T, 8, 16201)
    crust = np.clip((w2 - w1) / 3.0, 0, 1)
    heat = np.clip(n * 0.6 + (1 - crust) * 0.6, 0, 1)
    rgb = ramp(heat, [(0.0, c("#3a0d06")), (0.35, c("#a52a0a")), (0.6, c("#ef6a12")), (0.85, c("#ffb52e")), (1.0, c("#fff09a"))])
    return rgba(rgb)


@tile(141)
def wool(i):
    n = tile_noise(T, 8, 14100, octaves=3)
    yy, xx = np.mgrid[0:T, 0:T]
    curls = 0.5 + 0.5 * np.sin(xx * 2 * math.pi / 8) * np.sin(yy * 2 * math.pi / 8)
    rgb = ramp(n * 0.5 + curls * 0.5, [(0.0, c("#c9c2b4")), (0.5, c("#e6e0d3")), (1.0, c("#faf7f0"))])
    return rgba(shade(rgb, emboss(curls, 0.6) * 0.15))


# ============================================================================
#  AHŞAP: KÜTÜK, KALAS
# ============================================================================

WOODS = {
    "oak": dict(plank=("#7d5530", "#a87a47", "#c99a62"), bark=("#3a2614", "#5a3d22", "#7a5634"),
                ring=("#8f6438", "#c4945c", "#dfb27a")),
    "pine": dict(plank=("#5c3520", "#7e4c2e", "#9d6640"), bark=("#2b1d14", "#45301f", "#634630"),
                 ring=("#7a4d2b", "#a8774a", "#c79a68")),
    "birch": dict(plank=("#b39a68", "#d2bc8a", "#e8d8ad"), bark=("#d8d4c8", "#ece9e1", "#fbfaf6"),
                  ring=("#c2aa78", "#dcc797", "#efe2bd")),
    "crimson": dict(plank=("#5a1c22", "#7e2b30", "#a3424a"), bark=("#2e0c10", "#4d151b", "#6e222a"),
                    ring=("#7a2a30", "#a8454b", "#c9666a")),
}


def planks(kind, seed):
    p = WOODS[kind]["plank"]
    yy, xx = np.mgrid[0:T, 0:T]
    board = yy // 8
    grain = tile_noise(T, 2, seed, octaves=3)
    stretch = np.sin((yy + grain * 6) * 2 * math.pi / 5.0 + board * 1.7)
    tone = np.random.default_rng(seed + 1).random(4)[board] * 0.35
    rgb = ramp(0.35 + 0.25 * stretch + tone, [(0.0, c(p[0])), (0.55, c(p[1])), (1.0, c(p[2]))])
    # tahta kenar ışıklandırması + derz çizgileri
    bev = np.zeros((T, T))
    for b in range(4):
        bev += bevel_mask(T, 0, b * 8, T, b * 8 + 8, 1)
    # tahtalar yarım kaydırmalı uç çizgisi
    offs = [6, 22, 14, 28]
    seam = np.zeros((T, T), bool)
    for b in range(4):
        seam[b * 8:(b + 1) * 8, offs[b]] = True
    rgb = shade(rgb, bev * 0.18)
    rgb = np.where(seam[..., None], shade(rgb, -0.45), rgb)
    gap = (yy % 8) == 7
    rgb = np.where(gap[..., None], shade(rgb, -0.38), rgb)
    nails = np.zeros((T, T), bool)
    for b in range(4):
        for x in (offs[b] - 2, (offs[b] + 3) % T):
            nails[b * 8 + 3, x] = True
    rgb = np.where(nails[..., None], c("#3b3128"), rgb)
    return rgb


@tile(24)
def oak_planks(i):
    return rgba(planks("oak", 2400))


@tile(25)
def pine_planks(i):
    return rgba(planks("pine", 2500))


@tile(26)
def birch_planks(i):
    return rgba(planks("birch", 2600))


@tile(166)
def crimson_planks(i):
    return rgba(planks("crimson", 16600))


def bark(kind, seed):
    b = WOODS[kind]["bark"]
    yy, xx = np.mgrid[0:T, 0:T]
    n = tile_noise(T, 4, seed, octaves=4)
    warp = 6.0 * (tile_noise(T, 2, seed + 1, octaves=3) - 0.5) + 2.0 * (tile_noise(T, 4, seed + 2, octaves=2) - 0.5)
    furrow = 0.5 + 0.5 * np.sin((xx + warp) * 2 * math.pi / 6.4)
    furrow = furrow ** 1.4
    rgb = ramp(furrow * 0.6 + n * 0.4, [(0.0, c(b[0])), (0.5, c(b[1])), (1.0, c(b[2]))])
    rgb = shade(rgb, emboss(furrow, 1.2) * 0.25)
    # yer yer yatay kabuk çatlakları
    cracks = (white(T, seed + 3) > 0.985)
    for dx in (1, 2):
        cracks = cracks | np.roll(cracks, dx, axis=1)
    rgb = np.where(cracks[..., None] & (furrow[..., None] > 0.4), shade(rgb, -0.35), rgb)
    return rgb


def ring(kind, seed):
    r = WOODS[kind]["ring"]
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    d = np.sqrt((xx - 16) ** 2 + (yy - 16) ** 2)
    n = tile_noise(T, 4, seed, octaves=3)
    rings = 0.5 + 0.5 * np.sin((d + n * 2.5) * 2 * math.pi / 3.2)
    rgb = ramp(rings * 0.7 + n * 0.3, [(0.0, c(r[0])), (0.55, c(r[1])), (1.0, c(r[2]))])
    # kabuk kenarı
    border = (xx < 2) | (yy < 2) | (xx > T - 2) | (yy > T - 2)
    rgb = np.where(border[..., None], bark(kind, seed + 5), rgb)
    inner = (xx < 3) | (yy < 3) | (xx > T - 3) | (yy > T - 3)
    rgb = np.where((inner & ~border)[..., None], shade(rgb, -0.25), rgb)
    return rgb


@tile(4)
def oak_bark(i):
    return rgba(bark("oak", 400))


@tile(5)
def oak_ring(i):
    return rgba(ring("oak", 500))


@tile(41)
def pine_bark(i):
    rgb = bark("pine", 4100)
    # pul pul kabuk
    w1, w2, _ = worley(T, 18, 4101, sx=1.0, sy=0.6)
    rgb = shade(rgb, -0.3 * np.clip(1 - (w2 - w1) / 1.1, 0, 1))
    return rgba(rgb)


@tile(42)
def pine_ring(i):
    return rgba(ring("pine", 4200))


@tile(43)
def birch_bark(i):
    rgb = bark("birch", 4300)
    rng = np.random.default_rng(4301)
    yy, xx = np.mgrid[0:T, 0:T]
    for _ in range(9):
        y = rng.integers(0, T)
        x0 = rng.integers(0, T)
        ln = rng.integers(3, 9)
        th = 1 if rng.random() < 0.7 else 2
        for t in range(ln):
            for k in range(th):
                rgb[(y + k) % T, (x0 + t) % T] = c("#2b2a28") if rng.random() < 0.85 else c("#55524c")
    return rgba(rgb)


@tile(44)
def birch_ring(i):
    return rgba(ring("birch", 4400))


@tile(163)
def crimson_ring(i):
    return rgba(ring("crimson", 16300))


@tile(164)
def crimson_bark(i):
    rgb = bark("crimson", 16400)
    glow = tile_noise(T, 4, 16401) > 0.72
    rgb = np.where(glow[..., None], mix(rgb, c("#ff6a4a"), 0.25), rgb)
    return rgba(rgb)


@tile(167)
def mushroom_stem(i):
    n = tile_noise(T, 4, 16700, octaves=3)
    xx = np.mgrid[0:T, 0:T][1]
    fib = 0.5 + 0.5 * np.sin(xx * 2 * math.pi / 4 + n * 2)
    rgb = ramp(fib * 0.5 + n * 0.5, [(0.0, c("#cbbfa6")), (0.5, c("#e2d8c2")), (1.0, c("#f5efe0"))])
    return rgba(rgb)


def cap_block(seed, base, dark, spots):
    n = tile_noise(T, 4, seed, octaves=3)
    rgb = ramp(n, [(0.0, c(dark)), (0.6, c(base)), (1.0, shade(c(base)[None, None, :], 0.2)[0, 0])])
    if spots:
        rng = np.random.default_rng(seed + 1)
        yy, xx = np.mgrid[0:T, 0:T] + 0.5
        for _ in range(6):
            cx, cy = rng.random(2) * T
            r = 2.0 + rng.random() * 1.6
            dx = np.minimum(np.abs(xx - cx), T - np.abs(xx - cx))
            dy = np.minimum(np.abs(yy - cy), T - np.abs(yy - cy))
            d = np.sqrt(dx * dx + dy * dy)
            rgb = np.where((d < r)[..., None], mix(c("#f4efe6"), c("#d9d1c2"), np.clip(d / r, 0, 1)[..., None]), rgb)
    return rgba(rgb)


@tile(168)
def red_cap_block(i):
    return cap_block(16800, "#c8282c", "#7d1418", True)


@tile(169)
def brown_cap_block(i):
    img = cap_block(16900, "#8a5a36", "#5a371f", False)
    rgb = img[..., :3].astype(np.float64) / 255.0
    pores = white(T, 16901) > 0.93
    rgb = np.where(pores[..., None], shade(rgb, 0.18), rgb)
    return rgba(rgb)


@tile(45)
def hay_top(i):
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    d = np.sqrt((xx - 16) ** 2 + (yy - 16) ** 2)
    n = tile_noise(T, 8, 4500, octaves=2)
    straw = 0.5 + 0.5 * np.sin(d * 2.4 + n * 4)
    rgb = ramp(straw * 0.6 + n * 0.4, [(0.0, c("#a37a22")), (0.5, c("#d4a83a")), (1.0, c("#f1d272"))])
    band = (np.abs(xx - 16) < 1.3)
    rgb = np.where(band[..., None], c("#7a4b20"), rgb)
    return rgba(rgb)


@tile(46)
def hay_side(i):
    yy, xx = np.mgrid[0:T, 0:T]
    n = tile_noise(T, 8, 4600, octaves=2)
    straw = 0.5 + 0.5 * np.sin((xx * 0.2 + yy) * 1.7 + n * 3)
    rgb = ramp(straw * 0.6 + n * 0.4, [(0.0, c("#a37a22")), (0.5, c("#d4a83a")), (1.0, c("#f1d272"))])
    for bx in (7, 24):
        rgb[:, bx:bx + 2] = c("#7a4b20")
        rgb[:, bx + 2] = shade(rgb[:, bx + 2], -0.25)
    return rgba(rgb)


# ============================================================================
#  İŞLENMİŞ TAŞ / TUĞLA
# ============================================================================

@tile(21)
def mud_brick(i):
    yy, xx = np.mgrid[0:T, 0:T]
    row = yy // 8
    offset = (row % 2) * 8
    bx = (xx + offset) % 16
    n = tile_noise(T, 4, 2100, octaves=3)
    brick_id = (row * 7 + (xx + offset) // 16) % 11
    tone = np.random.default_rng(2101).random(11)[brick_id] * 0.3
    rgb = ramp(n * 0.6 + tone, [(0.0, c("#8b5a36")), (0.5, c("#a8714a")), (1.0, c("#c48c62"))])
    bev = np.zeros((T, T))
    for r in range(4):
        for k in range(-1, 2):
            x0 = k * 16 - (r % 2) * 8
            for xs in (x0, x0 + 16):
                lo, hi = max(xs, 0), min(xs + 16, T)
                if hi - lo > 2:
                    m = bevel_mask(T, lo, r * 8, hi, r * 8 + 8, 1)
                    bev += m
    rgb = shade(rgb, np.clip(bev, -1, 1) * 0.2)
    mortar = ((yy % 8) == 7) | (bx == 15)
    rgb = np.where(mortar[..., None], ramp(n, [(0, c("#b5a58f")), (1, c("#d2c4ae"))]), rgb)
    return rgba(rgb)


@tile(22)
def cobblestone(i):
    w1, w2, idx = worley(T, 11, 2200)
    rng = np.random.default_rng(2201)
    tone = rng.random(11)[idx]
    n = tile_noise(T, 4, 2202)
    rgb = ramp(tone * 0.5 + n * 0.5, [(0.0, c("#555a60")), (0.5, c("#767c83")), (1.0, c("#9aa1a8"))])
    dome = np.clip(1 - w1 / 7.0, 0, 1)
    rgb = shade(rgb, 0.25 * dome - 0.1)
    gap = np.clip(1.0 - (w2 - w1) / 1.6, 0, 1)
    rgb = mix(rgb, c("#2c2f33"), gap ** 1.5)
    return rgba(rgb)


@tile(23)
def chiseled_stone(i):
    base = stone_rgb(2300, base=("#6c7177", "#8b9197", "#a9afb4"), cracks=False)
    bev = bevel_mask(T, 0, 0, T, T, 2) + bevel_mask(T, 0, 0, 16, 16, 1) + bevel_mask(T, 16, 16, 32, 32, 1) \
        + bevel_mask(T, 16, 0, 32, 16, 1) + bevel_mask(T, 0, 16, 16, 32, 1)
    rgb = shade(base, np.clip(bev, -1, 1) * 0.22)
    yy, xx = np.mgrid[0:T, 0:T]
    inner = (np.abs(xx - 15.5) < 6) & (np.abs(yy - 15.5) < 6)
    ring_ = inner & ~((np.abs(xx - 15.5) < 4.5) & (np.abs(yy - 15.5) < 4.5))
    rgb = np.where(ring_[..., None], shade(rgb, -0.25), rgb)
    return rgba(rgb)


# ============================================================================
#  TARIM
# ============================================================================

def farmland(wet):
    rgb = dirt_rgb(12200)
    yy, xx = np.mgrid[0:T, 0:T]
    furrow = (yy % 8) < 3
    rgb = np.where(furrow[..., None], shade(rgb, -0.3), shade(rgb, 0.08))
    if wet:
        rgb = shade(rgb, -0.3)
        rgb = mix(rgb, c("#2a1c12"), 0.25)
        sheen = (white(T, 12201) > 0.95) & ~furrow
        rgb = np.where(sheen[..., None], shade(rgb, 0.3), rgb)
    return rgba(rgb)


@tile(122)
def farmland_dry(i):
    return farmland(False)


@tile(123)
def farmland_wet(i):
    return farmland(True)


# ============================================================================
#  KIRILMA ÇATLAKLARI (62..68)
# ============================================================================

@tile(62, 63, 64, 65, 66, 67, 68)
def cracks(i):
    stage = i - 62  # 0..6
    rng = np.random.default_rng(6200)
    ic = Icon()
    branches = 2 + stage * 2
    for b in range(branches):
        ang = rng.random() * 2 * math.pi
        x, y = 16 + rng.normal() * 2, 16 + rng.normal() * 2
        length = 4 + stage * 2.2 + rng.random() * 3
        steps = 4
        for _ in range(steps):
            nx = x + math.cos(ang) * length / steps
            ny = y + math.sin(ang) * length / steps
            ic.paint(ic.mask_line(x, y, nx, ny, 0.9 + 0.1 * stage), c("#141210"), 0.95)
            x, y = nx, ny
            ang += rng.normal() * 0.6
    img = ic.to_tile(outline=False)
    return img


# ============================================================================
#  BİTKİLER (çapraz billboard, saydam arka plan)
# ============================================================================

def blades_icon(seed, colors, count=11, height=(14, 28), bend=4.0, width=1.6):
    rng = np.random.default_rng(seed)
    ic = Icon()
    for k in range(count):
        x0 = 3 + rng.random() * 26
        h = height[0] + rng.random() * (height[1] - height[0])
        tip_x = x0 + (rng.random() - 0.5) * bend * 2
        col = c(colors[rng.integers(0, len(colors))])
        mid_x = (x0 + tip_x) / 2 + (rng.random() - 0.5) * 2
        ic.paint(ic.mask_line(x0, 32, mid_x, 32 - h * 0.55, width + 0.6), col)
        ic.paint(ic.mask_line(mid_x, 32 - h * 0.55, tip_x, 32 - h, width), shade(col[None, None, :], 0.15)[0, 0])
    return ic


@tile(27)
def tall_grass(i):
    return blades_icon(2700, ["#3a8a34", "#4fa343", "#62b84f", "#2f7429"]).to_tile(outline=False)


@tile(28)
def fern(i):
    ic = Icon()
    rng = np.random.default_rng(2800)
    for k, (x0, lean) in enumerate([(9, -5), (16, 0), (23, 5), (13, -2), (20, 3)]):
        tip = (x0 + lean, 6 + rng.random() * 6)
        ic.paint(ic.mask_line(x0, 32, tip[0], tip[1], 1.3), c("#2f6a2a"))
        for t in np.linspace(0.15, 0.9, 7):
            px = x0 + (tip[0] - x0) * t
            py = 32 + (tip[1] - 32) * t
            ln = 4.5 * (1 - t) + 1.5
            for s in (-1, 1):
                ic.paint(ic.mask_line(px, py, px + s * ln, py - ln * 0.4, 1.1), c("#4c9a3f") if s > 0 else c("#3e8636"))
    return ic.to_tile(outline=False)


def bush_icon(seed, berries=False, top=False):
    ic = Icon()
    rng = np.random.default_rng(seed)
    if not top:
        for x in (11, 16, 21):
            ic.paint(ic.mask_line(x, 32, x + rng.normal() * 2, 22, 1.6), c("#5a3d22"))
    cy = 16 if top else 15
    for k in range(16):
        ex = 16 + rng.normal() * 6.5
        ey = cy + rng.normal() * (6.5 if top else 5)
        r = 3.5 + rng.random() * 3
        col = ramp(rng.random(), [(0, c("#24591f")), (0.6, c("#3b7f2f")), (1, c("#5ea43f"))])
        ic.paint(ic.mask_ellipse(ex, ey, r, r * 0.9), col)
    if berries:
        for k in range(9):
            bx = 16 + rng.normal() * 6
            by = cy + rng.normal() * 4.5
            ic.paint(ic.mask_ellipse(bx, by, 1.5, 1.5), c("#d0213a"))
            ic.paint(ic.mask_ellipse(bx - 0.5, by - 0.5, 0.5, 0.5), c("#ffb3c0"))
    return ic.to_tile(outline=False)


@tile(29)
def bush_top(i):
    return bush_icon(2900, top=True)


@tile(30)
def bush(i):
    return bush_icon(3000)


@tile(31)
def berry_bush_top(i):
    return bush_icon(3100, berries=True, top=True)


@tile(32)
def berry_bush(i):
    return bush_icon(3200, berries=True)


def mushroom_icon(cap, dark, spots, top=False):
    ic = Icon()
    if top:
        ic.paint(ic.mask_ellipse(16, 16, 13, 13), ic.gradient(c(cap), c(dark), 135))
        if spots:
            for (x, y, r) in [(11, 10, 2.2), (20, 12, 2.6), (14, 20, 2.0), (22, 21, 1.8), (9, 17, 1.5)]:
                ic.paint(ic.mask_ellipse(x, y, r, r), c("#f6f1e8"))
        return ic.to_tile()
    ic.paint(ic.mask_poly([(13, 32), (19, 32), (18.5, 17), (13.5, 17)]), ic.gradient(c("#f0e9da"), c("#c9bea8"), 0))
    ic.paint(ic.mask_ellipse(16, 16, 11.5, 7.5), ic.gradient(c(cap), c(dark), 100))
    ic.paint(ic.mask_poly([(4.5, 17), (27.5, 17), (25, 20), (7, 20)]), c("#e6dccb"))
    if spots:
        for (x, y, r) in [(11, 13, 1.7), (17, 11, 2.0), (22, 14, 1.5), (14, 16.5, 1.1)]:
            ic.paint(ic.mask_ellipse(x, y, r, r * 0.8), c("#f8f4ec"))
    return ic.to_tile()


@tile(33)
def red_mushroom_top(i):
    return mushroom_icon("#e03a3a", "#8e1a1c", True, top=True)


@tile(34)
def red_mushroom(i):
    return mushroom_icon("#e03a3a", "#8e1a1c", True)


@tile(36)
def brown_mushroom_top(i):
    return mushroom_icon("#a8754a", "#5e3c22", False, top=True)


@tile(37)
def brown_mushroom(i):
    return mushroom_icon("#a8754a", "#5e3c22", False)


@tile(35, 38)
def gills(i):
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    ang = np.arctan2(yy - 16, xx - 16)
    d = np.sqrt((xx - 16) ** 2 + (yy - 16) ** 2)
    g = 0.5 + 0.5 * np.sin(ang * 24)
    rgb = ramp(g, [(0, c("#b9a98c")), (1, c("#e8dcc6"))])
    rgb = shade(rgb, -0.4 * (d < 3))
    return rgba(rgb, (d < 15.5).astype(float))


@tile(39)
def reeds(i):
    ic = Icon()
    rng = np.random.default_rng(3900)
    for x0 in (7, 12, 17, 22, 26):
        top = 4 + rng.random() * 8
        lean = (rng.random() - 0.5) * 3
        ic.paint(ic.mask_line(x0, 32, x0 + lean, top, 1.5), c("#5f8f3a"))
        if rng.random() < 0.7:
            ic.paint(ic.mask_ellipse(x0 + lean * 0.9, top + 4, 1.6, 3.6), ic.gradient(c("#7a4a26"), c("#4a2c14"), 0))
        ic.paint(ic.mask_line(x0 - 1, 32, x0 - 5, 18 + rng.random() * 6, 1.2), c("#79a548"))
    return ic.to_tile(outline=False)


@tile(40)
def reeds_top(i):
    ic = Icon()
    rng = np.random.default_rng(4000)
    for k in range(9):
        x, y = 6 + rng.random() * 20, 6 + rng.random() * 20
        ic.paint(ic.mask_ellipse(x, y, 2.2, 2.2), c("#5f8f3a"))
        ic.paint(ic.mask_ellipse(x, y, 1.0, 1.0), c("#7a4a26"))
    return ic.to_tile(outline=False)


@tile(82)
def mossy_dirt(i):
    rgb = dirt_rgb(8200)
    moss = tile_noise(T, 4, 8201) > 0.5
    rgb = np.where(moss[..., None], grass_rgb(8202), rgb)
    return rgba(rgb)


def crop_icon(kind, stage):
    ic = Icon()
    # Not: Python'un hash()'i her çalıştırmada değişir; sabit tür numarası kullanılır
    rng = np.random.default_rng(12400 + stage * 17 + {"wheat": 101, "potato": 202, "tomato": 303}[kind])
    h = [8, 14, 21, 27][stage]
    if kind == "wheat":
        stalk = c("#5f9b3a") if stage < 3 else c("#c9a43c")
        for x0 in (6, 10, 14, 18, 22, 26):
            lean = (rng.random() - 0.5) * 3
            hh = h * (0.8 + rng.random() * 0.25)
            ic.paint(ic.mask_line(x0, 32, x0 + lean, 32 - hh, 1.3), stalk)
            if stage >= 2:
                head = c("#9cbf4a") if stage == 2 else c("#e8c25a")
                ic.paint(ic.mask_ellipse(x0 + lean, 32 - hh + 2.5, 1.6, 3.4), head)
                if stage == 3:
                    for k in range(3):
                        ic.paint(ic.mask_line(x0 + lean, 32 - hh + 1 + k * 2, x0 + lean + 2.2, 32 - hh - 1 + k * 2, 0.7), c("#f4d97f"))
    else:
        leaf_cols = [c("#2f7a2c"), c("#3f9a38"), c("#58b047")]
        stems = 3 + stage
        for k in range(stems):
            x0 = 8 + k * (16 / max(1, stems - 1))
            tip = (x0 + (rng.random() - 0.5) * 6, 32 - h * (0.7 + rng.random() * 0.3))
            ic.paint(ic.mask_line(x0, 32, tip[0], tip[1], 1.3), c("#3d7a2e"))
            for t in (0.4, 0.7, 1.0):
                px = x0 + (tip[0] - x0) * t
                py = 32 + (tip[1] - 32) * t
                ic.paint(ic.mask_ellipse(px + 2, py, 2.6, 1.5, rot=-0.5), leaf_cols[k % 3])
                ic.paint(ic.mask_ellipse(px - 2, py + 1, 2.4, 1.4, rot=0.5), leaf_cols[(k + 1) % 3])
        if kind == "tomato" and stage >= 2:
            for k in range(3 if stage == 3 else 2):
                tx = 10 + k * 6 + rng.random() * 2
                ty = 32 - h * 0.5 + rng.random() * 4
                col = c("#e0302a") if stage == 3 else c("#8fbf3a")
                ic.paint(ic.mask_ellipse(tx, ty, 2.4, 2.2), col)
                ic.paint(ic.mask_ellipse(tx - 0.8, ty - 0.8, 0.7, 0.6), c("#ffd0c0") if stage == 3 else c("#d0f0a0"))
        if kind == "potato" and stage == 3:
            for k in range(3):
                ic.paint(ic.mask_ellipse(9 + k * 7, 30.5, 2.6, 1.6), c("#c79a55"))
            for x in (12, 20):
                ic.paint(ic.mask_ellipse(x, 10, 1.2, 1.2), c("#f2f2ff"))
    return ic.to_tile(outline=False)


@tile(124, 125, 126, 127)
def wheat_crop(i):
    return crop_icon("wheat", i - 124)


@tile(128, 129, 130, 131)
def potato_crop(i):
    return crop_icon("potato", i - 128)


@tile(132, 133, 134, 135)
def tomato_crop(i):
    return crop_icon("tomato", i - 132)


# ============================================================================
#  YAPILAR: KAMP ATEŞİ, FIRIN, ASKI, SANDIK, ÖRS, KAPILAR
# ============================================================================

@tile(47)
def campfire_top(i):
    ic = Icon()
    ic.paint(ic.mask_ellipse(16, 16, 15, 15), c("#3b3631"))
    for k in range(10):
        a = k * 2 * math.pi / 10
        ic.paint(ic.mask_ellipse(16 + math.cos(a) * 13, 16 + math.sin(a) * 13, 2.6, 2.6), ic.gradient(c("#9aa0a6"), c("#5a5f64")))
    ic.paint(ic.mask_line(6, 10, 26, 22, 4.2), ic.gradient(c("#8a5a33"), c("#4a2e18")))
    ic.paint(ic.mask_line(6, 22, 26, 10, 4.2), ic.gradient(c("#9a663b"), c("#553520")))
    ic.paint(ic.mask_ellipse(16, 16, 5, 5), c("#ff9a2a"))
    ic.paint(ic.mask_ellipse(16, 16, 2.6, 2.6), c("#fff0a0"))
    return ic.to_tile(outline=False)


def flame(ic, cx, base, h, w):
    ic.paint(ic.mask_poly([(cx - w, base), (cx - w * 0.6, base - h * 0.55), (cx, base - h), (cx + w * 0.6, base - h * 0.5), (cx + w, base)]), c("#e8481a"))
    ic.paint(ic.mask_poly([(cx - w * 0.65, base), (cx - w * 0.3, base - h * 0.5), (cx, base - h * 0.75), (cx + w * 0.4, base - h * 0.45), (cx + w * 0.65, base)]), c("#ff9a24"))
    ic.paint(ic.mask_poly([(cx - w * 0.3, base), (cx, base - h * 0.45), (cx + w * 0.3, base)]), c("#ffe98a"))


@tile(48)
def campfire_side(i):
    ic = Icon()
    flame(ic, 16, 27, 20, 9)
    flame(ic, 9, 27, 11, 4)
    flame(ic, 23, 27, 13, 4.5)
    ic.paint(ic.mask_poly([(1, 32), (31, 32), (30, 26), (2, 26)]), ic.gradient(c("#8a5a33"), c("#3f2716"), 90))
    ic.paint(ic.mask_line(2, 27.5, 30, 27.5, 1.0), c("#c7905a"))
    return ic.to_tile(outline=False)


@tile(49)
def campfire_bottom(i):
    rgb = stone_rgb(4900, base=("#2c2a28", "#45423f", "#5e5a55"))
    return rgba(rgb)


def clay_wall(seed):
    yy, xx = np.mgrid[0:T, 0:T]
    n = tile_noise(T, 4, seed, octaves=3)
    rgb = ramp(n, [(0.0, c("#8c4f33")), (0.5, c("#a8613f")), (1.0, c("#c27a52"))])
    row = yy // 8
    bx = (xx + (row % 2) * 8) % 16
    mortar = ((yy % 8) == 7) | (bx == 15)
    rgb = np.where(mortar[..., None], c("#6b3a24"), rgb)
    return rgb


@tile(50)
def furnace_front(i):
    rgb = clay_wall(5000)
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    arch = ((xx - 16) / 9.5) ** 2 + ((yy - 22) / 9.5) ** 2 < 1
    arch &= yy > 13
    opening = arch | ((np.abs(xx - 16) < 9.5) & (yy > 22) & (yy < 30))
    glow = ramp(np.clip((yy - 14) / 16, 0, 1), [(0, c("#1a0d08")), (0.6, c("#7a2a0c")), (1.0, c("#ffb340"))])
    rgb = np.where(opening[..., None], glow, rgb)
    rim = opening ^ (((xx - 16) / 8.0) ** 2 + ((yy - 22) / 8.0) ** 2 < 1)
    rim &= yy < 23
    rgb = np.where(rim[..., None] & opening[..., None], c("#3a2014"), rgb)
    return rgba(rgb)


@tile(51)
def furnace_side(i):
    return rgba(clay_wall(5100))


@tile(52)
def furnace_top(i):
    rgb = clay_wall(5200)
    yy, xx = np.mgrid[0:T, 0:T] + 0.5
    d = np.sqrt((xx - 16) ** 2 + (yy - 16) ** 2)
    rgb = np.where((d < 7)[..., None], ramp(d / 7, [(0, c("#0c0605")), (1, c("#3a1c10"))]), rgb)
    rgb = np.where(((d >= 7) & (d < 8.5))[..., None], c("#6b3a24"), rgb)
    return rgba(rgb)


def rack(face):
    ic = Icon()
    wood = lambda: ic.gradient(c("#a87a47"), c("#6b4a28"))
    if face == "front":
        for x in (3, 29):
            ic.paint(ic.mask_poly([(x - 1.6, 32), (x + 1.6, 32), (x + 1.6, 2), (x - 1.6, 2)]), wood())
        ic.paint(ic.mask_poly([(1, 3), (31, 3), (31, 6), (1, 6)]), wood())
        for k, x in enumerate((8, 13, 18, 23)):
            col = [c("#5a8f3a"), c("#7a9a3a"), c("#4a7f34"), c("#8aa848")][k]
            ic.paint(ic.mask_line(x, 6, x, 8, 0.8), c("#c9b48a"))
            ic.paint(ic.mask_poly([(x - 2.5, 8), (x + 2.5, 8), (x + 1.2, 19), (x - 1.2, 19)]), col)
            ic.paint(ic.mask_line(x, 9, x, 18, 0.6), shade(col[None, None, :], -0.3)[0, 0])
    elif face == "side":
        ic.paint(ic.mask_poly([(14.4, 32), (17.6, 32), (17.6, 2), (14.4, 2)]), wood())
        ic.paint(ic.mask_poly([(12, 3), (20, 3), (20, 6), (12, 6)]), wood())
    else:
        ic.paint(ic.mask_poly([(1, 14.4), (31, 14.4), (31, 17.6), (1, 17.6)]), wood())
        for x in (3, 29):
            ic.paint(ic.mask_ellipse(x, 16, 2.4, 2.4), wood())
    return ic.to_tile(outline=False)


@tile(53)
def rack_front(i):
    return rack("front")


@tile(54)
def rack_side(i):
    return rack("side")


@tile(55)
def rack_top(i):
    return rack("top")


def chest_wood():
    return planks("oak", 5600)


@tile(56)
def chest_front(i):
    rgb = chest_wood()
    yy, xx = np.mgrid[0:T, 0:T]
    frame = (xx < 2) | (xx > 29) | (yy < 2) | (yy > 29) | ((yy >= 11) & (yy <= 12))
    rgb = np.where(frame[..., None], ramp(tile_noise(T, 4, 5601), [(0, c("#4a3020")), (1, c("#6b4a2e"))]), rgb)
    # metal köşebent + kilit
    for (x0, y0) in ((0, 0), (28, 0), (0, 28), (28, 28)):
        rgb[y0:y0 + 4, x0:x0 + 4] = c("#8c949c")
        rgb[y0 + 1:y0 + 3, x0 + 1:x0 + 3] = c("#b8c0c8")
    lock = (np.abs(xx - 15.5) < 3) & (yy >= 9) & (yy <= 16)
    rgb = np.where(lock[..., None], mix(c("#c9a24a"), c("#8a6a24"), (yy[..., None] - 9) / 7), rgb)
    rgb[13:15, 15:17] = c("#2a2010")
    return rgba(rgb)


@tile(57)
def chest_side(i):
    rgb = chest_wood()
    yy, xx = np.mgrid[0:T, 0:T]
    frame = (xx < 2) | (xx > 29) | (yy < 2) | (yy > 29) | ((yy >= 11) & (yy <= 12))
    rgb = np.where(frame[..., None], ramp(tile_noise(T, 4, 5701), [(0, c("#4a3020")), (1, c("#6b4a2e"))]), rgb)
    return rgba(rgb)


@tile(58)
def chest_top(i):
    rgb = chest_wood()
    yy, xx = np.mgrid[0:T, 0:T]
    frame = (xx < 2) | (xx > 29) | (yy < 2) | (yy > 29)
    rgb = np.where(frame[..., None], ramp(tile_noise(T, 4, 5801), [(0, c("#4a3020")), (1, c("#6b4a2e"))]), rgb)
    rgb = shade(rgb, bevel_mask(T, 2, 2, 30, 30, 1) * 0.2)
    return rgba(rgb)


@tile(85)
def chest_inside(i):
    rgb = shade(planks("oak", 8500), -0.45)
    return rgba(rgb)


def metal_rgb(seed, dark="#3e4247", mid="#5c6168", light="#80868e"):
    n = tile_noise(T, 4, seed, octaves=3)
    yy, xx = np.mgrid[0:T, 0:T]
    brushed = 0.5 + 0.5 * np.sin(xx * 0.9 + tile_noise(T, 8, seed + 1) * 6)
    rgb = ramp(n * 0.6 + brushed * 0.4, [(0, c(dark)), (0.5, c(mid)), (1, c(light))])
    return rgb


@tile(118)
def anvil_top(i):
    rgb = metal_rgb(11800)
    rgb = shade(rgb, bevel_mask(T, 2, 6, 30, 26, 2) * 0.3)
    yy, xx = np.mgrid[0:T, 0:T]
    outside = (yy < 6) | (yy >= 26) | (xx < 2) | (xx >= 30)
    return tile_from_rgb(rgb, np.where(outside, 0.0, 1.0))


@tile(119)
def anvil_bottom(i):
    rgb = shade(metal_rgb(11900), -0.2)
    rgb = shade(rgb, bevel_mask(T, 4, 4, 28, 28, 1) * 0.25)
    return rgba(rgb)


def anvil_profile(width_top, waist):
    ic = Icon()
    body = ic.gradient(c("#7a8088"), c("#3a3e44"), 90)
    ic.paint(ic.mask_poly([(1, 4), (31, 4), (31, 11), (28, 13), (4, 13), (1, 11)]), body)
    ic.paint(ic.mask_poly([(16 - waist, 13), (16 + waist, 13), (16 + waist - 1, 23), (16 - waist + 1, 23)]), body)
    ic.paint(ic.mask_poly([(5, 23), (27, 23), (29, 32), (3, 32)]), body)
    ic.paint(ic.mask_line(2, 5, 30, 5, 1.0), c("#b9c0c8"))
    return ic.to_tile(outline=False)


@tile(120)
def anvil_front(i):
    return anvil_profile(30, 6)


@tile(121)
def anvil_side(i):
    return anvil_profile(30, 4)


def door(kind, half):
    p = WOODS[kind]["plank"]
    yy, xx = np.mgrid[0:T, 0:T]
    n = tile_noise(T, 2, 9000 + half)
    grain = 0.5 + 0.5 * np.sin((xx + n * 5) * 2 * math.pi / 6)
    rgb = ramp(grain * 0.5 + n * 0.5, [(0, c(p[0])), (0.55, c(p[1])), (1, c(p[2]))])
    frame = (xx < 3) | (xx > 28) | ((yy < 3) if half == 1 else (yy > 28))
    rgb = np.where(frame[..., None], shade(rgb, -0.3), rgb)
    alpha = np.ones((T, T))
    if half == 1:
        # üst yarı: 4 bölmeli pencere (saydam)
        win = (xx >= 6) & (xx <= 25) & (yy >= 6) & (yy <= 25)
        bars = (np.abs(xx - 15.5) < 1) | (np.abs(yy - 15.5) < 1)
        alpha = np.where(win & ~bars, 0.0, 1.0)
        rgb = np.where((win & bars)[..., None], shade(rgb, -0.2), rgb)
        rim = (((xx == 5) | (xx == 26)) & (yy >= 5) & (yy <= 26)) | (((yy == 5) | (yy == 26)) & (xx >= 5) & (xx <= 26))
        rgb = np.where(rim[..., None], shade(rgb, -0.35), rgb)
    else:
        panels = [((6, 4), (25, 14)), ((6, 17), (25, 27))]
        for (x0, y0), (x1, y1) in panels:
            rgb = shade(rgb, bevel_mask(T, x0, y0, x1 + 1, y1 + 1, 1) * -0.25)
        # kulp
        rgb[2:5, 24:27] = c("#b89a4a")
        rgb[3, 25] = c("#f0d890")
    return tile_from_rgb(rgb, alpha)


@tile(90)
def oak_door_bottom(i):
    return door("oak", 0)


@tile(91)
def oak_door_top(i):
    return door("oak", 1)


@tile(92)
def pine_door_bottom(i):
    return door("pine", 0)


@tile(93)
def pine_door_top(i):
    return door("pine", 1)


@tile(94)
def birch_door_bottom(i):
    return door("birch", 0)


@tile(95)
def birch_door_top(i):
    return door("birch", 1)


def slab_icon(kind, vertical):
    rgb = planks(kind, 7600 + (10 if vertical else 0))
    yy, xx = np.mgrid[0:T, 0:T]
    keep = (xx < 16) if vertical else (yy >= 16)
    rgb = shade(rgb, (((xx == 15) if vertical else (yy == 16)) & keep) * 0.2)
    return tile_from_rgb(rgb, keep.astype(float))


@tile(76)
def oak_slab(i):
    return slab_icon("oak", False)


@tile(77)
def pine_slab(i):
    return slab_icon("pine", False)


@tile(78)
def birch_slab(i):
    return slab_icon("birch", False)


@tile(79)
def oak_vslab(i):
    return slab_icon("oak", True)


@tile(80)
def pine_vslab(i):
    return slab_icon("pine", True)


@tile(81)
def birch_vslab(i):
    return slab_icon("birch", True)
