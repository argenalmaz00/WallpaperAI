#!/usr/bin/env python3
"""Generate the Wallpaper AI application icon (multi-resolution .ico + PNG).

Requires Pillow. Run from the repository root:
    python scripts/gen_icon.py
Outputs:
    assets/wallpaperai.ico        (16, 20, 24, 32, 40, 48, 64, 128, 256 px)
    assets/wallpaperai-256.png    (preview / source icon; the app uses crates/wallpaper-gui/icons/icon.ico)
    assets/wallpaperai-64.png     (preview / docs)
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
S = 1024


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def rounded_mask(size, box, radius):
    m = Image.new("L", size, 0)
    ImageDraw.Draw(m).rounded_rectangle(box, radius=radius, fill=255)
    return m


def draw_background():
    top = (37, 99, 235)      # #2563EB
    bottom = (67, 56, 202)   # #4338CA
    grad = Image.new("RGB", (S, S))
    px = grad.load()
    for y in range(S):
        ty = y / (S - 1)
        for x in range(S):
            tx = x / (S - 1)
            px[x, y] = lerp(top, bottom, 0.55 * tx + 0.45 * ty)
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    mask = rounded_mask((S, S), (28, 28, S - 28, S - 28), 228)
    img.paste(grad, (0, 0), mask)
    # Soft highlight in the upper-left corner for depth.
    glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse((60, -160, 720, 500), fill=(255, 255, 255, 34))
    glow = glow.filter(ImageFilter.GaussianBlur(70))
    glow.putalpha(Image.composite(glow.getchannel("A"), Image.new("L", (S, S), 0), mask))
    img = Image.alpha_composite(img, glow)
    # Thin light rim.
    rim = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(rim).rounded_rectangle(
        (34, 34, S - 34, S - 34), radius=222, outline=(255, 255, 255, 46), width=10
    )
    return Image.alpha_composite(img, rim)


def draw_scene():
    """Framed landscape picture with snow-capped mountains and a sun."""
    layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    # Sky inside the photo.
    sky = Image.new("RGB", (S, S))
    sp = sky.load()
    c_top = (147, 197, 253)
    c_bot = (224, 242, 254)
    for y in range(S):
        t = min(1.0, max(0.0, (y - 270) / 500.0))
        col = lerp(c_top, c_bot, t)
        for x in range(S):
            sp[x, y] = col
    scene = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    scene.paste(sky, (0, 0))
    sd = ImageDraw.Draw(scene)
    # Sun with a soft halo.
    halo = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(halo).ellipse((628, 288, 826, 486), fill=(253, 224, 71, 90))
    halo = halo.filter(ImageFilter.GaussianBlur(26))
    scene = Image.alpha_composite(scene, halo)
    sd = ImageDraw.Draw(scene)
    sd.ellipse((660, 320, 794, 454), fill=(254, 240, 138, 255))
    sd.ellipse((684, 344, 770, 430), fill=(253, 224, 71, 255))

    # Back mountain range.
    back = (96, 165, 250, 255)
    sd.polygon(
        [(140, 800), (300, 476), (410, 600), (548, 430), (760, 660), (900, 560), (900, 820), (140, 820)],
        fill=back,
    )
    # Snow caps (back range).
    snow = (255, 255, 255, 255)
    sd.polygon([(300, 476), (346, 552), (326, 536), (312, 556), (292, 534), (268, 548)], fill=snow)
    sd.polygon([(548, 430), (598, 502), (574, 486), (558, 510), (534, 484), (506, 500)], fill=snow)
    # Front mountain range.
    front = (49, 46, 129, 255)
    sd.polygon(
        [(140, 830), (140, 670), (292, 586), (470, 716), (642, 582), (820, 694), (900, 646), (900, 830)],
        fill=front,
    )
    # Snow on the front peak.
    sd.polygon([(642, 582), (684, 640), (664, 628), (650, 648), (630, 624), (606, 640)], fill=snow)
    # Subtle ridge highlights.
    ridge = (99, 102, 241, 210)
    sd.line([(642, 582), (720, 650), (820, 694)], fill=ridge, width=10, joint="curve")

    # Clip the scene to the rounded photo opening.
    inner_mask = rounded_mask((S, S), (182, 282, 842, 760), 48)
    scene.putalpha(inner_mask)
    layer = Image.alpha_composite(layer, scene)
    return layer


def draw_icon():
    img = draw_background()

    # Shadow under the picture card.
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle(
        (152, 268, 872, 812), radius=78, fill=(15, 23, 42, 120)
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(22))
    img = Image.alpha_composite(img, shadow)

    # White picture frame.
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((150, 244, 874, 790), radius=76, fill=(255, 255, 255, 255))
    # Landscape scene clipped inside the frame opening.
    img = Image.alpha_composite(img, draw_scene())

    # AI sparkles (drawn last, overlapping the top-right corner of the frame).
    def star_pts(cx, cy, r_out, r_in):
        return [
            (cx, cy - r_out), (cx + r_in, cy - r_in),
            (cx + r_out, cy), (cx + r_in, cy + r_in),
            (cx, cy + r_out), (cx - r_in, cy + r_in),
            (cx - r_out, cy), (cx - r_in, cy - r_in),
        ]

    def draw_star(cx, cy, r_out, r_in, shadow_off, shadow_blur):
        pts = star_pts(cx, cy, r_out, r_in)
        shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        ImageDraw.Draw(shadow).polygon([(x, y + shadow_off) for x, y in pts], fill=(15, 23, 42, 110))
        shadow = shadow.filter(ImageFilter.GaussianBlur(shadow_blur))
        nonlocal img
        img = Image.alpha_composite(img, shadow)
        ImageDraw.Draw(img).polygon(pts, fill=(255, 255, 255, 255))

    # Soft highlight halo behind the big sparkle.
    halo = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(halo).ellipse((630, 66, 950, 386), fill=(255, 255, 255, 50))
    halo = halo.filter(ImageFilter.GaussianBlur(34))
    img = Image.alpha_composite(img, halo)

    draw_star(786, 232, 132, 34, 12, 8)
    draw_star(628, 168, 62, 16, 7, 6)
    ImageDraw.Draw(img).polygon(star_pts(922, 384, 34, 9), fill=(255, 255, 255, 255))

    return img


def main():
    ASSETS.mkdir(parents=True, exist_ok=True)
    master = draw_icon()
    master.save(ASSETS / "wallpaperai-master.png")
    png256 = master.resize((256, 256), Image.Resampling.LANCZOS)
    png256.save(ASSETS / "wallpaperai-256.png")
    master.resize((64, 64), Image.Resampling.LANCZOS).save(ASSETS / "wallpaperai-64.png")
    sizes = [(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (128, 128), (256, 256)]
    master.save(ASSETS / "wallpaperai.ico", format="ICO", sizes=sizes)
    # A small preview sheet to eyeball tiny sizes.
    sheet = Image.new("RGBA", (16 + 24 + 32 + 48 + 64 + 128 + 60, 140), (240, 240, 240, 255))
    x = 8
    for s in (16, 24, 32, 48, 64, 128):
        im = master.resize((s, s), Image.Resampling.LANCZOS)
        sheet.alpha_composite(im, (x, 8))
        x += s + 8
    sheet.save(ASSETS / "wallpaperai-preview.png")
    print("wrote", ASSETS / "wallpaperai.ico", (ASSETS / "wallpaperai.ico").stat().st_size, "bytes")
    print("wrote", ASSETS / "wallpaperai-256.png", (ASSETS / "wallpaperai-256.png").stat().st_size, "bytes")


if __name__ == "__main__":
    main()
