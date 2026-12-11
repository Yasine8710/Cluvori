"""Cuts the owl out of the last frame of assets/cluvori.gif and places it on a yellow tile: data/brand/cluvori.png.
Also writes the bare owl for the search bar: src/ui/img/owl-cut.png.

Run: python scripts/make_icon.py, then from src/app: npx --yes @tauri-apps/cli@2 icon ../../data/brand/cluvori.png
"""
import pathlib

from PIL import Image, ImageDraw

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "data" / "brand" / "cluvori.png"
S = 1024

gif = Image.open(ROOT / "assets" / "cluvori.gif")
gif.seek(gif.n_frames - 1)
frame = gif.convert("RGB")
bg = frame.getpixel((5, 5))
owl = frame.crop((100, 112, 345, 392))  # owl with cap, without the shadow under it
# Yellow becomes transparent so the owl sits on a clean tile.
mask = Image.new("L", owl.size, 0)
px, mp = owl.load(), mask.load()
for y in range(owl.size[1]):
    for x in range(owl.size[0]):
        r, g, b = px[x, y]
        d = abs(r - bg[0]) + abs(g - bg[1]) + abs(b - bg[2])
        mp[x, y] = 0 if d < 60 else min(255, (d - 60) * 4)
tile = Image.new("RGBA", (S * 4, S * 4), (0, 0, 0, 0))
ImageDraw.Draw(tile).rounded_rectangle([0, 0, S * 4 - 1, S * 4 - 1], radius=220 * 4, fill=bg + (255,))
h = int(S * 4 * 0.80)
w = int(owl.size[0] * h / owl.size[1])
owl_rgba = owl.convert("RGBA")
owl_rgba.putalpha(mask)
# The bare owl for the search bar capsule.
cut = owl_rgba.crop(owl_rgba.getbbox())
cut.resize((int(cut.size[0] * 192 / cut.size[1]), 192), Image.LANCZOS).save(ROOT / "src" / "ui" / "img" / "owl-cut.png")
owl_rgba = owl_rgba.resize((w, h), Image.LANCZOS)
tile.alpha_composite(owl_rgba, ((S * 4 - w) // 2 + 40, (S * 4 - h) // 2 + 60))
OUT.parent.mkdir(parents=True, exist_ok=True)
tile.resize((S, S), Image.LANCZOS).save(OUT)
print(OUT, bg)
