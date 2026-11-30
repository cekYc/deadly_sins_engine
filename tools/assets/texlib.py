"""Prosedürel doku üretimi için ortak yardımcılar.

Tüm dokular sıfırdan, tamamen koddan üretilir (dış görsel kullanılmaz).
Blok dokuları döşenebilir (tileable): greedy-mesh yüzlerinde ve doku dizisinin
REPEAT adreslemesinde dikiş görünmez. Eşya ikonları 4 kat çözünürlükte vektör
olarak çizilip yumuşatılarak küçültülür ve ince bir kontur alır.
"""

import math

import numpy as np
from PIL import Image, ImageDraw

T = 32  # hücre boyutu (piksel)
SS = 4  # ikonlar için süper örnekleme


# ----------------------------------------------------------------------------
#  Renk yardımcıları
# ----------------------------------------------------------------------------

def c(hexstr):
    """'#rrggbb' → [0,1] RGB."""
    h = hexstr.lstrip("#")
    return np.array([int(h[i:i + 2], 16) for i in (0, 2, 4)], dtype=np.float64) / 255.0


def ramp(t, stops):
    """t (dizi, 0..1) → stops [(konum, renk), ...] boyunca doğrusal renk."""
    t = np.clip(np.asarray(t, dtype=np.float64), 0.0, 1.0)
    pos = np.array([p for p, _ in stops])
    cols = np.array([col for _, col in stops])
    out = np.zeros(t.shape + (3,))
    for ch in range(3):
        out[..., ch] = np.interp(t, pos, cols[:, ch])
    return out


def mix(a, b, t):
    """a ile b arasında doğrusal karışım; t skaler, (n,n) ya da (n,n,1) olabilir."""
    t = np.asarray(t, dtype=np.float64)
    if t.ndim == 2:
        t = t[..., None]
    return a * (1 - t) + b * t


def hue_jitter(rgb, amount, seed):
    """Düşük frekanslı renk tonu oynaması (doğal malzemeler daha canlı görünür)."""
    n1 = tile_noise(rgb.shape[0], 2, seed, octaves=2)
    n2 = tile_noise(rgb.shape[0], 2, seed + 7, octaves=2)
    shift = np.stack([n1 - 0.5, n2 - 0.5, (0.5 - n1) * 0.5], axis=-1) * amount
    return np.clip(rgb + shift, 0, 1)


# ----------------------------------------------------------------------------
#  Gürültü
# ----------------------------------------------------------------------------

def tile_noise(n, cells, seed, octaves=4, persistence=0.5):
    """Döşenebilir fBm değer gürültüsü, değer aralığı ~[0, 1]."""
    rng = np.random.default_rng(seed)
    total = np.zeros((n, n))
    amp = 1.0
    norm = 0.0
    cl = max(1, cells)
    for _ in range(octaves):
        lat = rng.random((cl, cl))
        coords = np.arange(n) * cl / n
        i0 = np.floor(coords).astype(int) % cl
        i1 = (i0 + 1) % cl
        f = coords - np.floor(coords)
        f = f * f * (3 - 2 * f)
        a = lat[np.ix_(i0, i0)]
        b = lat[np.ix_(i0, i1)]
        cc = lat[np.ix_(i1, i0)]
        d = lat[np.ix_(i1, i1)]
        fx = f[None, :]
        fy = f[:, None]
        total += ((a * (1 - fx) + b * fx) * (1 - fy) + (cc * (1 - fx) + d * fx) * fy) * amp
        norm += amp
        amp *= persistence
        cl *= 2
        if cl > n:
            break
    return total / norm


def white(n, seed):
    return np.random.default_rng(seed).random((n, n))


def worley(n, count, seed, sx=1.0, sy=1.0):
    """Döşenebilir hücresel (Worley) gürültü: (en yakın, ikinci en yakın, hücre no)."""
    rng = np.random.default_rng(seed)
    pts = rng.random((count, 2)) * n
    yy, xx = np.mgrid[0:n, 0:n] + 0.5
    d1 = np.full((n, n), 1e9)
    d2 = np.full((n, n), 1e9)
    idx = np.zeros((n, n), dtype=int)
    for k, (px, py) in enumerate(pts):
        dx = np.abs(xx - px)
        dx = np.minimum(dx, n - dx) * sx
        dy = np.abs(yy - py)
        dy = np.minimum(dy, n - dy) * sy
        d = np.sqrt(dx * dx + dy * dy)
        closer = d < d1
        d2 = np.where(closer, d1, np.minimum(d2, d))
        idx = np.where(closer, k, idx)
        d1 = np.where(closer, d, d1)
    return d1, d2, idx


