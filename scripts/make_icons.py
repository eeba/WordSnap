#!/usr/bin/env python3
"""生成 WordSnap 应用图标：macOS 风格圆角方块 + 选区框 + 闪电捕获符号。"""
import math
import os
import shutil
import subprocess

from PIL import Image, ImageDraw, ImageFilter

S = 1024
os.makedirs("icons", exist_ok=True)

# 圆角方块底
pad = S * 0.06
radius = S * 0.225
grad = Image.new("RGBA", (S, S), (0, 0, 0, 0))
gd = ImageDraw.Draw(grad)
top, bot = (78, 70, 220), (38, 32, 96)
for y in range(S):
    t = y / S
    c = tuple(int(top[i] * (1 - t) + bot[i] * t) for i in range(3)) + (255,)
    gd.line([(0, y), (S, y)], fill=c)

mask = Image.new("L", (S, S), 0)
md = ImageDraw.Draw(mask)
md.rounded_rectangle([pad, pad, S - pad, S - pad], radius=radius, fill=255)
img = Image.composite(grad, Image.new("RGBA", (S, S), (0, 0, 0, 0)), mask)

# 顶部高光
hi = Image.new("RGBA", (S, S), (0, 0, 0, 0))
hd = ImageDraw.Draw(hi)
hd.ellipse([pad, pad - S * 0.35, S - pad, pad + S * 0.55], fill=(255, 255, 255, 36))
hi = hi.filter(ImageFilter.GaussianBlur(60))
img = Image.alpha_composite(img, hi)
img = Image.composite(img, Image.new("RGBA", (S, S), (0, 0, 0, 0)), mask)

d = ImageDraw.Draw(img)

# 选区框（虚线）
cx, cy = S * 0.5, S * 0.52
bw, bh = S * 0.30, S * 0.36
x0, y0, x1, y1 = cx - bw, cy - bh, cx + bw, cy + bh
lw = int(S * 0.016)
dash, gap = int(S * 0.030), int(S * 0.024)


def dashed_line(draw, p0, p1, color, lw, dash, gap):
    ax, ay = p0
    bx, by = p1
    L = math.hypot(bx - ax, by - ay)
    if L == 0:
        return
    ux, uy = (bx - ax) / L, (by - ay) / L
    t = 0.0
    while t < L:
        t2 = min(t + dash, L)
        draw.line(
            [(ax + ux * t, ay + uy * t), (ax + ux * t2, ay + uy * t2)],
            fill=color, width=lw,
        )
        t = t2 + gap


col = (255, 255, 255, 225)
for a, b in [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)),
             ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))]:
    dashed_line(d, a, b, col, lw, dash, gap)

# 四角手柄
hs = int(S * 0.028)
for hx, hy in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]:
    d.rounded_rectangle([hx - hs, hy - hs, hx + hs, hy + hs],
                        radius=int(hs * 0.4), fill=(255, 255, 255, 255))

# 闪电
bolt = [
    (cx - S * 0.045, cy - S * 0.155), (cx + S * 0.095, cy - S * 0.155),
    (cx + S * 0.015, cy - S * 0.020), (cx + S * 0.110, cy - S * 0.020),
    (cx - S * 0.065, cy + S * 0.185), (cx - S * 0.010, cy + S * 0.030),
    (cx - S * 0.105, cy + S * 0.030),
]
d.polygon(bolt, fill=(255, 214, 90, 255))

img.save("icons/icon_1024.png")

for size in [16, 32, 64, 128, 256, 512]:
    img.resize((size, size), Image.LANCZOS).save(f"icons/{size}x{size}.png")
img.resize((128, 128), Image.LANCZOS).save("icons/128x128.png")
img.resize((256, 256), Image.LANCZOS).save("icons/icon.png")

# .icns
shutil.rmtree("icons/AppIcon.iconset", ignore_errors=True)
os.makedirs("icons/AppIcon.iconset", exist_ok=True)
sizes = {
    "icon_16x16.png": 16, "icon_16x16@2x.png": 32,
    "icon_32x32.png": 32, "icon_32x32@2x.png": 64,
    "icon_128x128.png": 128, "icon_128x128@2x.png": 256,
    "icon_256x256.png": 256, "icon_256x256@2x.png": 512,
    "icon_512x512.png": 512, "icon_512x512@2x.png": 1024,
}
for name, px in sizes.items():
    img.resize((px, px), Image.LANCZOS).save(f"icons/AppIcon.iconset/{name}")
subprocess.run(["iconutil", "-c", "icns", "icons/AppIcon.iconset",
                "-o", "icons/icon.icns"], check=True)
print("icons done:", os.path.getsize("icons/icon.icns"), "bytes")
