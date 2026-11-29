"""Generate the 1024px source icon for lLLM."""
import glob
from PIL import Image, ImageDraw, ImageFont, ImageFilter

S = 1024
img = Image.new("RGBA", (S, S), (15, 17, 23, 255))
d = ImageDraw.Draw(img)

d.rounded_rectangle(
    [64, 64, S - 64, S - 64],
    radius=200,
    fill=(24, 26, 34, 255),
    outline=(96, 140, 255, 255),
    width=18,
)

text = "LLM"
candidates = [
    "C:/Windows/Fonts/arialbd.ttf",
    "C:/Windows/Fonts/calibrib.ttf",
    "C:/Windows/Fonts/segoeuib.ttf",
    "C:/Windows/Fonts/arial.ttf",
]
font_path = next((p for p in candidates if glob.glob(p)), None)
if font_path is None:
    raise SystemExit("no suitable font found")
font = ImageFont.truetype(font_path, 400)

glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
gd = ImageDraw.Draw(glow)
gd.text((S // 2, S // 2), text, font=font, fill=(80, 150, 255, 110), anchor="mm")
glow = glow.filter(ImageFilter.GaussianBlur(34))
img = Image.alpha_composite(img, glow)

d = ImageDraw.Draw(img)
d.text((S // 2, S // 2), text, font=font, fill=(235, 238, 245, 255), anchor="mm")

out = r"D:\Pulpit\lLLM\src-tauri\tools\app-icon.png"
img.save(out)
print("saved", out)