def shift(a, dy, dx):
    return np.roll(np.roll(a, dy, axis=0), dx, axis=1)


def emboss(height, strength=1.0):
    """Yükseklik haritasından sol-üst ışıklı gölgelendirme (-1..1)."""
    gx = height - shift(height, 0, 1)
    gy = height - shift(height, 1, 0)
    return np.clip((gx + gy) * strength, -1, 1)


# ----------------------------------------------------------------------------
#  Görüntü oluşturma
# ----------------------------------------------------------------------------

def rgba(rgb, alpha=None):
    rgb = np.clip(rgb, 0, 1)
    if alpha is None:
        alpha = np.ones(rgb.shape[:2])
    alpha = np.clip(alpha, 0, 1)
    out = np.dstack([rgb, alpha])
    return (out * 255 + 0.5).astype(np.uint8)


def shade(rgb, amount):
    """amount > 0 aydınlat, < 0 karart (piksel başına)."""
    amount = np.asarray(amount)
    if amount.ndim == 2:
        amount = amount[..., None]
    light = rgb + (1 - rgb) * np.clip(amount, 0, None)
    return light * (1 + np.clip(amount, None, 0))


def bevel_mask(n, x0, y0, x1, y1, width=1):
    """Dikdörtgen kenar ışıklandırması: sol-üst +1, sağ-alt -1, iç 0."""
    m = np.zeros((n, n))
    for w in range(width):
        k = 1.0 - w / max(1, width)
        m[y0 + w, x0 + w:x1 - w] = k
        m[y0 + w:y1 - w, x0 + w] = k
        m[y1 - 1 - w, x0 + w:x1 - w] = -k
        m[y0 + w:y1 - w, x1 - 1 - w] = -k
    return m


def dilate(mask, r=1):
    out = mask.copy()
    for dy in range(-r, r + 1):
        for dx in range(-r, r + 1):
            if dx == 0 and dy == 0:
                continue
            out |= shift_noroll(mask, dy, dx)
    return out


def shift_noroll(a, dy, dx):
    out = np.zeros_like(a)
    h, w = a.shape
    ys = slice(max(dy, 0), h + min(dy, 0))
    yd = slice(max(-dy, 0), h + min(-dy, 0))
    xs = slice(max(dx, 0), w + min(dx, 0))
    xd = slice(max(-dx, 0), w + min(-dx, 0))
    out[ys, xs] = a[yd, xd]
    return out


def bleed_transparent(img):
    """Saydam piksellerin rengini en yakın opak komşulardan doldurur
    (mipmap/filtrelemede koyu kenar oluşmasın)."""
    a = img[..., 3] > 0
    if a.all() or not a.any():
        return img
    rgb = img[..., :3].astype(np.float64)
    filled = a.copy()
    out = rgb.copy()
    for _ in range(img.shape[0]):
        if filled.all():
            break
        acc = np.zeros_like(out)
        cnt = np.zeros(filled.shape)
        for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0)):
            sf = shift_noroll(filled, dy, dx)
            so = np.zeros_like(out)
            for ch in range(3):
                so[..., ch] = shift_noroll(out[..., ch], dy, dx)
            acc += so * sf[..., None]
            cnt += sf
        newly = (~filled) & (cnt > 0)
        out[newly] = acc[newly] / cnt[newly][:, None]
        filled |= newly
    res = img.copy()
    res[..., :3] = np.clip(out, 0, 255).astype(np.uint8)
    res[~a, 3] = 0
    return res


# ----------------------------------------------------------------------------
#  Vektör ikon tuvali (4x süper örnekleme)
# ----------------------------------------------------------------------------

