#!/usr/bin/env python3
"""Project M doku üreticisi — tüm oyun dokularını sıfırdan, koddan üretir.

Kullanım (depo kökünden):
    python3 tools/assets/generate_textures.py            # textures/*.png yazar
    python3 tools/assets/generate_textures.py --preview  # ayrıca önizleme sayfası

Gereksinimler: Python 3.10+, numpy, Pillow.
Çıktılar:
    textures/block.png   16x16 hücre x 32 px blok/eşya atlası (512x512)
    textures/models.png  6x25 hücre x 32 px varlık/oyuncu yüz atlası (192x800)
    textures/echo.png, snare.png, taint.png, player.png  model önizlemeleri
"""

import os
import sys

import numpy as np
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import items_atlas  # noqa: E402,F401  (hücreleri TILES'a kaydeder)
import biomes_atlas  # noqa: E402,F401  (yeni biyom blokları, 192+)
from blocks_atlas import TILES  # noqa: E402
from models_atlas import build_models_atlas, model_previews  # noqa: E402
from texlib import T, save_png  # noqa: E402

ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
OUT_DIR = os.path.join(ROOT, "textures")

# Oyun kodunun kullandığı tüm hücreler üretilmeli (0..191 + biyom blokları).
REQUIRED = set(range(0, 192)) | set(range(192, 209))


def build_block_atlas():
    missing = sorted(REQUIRED - set(TILES))
    if missing:
        raise SystemExit(f"Eksik atlas hücreleri: {missing}")
    atlas = np.zeros((16 * T, 16 * T, 4), dtype=np.uint8)
    for idx, (fn, i) in sorted(TILES.items()):
        img = fn(i)
        assert img.shape == (T, T, 4), (idx, img.shape)
        r, col = divmod(idx, 16)
        atlas[r * T:(r + 1) * T, col * T:(col + 1) * T] = img
    return atlas


def preview_sheet(atlas, path, cells=256, scale=2):
    s = T * scale
    cols = 16
    rows = (cells + cols - 1) // cols
    sheet = Image.new("RGBA", (cols * (s + 4), rows * (s + 14)), (36, 38, 44, 255))
    d = ImageDraw.Draw(sheet)
    checker = Image.new("RGBA", (s, s))
    cd = ImageDraw.Draw(checker)
    for y in range(0, s, 8):
        for x in range(0, s, 8):
            cd.rectangle([x, y, x + 7, y + 7], fill=(90, 90, 96, 255) if (x + y) // 8 % 2 else (60, 60, 66, 255))
    for i in range(cells):
        r, cc = divmod(i, 16)
        tile_img = Image.fromarray(atlas[r * T:(r + 1) * T, cc * T:(cc + 1) * T], "RGBA").resize((s, s), Image.NEAREST)
        bg = checker.copy()
        bg.alpha_composite(tile_img)
        x = cc * (s + 4)
        y = r * (s + 14)
        sheet.paste(bg, (x, y + 12))
        d.text((x + 2, y), str(i), fill=(255, 255, 255, 255))
    sheet.save(path)


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    atlas = build_block_atlas()
    save_png(atlas, os.path.join(OUT_DIR, "block.png"))
    models = build_models_atlas()
    save_png(models, os.path.join(OUT_DIR, "models.png"))
    for name, img in model_previews(models).items():
        save_png(img, os.path.join(OUT_DIR, name))
    print(f"block.png {atlas.shape[1]}x{atlas.shape[0]}, models.png {models.shape[1]}x{models.shape[0]} yazıldı.")
    if "--preview" in sys.argv:
        out = sys.argv[sys.argv.index("--preview") + 1] if len(sys.argv) > sys.argv.index("--preview") + 1 else "preview.png"
        preview_sheet(atlas, out)
        print(f"önizleme: {out}")


if __name__ == "__main__":
    main()
