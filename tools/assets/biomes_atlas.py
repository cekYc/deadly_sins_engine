"""Yeni dünya üreticisinin biyom blokları (hücre 192+).

Kuru çimen (savan), çam toprağı (tayga), kumtaşı (çöl). Hücre numaraları
src/blocks.rs'teki BLOCKS tablosuyla birebir aynıdır.
"""

import math

import numpy as np

from blocks_atlas import TILES, dirt_rgb, tile  # noqa: F401
from texlib import T, c, emboss, hue_jitter, mix, ramp, rgba, shade, tile_noise, white, worley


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