class Icon:
    """Süper örneklemeli ikon tuvali. Koordinatlar 0..32 hücre birimindedir."""

    def __init__(self, size=T):
        self.size = size
        self.n = size * SS
        self.rgb = np.zeros((self.n, self.n, 3))
        self.a = np.zeros((self.n, self.n))
        yy, xx = np.mgrid[0:self.n, 0:self.n]
        self.xx = (xx + 0.5) / SS
        self.yy = (yy + 0.5) / SS

    def mask_poly(self, pts):
        img = Image.new("L", (self.n, self.n), 0)
        ImageDraw.Draw(img).polygon([(x * SS, y * SS) for x, y in pts], fill=255)
        return np.asarray(img, dtype=np.float64) / 255.0

    def mask_ellipse(self, cx, cy, rx, ry, rot=0.0):
        x = self.xx - cx
        y = self.yy - cy
        if rot:
            cr, sr = math.cos(rot), math.sin(rot)
            x, y = x * cr + y * sr, -x * sr + y * cr
        return ((x / rx) ** 2 + (y / ry) ** 2 <= 1.0).astype(np.float64)

    def mask_line(self, x0, y0, x1, y1, width):
        """Yuvarlak uçlu kalın çizgi."""
        px = self.xx - x0
        py = self.yy - y0
        dx, dy = x1 - x0, y1 - y0
        L2 = dx * dx + dy * dy
        t = np.clip((px * dx + py * dy) / max(L2, 1e-9), 0, 1)
        qx = px - t * dx
        qy = py - t * dy
        return ((qx * qx + qy * qy) <= (width / 2) ** 2).astype(np.float64)

    def line_t(self, x0, y0, x1, y1):
        """Çizgi boyunca parametre (0..1) — gradyan için."""
        dx, dy = x1 - x0, y1 - y0
        L2 = dx * dx + dy * dy
        return np.clip(((self.xx - x0) * dx + (self.yy - y0) * dy) / max(L2, 1e-9), 0, 1)

    def paint(self, mask, color, alpha=1.0):
        """mask: 0..1, color: (3,) ya da (n,n,3) dizi."""
        m = np.clip(mask, 0, 1) * alpha
        col = np.broadcast_to(np.asarray(color, dtype=np.float64), self.rgb.shape)
        self.rgb = self.rgb * (1 - m[..., None]) + col * m[..., None]
        self.a = self.a + m * (1 - self.a)

    def gradient(self, c0, c1, angle_deg=135.0):
        """Açıya göre iki renk arası gradyan alanı (ışık sol üstten)."""
        ang = math.radians(angle_deg)
        d = (self.xx - self.size / 2) * math.cos(ang) + (self.yy - self.size / 2) * math.sin(ang)
        t = np.clip(d / self.size + 0.5, 0, 1)
        return mix(np.asarray(c0), np.asarray(c1), t)

    def to_tile(self, outline=True, outline_alpha=0.85, outline_color=None):
        """Küçült (alfa-ön-çarpımlı), istenirse 1 px koyu kontur ekle."""
        prem = np.dstack([self.rgb * self.a[..., None], self.a])
        small = prem.reshape(self.size, SS, self.size, SS, 4).mean(axis=(1, 3))
        a = small[..., 3]
        rgb = np.where(a[..., None] > 1e-6, small[..., :3] / np.maximum(a[..., None], 1e-6), 0)
        if outline:
            solid = a > 0.35
            ring = dilate(solid, 1) & ~solid
            # kontur rengi: komşu rengin çok koyusu
            col = outline_color if outline_color is not None else None
            neigh = np.zeros_like(rgb)
            cnt = np.zeros(a.shape)
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    s = shift_noroll(solid, dy, dx)
                    for ch in range(3):
                        neigh[..., ch] += shift_noroll(rgb[..., ch], dy, dx) * s
                    cnt += s
            neigh = neigh / np.maximum(cnt[..., None], 1)
            oc = neigh * 0.25 if col is None else np.broadcast_to(np.asarray(col), rgb.shape)
            rgb = np.where(ring[..., None], oc, rgb)
            a = np.where(ring, np.maximum(a, outline_alpha), a)
            # yarı saydam kenarları sertleştir (piksel ikon netliği)
        a = np.where(a > 0.5, np.maximum(a, 0.0), a)
        return bleed_transparent(rgba(rgb, a))


def tile_from_rgb(rgb, alpha=None):
    img = rgba(rgb, alpha)
    if alpha is not None:
        img = bleed_transparent(img)
    return img


def save_png(arr, path):
    Image.fromarray(arr, "RGBA").save(path, optimize=True)
