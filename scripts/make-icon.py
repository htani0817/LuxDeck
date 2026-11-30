# アプリのアイコン（Assets/BrightDeck.png と .ico）を作る。
# 使い方: py -3.13 scripts/make-icon.py   （Pillow と Windows の Segoe Fluent Icons が必要）
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

SIZE = 256
SCALE = 4  # 大きく描いてから縮めて、縁をなめらかにする
TOP = (255, 184, 48)  # 上の色（明るい黄色寄りのオレンジ）
BOTTOM = (240, 116, 0)  # 下の色（濃いオレンジ）
GLYPH = "\uE706"  # 太陽（明るさ）

root = Path(__file__).resolve().parent.parent
assets = root / "src" / "BrightDeck.App" / "Assets"
big = SIZE * SCALE

# 縦のグラデーション
gradient = Image.new("RGBA", (big, big))
draw = ImageDraw.Draw(gradient)
for y in range(big):
    t = y / (big - 1)
    color = tuple(round(TOP[i] + (BOTTOM[i] - TOP[i]) * t) for i in range(3)) + (255,)
    draw.line([(0, y), (big, y)], fill=color)

# 角の丸い四角で切り抜く（SoundDeck と同じ余白と丸み）
mask = Image.new("L", (big, big), 0)
ImageDraw.Draw(mask).rounded_rectangle(
    [7 * SCALE, 7 * SCALE, 249 * SCALE, 249 * SCALE], radius=56 * SCALE, fill=255
)
icon = Image.new("RGBA", (big, big), (0, 0, 0, 0))
icon.paste(gradient, (0, 0), mask)

# 白い太陽を真ん中に描く
font = ImageFont.truetype("C:/Windows/Fonts/SegoeIcons.ttf", 150 * SCALE)
glyph_draw = ImageDraw.Draw(icon)
left, top, right, bottom = glyph_draw.textbbox((0, 0), GLYPH, font=font)
x = (big - (right - left)) / 2 - left
y = (big - (bottom - top)) / 2 - top
glyph_draw.text((x, y), GLYPH, font=font, fill=(255, 255, 255, 255))

icon = icon.resize((SIZE, SIZE), Image.LANCZOS)
icon.save(assets / "BrightDeck.png")
icon.save(
    assets / "BrightDeck.ico",
    sizes=[(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (256, 256)],
)
print("作成:", assets / "BrightDeck.png", assets / "BrightDeck.ico")
