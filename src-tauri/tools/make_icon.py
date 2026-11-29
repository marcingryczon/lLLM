"""Generate the 1024px source icon for lLLM.

The name starts with a lowercase "l": it is drawn in Cascadia Code (the font of
the in-app logo), whose "l" has a tail, so "lLLM" does not read as "ILLM".

    python tools/make_icon.py && npx tauri icon tools/app-icon.png
"""
import glob
import os
from PIL import Image, ImageDraw, ImageFont, ImageFilter

S = 1024
TEXT = "lLLM"
MAX_TEXT_WIDTH = 760  # inside the rounded frame, with margin

img = Image.new("RGBA", (S, S), (15, 17, 23, 255))
d = ImageDraw.Draw(img)

d.rounded_rectangle(
    [64, 64, S - 64, S - 64],
    radius=200,
    fill=(24, 26, 34, 255),
    outline=(96, 140, 255, 255),
    width=18,
)


def load_font(size: int) -> ImageFont.FreeTypeFont:
    """Cascadia Code Bold (variable font), falling back to Consolas Bold."""
    for path, variation in [
        ("C:/Windows/Fonts/CascadiaCode.ttf", b"Bold"),
        ("C:/Windows/Fonts/CascadiaMono.ttf", b"Bold"),
        ("C:/Windows/Fonts/consolab.ttf", None),
    ]:
        if not glob.glob(path):
            continue
        font = ImageFont.truetype(path, size)
        if variation:
            try:
                font.set_variation_by_name(variation)
            except (OSError, ValueError):
                pass
        return font
    raise SystemExit("no suitable monospace font found (Cascadia Code / Consolas)")


size = 420
font = load_font(size)
while d.textlength(TEXT, font=font) > MAX_TEXT_WIDTH:
    size -= 10
    font = load_font(size)

glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
gd = ImageDraw.Draw(glow)
gd.text((S // 2, S // 2), TEXT, font=font, fill=(80, 150, 255, 110), anchor="mm")
glow = glow.filter(ImageFilter.GaussianBlur(34))
img = Image.alpha_composite(img, glow)

d = ImageDraw.Draw(img)
d.text((S // 2, S // 2), TEXT, font=font, fill=(235, 238, 245, 255), anchor="mm")

out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "app-icon.png")
img.save(out)
print(f"saved {out} (font size {size})")
