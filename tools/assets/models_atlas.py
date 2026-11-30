"""Varlık / oyuncu model atlası (models.png): 6 sütun x 25 satır, 32 px hücre.

Hücre düzeni src/models.rs ile aynıdır; her kutunun 6 yüzü ardışık hücrelerdir
ve yüz sırası [+X, -X, +Y, -Y, +Z(üst), -Z(alt)] şeklindedir (X = ileri).

src/app/entities.rs::push_model yüzlere UV'yi farklı yönlerde atar (bazı
yüzlerde doku 90° dönük ya da aynalı görünür). Burada her yüz "dışarıdan
bakıldığında dik" çizilir ve tam olarak o UV eşlemesine göre dönüştürülür:
yanlar yukarı = +Z, üst/alt yüzde ekranın üstü = +X (ileri).
"""

import numpy as np

from texlib import T, c, mix, ramp, rgba, shade, tile_noise, white

COLS = 6
ROWS = 25

FACE_CORNERS = [[1, 5, 7, 3], [0, 2, 6, 4], [2, 3, 7, 6], [0, 4, 5, 1], [4, 6, 7, 5], [0, 1, 3, 2]]
NORMALS = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
PX, NX, PY, NY, PZ, NZ = range(6)


def _corner(i):
    return np.array([i & 1, (i >> 1) & 1, (i >> 2) & 1], dtype=np.float64)


def face_to_texture(face, design):
    """Dik çizilmiş tasarımı, push_model'in UV eşlemesine göre hücre dokusuna çevirir."""
    c0, c1, c2, c3 = [_corner(k) for k in FACE_CORNERS[face]]
    n = np.array(NORMALS[face], dtype=np.float64)
    if face < 4:
        up = np.array([0.0, 0.0, 1.0])
        right = np.cross(-n, up)
    elif face == PZ:
        up = np.array([1.0, 0.0, 0.0])
        right = np.array([0.0, -1.0, 0.0])
    else:
        up = np.array([1.0, 0.0, 0.0])
        right = np.array([0.0, 1.0, 0.0])
    center = (c0 + c1 + c2 + c3) / 4
    out = np.zeros_like(design)
    N = design.shape[0]
    for tr in range(N):
        for tc in range(N):
            u = (tc + 0.5) / N
            v = (tr + 0.5) / N
            p = c3 + u * (c2 - c3) + v * (c0 - c3)
            sx = float(np.dot(p - center, right)) + 0.5
            sy = 0.5 - float(np.dot(p - center, up))
            col = min(N - 1, max(0, int(sx * N)))
            row = min(N - 1, max(0, int(sy * N)))
            out[tr, tc] = design[row, col]
    return out


# ----------------------------------------------------------------------------
#  Tasarım yardımcıları (hepsi 32x32 RGB, dik görünüm)
# ----------------------------------------------------------------------------

YY, XX = np.mgrid[0:T, 0:T]


def fabric(seed, cols, scale=4):
    n = tile_noise(T, scale, seed, octaves=3)
    rgb = ramp(n, [(0, c(cols[0])), (0.55, c(cols[1])), (1, c(cols[2]))])
    weave = ((XX + YY) % 2 == 0) * 0.04
    return shade(rgb, weave)


def edge_shade(rgb, top=0.1, bottom=-0.18, sides=-0.08, width=2):
    s = np.zeros((T, T))
    s[:width, :] += top
    s[-width:, :] += bottom
    s[:, :width] += sides
    s[:, -width:] += sides
    return shade(rgb, s)


def rect(rgb, x0, y0, x1, y1, color):
    rgb[y0:y1, x0:x1] = c(color) if isinstance(color, str) else color
    return rgb


def ellipse_mask(cx, cy, rx, ry):
    return ((XX + 0.5 - cx) / rx) ** 2 + ((YY + 0.5 - cy) / ry) ** 2 <= 1.0


