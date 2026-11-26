"""Значок exe из спрайта котика: python -I assets/make_icon.py

Берёт первый кадр «idle» из sprites/atlas.png и сохраняет assets/nortexcat.ico
(16–256 пикселей, прозрачный фон).
"""
import json
import os

from PIL import Image

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
meta = json.load(open(os.path.join(root, "sprites", "atlas.json"), encoding="utf-8"))
x, y, w, h = meta["anims"]["idle"][0][:4]
atlas = Image.open(os.path.join(root, "sprites", "atlas.png")).convert("RGBA")
cat = atlas.crop((x, y, x + w, y + h))
cat = cat.crop(cat.getbbox())
side = max(cat.size)
square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
square.paste(cat, ((side - cat.width) // 2, side - cat.height))
square = square.resize((256, 256), Image.LANCZOS)
out = os.path.join(root, "assets", "nortexcat.ico")
square.save(out, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
square.save(os.path.join(root, "assets", "nortexcat.png"))
print(out)