def eye(rgb, cx, cy, w=3, h=3, iris="#3a5a8a", glow=False):
    if glow:
        m = ellipse_mask(cx, cy, w, h)
        rgb[m] = c(iris)
        rgb[ellipse_mask(cx, cy, w * 0.45, h * 0.45)] = c("#ffffff")
        return rgb
    x0, y0 = int(cx - w / 2), int(cy - h / 2)
    rgb[y0:y0 + h, x0:x0 + w] = c("#f4f4f4")
    rgb[y0:y0 + h, x0 + w // 2:x0 + w // 2 + max(1, w // 2)] = c(iris)
    rgb[y0, x0 + w // 2] = shade(c(iris)[None, None, :], -0.5)[0, 0]
    return rgb


# ============================================================================
#  OYUNCU
# ============================================================================

SKIN = ("#b97a52", "#d89a6c", "#ebb88c")
HAIR = ("#2a1a10", "#46301e", "#6a4a2e")
JACKET = ("#1f4e70", "#2c6a94", "#3f86b4")
PANTS = ("#262a3e", "#363b56", "#4a5070")
SHOE = ("#2a1f18", "#3e2e22", "#5a4433")


def player_faces():
    skin = lambda s: fabric(s, SKIN, 2)
    hair = lambda s: fabric(s, HAIR, 8)
    # --- kafa ---
    head = {}
    front = skin(4800)
    front[:7] = hair(4801)[:7]
    front[7, 3:29] = shade(front[7, 3:29], -0.15)
    for x in range(0, T, 5):
        front[7:9, x:x + 2] = hair(4802)[7:9, x:x + 2]  # kâkül uçları
    front = eye(front, 10.5, 15, w=4, h=3)
    front = eye(front, 21.5, 15, w=4, h=3)
    front[12, 8:14] = c(HAIR[1])  # kaşlar
    front[12, 19:25] = c(HAIR[1])
    front[16:21, 15:17] = shade(front[16:21, 15:17], -0.12)  # burun gölgesi
    front[24, 12:21] = c("#8a4a3a")  # ağız
    front[25, 13:20] = shade(front[25, 13:20], -0.08)
    head[PX] = edge_shade(front)
    back = hair(4803)
    back[26:, :] = skin(4804)[26:, :]
    head[NX] = edge_shade(back)
    for f, s in ((PY, 4805), (NY, 4806)):
        side = skin(s)
        side[:11] = hair(s + 10)[:11]
        side[11:24, 18:] = hair(s + 11)[11:24, 18:] if f == PY else side[11:24, 18:]
        if f == NY:
            side[11:24, :14] = hair(s + 12)[11:24, :14]
        ex = 10 if f == PY else 21
        side[14:20, ex:ex + 3] = shade(side[14:20, ex:ex + 3], -0.15)  # kulak
        head[f] = edge_shade(side)
    head[PZ] = hair(4807)
    head[NZ] = shade(skin(4808), -0.15)

    # --- gövde (ceket) ---
    body = {}
    j = lambda s: fabric(s, JACKET, 6)
    f_ = j(4200)
    f_[:4, 9:23] = c("#e9e2d2")  # yaka içi tişört
    f_[2:4, 11:21] = shade(f_[2:4, 11:21], -0.1)
    f_[4:, 15:17] = c("#c9d2dc")  # fermuar
    f_[16:22, 4:11] = shade(f_[16:22, 4:11], -0.18)  # cepler
    f_[16:22, 21:28] = shade(f_[16:22, 21:28], -0.18)
    f_[27:, :] = c("#4a3222")  # kemer
    f_[27:, 14:18] = c("#c9a24a")
    body[PX] = edge_shade(f_)
    b_ = j(4201)
    b_[27:, :] = c("#4a3222")
    b_[6:9, 4:28] = shade(b_[6:9, 4:28], 0.1)
    body[NX] = edge_shade(b_)
    for f, s in ((PY, 4202), (NY, 4203)):
        sd = j(s)
        sd[27:, :] = c("#4a3222")
        body[f] = edge_shade(sd)
    body[PZ] = j(4204)
    body[NZ] = fabric(4205, PANTS, 4)

    # --- kollar ---
    def arm(seed):
        d = {}
        for f in range(4):
            a = j(seed + f)
            a[22:, :] = skin(seed + 10 + f)[22:, :]
            a[21, :] = shade(c(JACKET[0])[None, :], -0.2)[0]
            d[f] = edge_shade(a)
        d[PZ] = j(seed + 5)
        d[NZ] = skin(seed + 6)
        return d

    # --- bacaklar ---
    def leg(seed):
        d = {}
        for f in range(4):
            l_ = fabric(seed + f, PANTS, 4)
            l_[24:, :] = fabric(seed + 10 + f, SHOE, 4)[24:, :]
            l_[24, :] = shade(c(SHOE[2])[None, :], 0.1)[0]
            if f == PX:
                l_[26:28, 6:26] = c("#d8d0c0")  # ayakkabı bağı
            d[f] = edge_shade(l_)
        d[PZ] = fabric(seed + 5, PANTS, 4)
        d[NZ] = c(SHOE[0]) * np.ones((T, T, 3))
        return d

    return {42: body, 48: head, 54: arm(5400), 60: arm(6000), 66: leg(6600), 72: leg(7200)}


# ============================================================================
#  ECHO — soluk, hayaletimsi küçük yaratık (parlayan gözler)
# ============================================================================

def echo_faces():
    base = ("#5a5f7a", "#8a90b0", "#b8bedc")
    skin = lambda s: shade(fabric(s, base, 4), (white(T, s + 1) > 0.9) * 0.15)
    body = {f: edge_shade(skin(100 + f)) for f in range(6)}
    for f in (PX, NX, PY, NY):
        rib = body[f]
        for y in (10, 15, 20):
            rib[y, 6:26] = shade(rib[y, 6:26], -0.2)
        body[f] = rib
    head = {f: edge_shade(skin(200 + f)) for f in range(6)}
    hf = head[PX]
    hf = eye(hf, 10, 13, w=4.5, h=3.5, iris="#3ff0ff", glow=True)
    hf = eye(hf, 22, 13, w=4.5, h=3.5, iris="#3ff0ff", glow=True)
    for k, x in enumerate(range(8, 25, 3)):
        hf[22 + (k % 2), x:x + 2] = c("#1a1c28")
    hf[21, 8:25] = c("#2a2c3c")
    head[PX] = hf
    head[PZ][4:8, 6:10] = c("#3a3e56")  # boynuz kökleri
    head[PZ][4:8, 22:26] = c("#3a3e56")
    leg = {f: edge_shade(fabric(300 + f, ("#3a3e56", "#5a5f7a", "#7a80a0"), 4)) for f in range(6)}
    for f in range(4):
        leg[f][26:, :] = c("#2a2c3c")
    return {0: body, 6: head, 12: leg, 18: {f: v.copy() for f, v in leg.items()}}


# ============================================================================
#  ABYSSAL SNARE — su dibinde pusu kuran avcı (çene + dişler)
# ============================================================================

def snare_faces():
    base = ("#16302c", "#24504a", "#3a7a6e")

    def scales(seed):
        rgb = fabric(seed, base, 4)
        sc = ((XX // 4 + (YY // 4) % 2) % 2 == 0) & ((YY % 4) == 0)
        rgb = np.where(sc[..., None], shade(rgb, -0.25), rgb)
        spots = white(T, seed + 3) > 0.94
        return np.where(spots[..., None], c("#7ad0a0"), rgb)

    body = {f: edge_shade(scales(2400 + f)) for f in range(6)}
    for x in range(4, 28, 6):  # sırt dikenleri (üst yüz)
        body[PZ][14:18, x:x + 3] = c("#c9d8a0")
    head = {f: edge_shade(scales(3000 + f)) for f in range(6)}
    hf = head[PX]
    hf[14:24, 2:30] = c("#1a0a0c")  # ağız
    for x in range(3, 29, 3):
        hf[14:17, x:x + 2] = c("#f0ead8")  # üst dişler
        hf[21:24, x + 1:x + 3] = c("#f0ead8")  # alt dişler
    hf = eye(hf, 8, 7, w=3.5, h=2.5, iris="#f0d83a", glow=True)
    hf = eye(hf, 24, 7, w=3.5, h=2.5, iris="#f0d83a", glow=True)
    head[PX] = hf
    head[PZ] = eye(head[PZ], 9, 10, 3, 3, "#f0d83a", glow=True)
    head[PZ] = eye(head[PZ], 9, 22, 3, 3, "#f0d83a", glow=True)
    return {24: body, 30: head}


# ============================================================================
#  CURSED TAINT — parlayan damarlı lanetli küp
# ============================================================================

def taint_faces():
    out = {}
    for f in range(6):
        n = tile_noise(T, 4, 3600 + f, octaves=4)
        rgb = ramp(n, [(0, c("#12061c")), (0.6, c("#2e0f44")), (1, c("#4a1a6a"))])
        vein = np.abs(tile_noise(T, 3, 3610 + f, octaves=3) - 0.5) < 0.035
        rgb = np.where(vein[..., None], c("#ff4ad8"), rgb)
        rune = ellipse_mask(16, 16, 6, 6) & ~ellipse_mask(16, 16, 4.2, 4.2)
        rgb = np.where(rune[..., None], c("#ff8ae8"), rgb)
        rgb[15:17, 15:17] = c("#ffffff")
        out[f] = edge_shade(rgb, top=0.05, bottom=-0.3, sides=-0.2)
    return {36: out}


# ============================================================================
#  ÇİFTLİK HAYVANLARI
# ============================================================================

def chicken_faces():
    feather = ("#d8d2c6", "#efeae0", "#ffffff")
    fb = lambda s: fabric(s, feather, 6)
    body = {f: edge_shade(fb(7800 + f)) for f in range(6)}
    for f in (PY, NY):  # kanatlar
        w = body[f]
        m = ellipse_mask(16, 16, 11, 8)
        w[m] = shade(w[m], -0.1)
        for y in (16, 19, 22):
            w[y, 8:24] = shade(w[y, 8:24], -0.15)
        body[f] = w
    body[NX][4:14, 8:24] = shade(body[NX][4:14, 8:24], -0.12)  # kuyruk
    head = {f: edge_shade(fb(8400 + f)) for f in range(6)}
    hf = head[PX]
    hf[14:20, 11:21] = c("#f0a020")  # gaga
    hf[17:20, 11:21] = c("#c87a10")
    hf[20:27, 13:19] = c("#d82a2a")  # sarkık ibik
    hf = eye(hf, 7, 11, w=3, h=3, iris="#101010")
    hf = eye(hf, 25, 11, w=3, h=3, iris="#101010")
    head[PX] = hf
    for f in (PY, NY):
        s = head[f]
        ex = 24 if f == PY else 6  # gözler öne yakın
        s[10:13, ex:ex + 3] = c("#101010")
        head[f] = s
    head[PZ][:, 13:19] = c("#e03030")  # ibik
    leg = {f: edge_shade(fabric(9000 + f, ("#b8780a", "#e0a020", "#f4c040"), 4)) for f in range(6)}
    return {78: body, 84: head, 90: leg}


def quad_faces(base_cell, head_cell, leg_cell, coat, face_fn, leg_cols, hoof, patches=None, wool=False, seed=0):
    def coat_rgb(s):
        if wool:
            n = tile_noise(T, 8, s, octaves=3)
            curls = 0.5 + 0.5 * np.sin(XX * 1.6) * np.sin(YY * 1.6)
            return ramp(n * 0.5 + curls * 0.5, [(0, c(coat[0])), (0.5, c(coat[1])), (1, c(coat[2]))])
        rgb = fabric(s, coat, 4)
        if patches:
            p = tile_noise(T, 3, s + 50, octaves=2) > 0.56
            rgb = np.where(p[..., None], fabric(s + 51, patches, 4), rgb)
        return rgb

    body = {f: edge_shade(coat_rgb(seed + f)) for f in range(6)}
    head = {f: edge_shade(coat_rgb(seed + 10 + f)) for f in range(6)}
    head = face_fn(head)
    leg = {}
    for f in range(6):
        l_ = fabric(seed + 20 + f, leg_cols, 4)
        if f < 4:
            l_[25:, :] = c(hoof)
        elif f == NZ:
            l_[:, :] = c(hoof)
        leg[f] = edge_shade(l_)
    return {base_cell: body, head_cell: head, leg_cell: leg}


def pig_face(head):
    hf = head[PX]
    snout = ellipse_mask(16, 20, 8, 5.5)
    hf[snout] = c("#e88a92")
    hf[18:22, 12:14] = c("#7a3040")
    hf[18:22, 19:21] = c("#7a3040")
    hf = eye(hf, 9, 11, w=3, h=3, iris="#1a1a1a")
    hf = eye(hf, 23, 11, w=3, h=3, iris="#1a1a1a")
    head[PX] = hf
    head[PZ][2:8, 2:9] = shade(head[PZ][2:8, 2:9], -0.15)  # kulaklar
    head[PZ][2:8, 23:30] = shade(head[PZ][2:8, 23:30], -0.15)
    return head


def cow_face(head):
    hf = head[PX]
    hf[20:30, 6:26] = c("#e8b8a0")  # burun bölgesi
    hf[23:26, 10:13] = c("#6a3a2a")
    hf[23:26, 19:22] = c("#6a3a2a")
    hf = eye(hf, 8, 12, w=3, h=3, iris="#1a1a1a")
    hf = eye(hf, 24, 12, w=3, h=3, iris="#1a1a1a")
    hf[2:8, 2:10] = c("#1e1e22")  # siyah benek
    head[PX] = hf
    head[PZ][10:16, 1:6] = c("#e8e0c8")  # boynuzlar
    head[PZ][10:16, 26:31] = c("#e8e0c8")
    return head


def sheep_face(head):
    hf = head[PX]
    face = ellipse_mask(16, 19, 10, 11)
    hf[face] = fabric(13900, ("#6a5a4a", "#8a7a68", "#a8987e"), 4)[face]
    hf = eye(hf, 11, 15, w=3, h=2, iris="#1a1a1a")
    hf = eye(hf, 21, 15, w=3, h=2, iris="#1a1a1a")
    hf[24, 13:19] = c("#3a2e24")
    hf[22:25, 15:17] = c("#3a2e24")
    head[PX] = hf
    return head


def build_models_atlas():
    atlas = np.zeros((ROWS * T, COLS * T, 4), dtype=np.uint8)
    groups = {}
    groups.update(echo_faces())
    groups.update(snare_faces())
    groups.update(taint_faces())
    groups.update(player_faces())
    groups.update(chicken_faces())
    groups.update(quad_faces(96, 102, 108, ("#d88088", "#eba0a6", "#f8c0c4"), pig_face,
                             ("#d88088", "#eba0a6", "#f8c0c4"), "#7a4a4a", seed=9600))
    groups.update(quad_faces(114, 120, 126, ("#d8d4cc", "#efebe4", "#ffffff"), cow_face,
                             ("#d8d4cc", "#efebe4", "#ffffff"), "#2a2420",
                             patches=("#141416", "#24242a", "#34343c"), seed=11400))
    groups.update(quad_faces(132, 138, 144, ("#cfc6b2", "#e8e1d0", "#faf7ee"), sheep_face,
                             ("#6a5a4a", "#8a7a68", "#a8987e"), "#2a221c", wool=True, seed=13200))
    for start, faces in groups.items():
        for f in range(6):
            cell = start + f
            design = faces[f]
            tex = face_to_texture(f, design)
            r, col = divmod(cell, COLS)
            atlas[r * T:(r + 1) * T, col * T:(col + 1) * T] = rgba(tex)
    return atlas


def model_previews(atlas):
    """Kullanılmayan eski tekil dokuların yerine: model yüzlerinin önizleme sayfaları."""

    def sheet(cells):
        img = np.zeros((2 * T, 3 * T, 4), dtype=np.uint8)
        for k, cell in enumerate(cells[:6]):
            r, col = divmod(cell, COLS)
            ry, rx = divmod(k, 3)
            img[ry * T:(ry + 1) * T, rx * T:(rx + 1) * T] = atlas[r * T:(r + 1) * T, col * T:(col + 1) * T]
        return img

    return {
        "echo.png": sheet(list(range(6, 12))),
        "snare.png": sheet(list(range(30, 36))),
        "taint.png": sheet(list(range(36, 42))),
        "player.png": sheet(list(range(48, 54))),
    }
