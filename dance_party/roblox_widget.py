#!/usr/bin/env python3
"""Genera el overlay PNG transparente del widget de 4 regalos de TikTok LIVE
(Priority Plus, Meteor, Fatality, Statue) para la banda superior derecha del canvas 9:16
de roblox_live (fuera de Roblox, igual que el video de referencia).
"""

import os
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ASSETS_DIR = Path(__file__).resolve().parent / "assets" / "gifts"
OUT_DIR = Path(__file__).resolve().parent / "assets" / "overlays"

FONT_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
]

WIDGET_ROWS = [
    ("gift_bravo.png", "Priority Plus"),
    ("gift_doughnut.png", "Meteor"),
    ("gift_hand_hearts.png", "Fatality"),
    ("gift_corgi.png", "Statue"),
]


def _load_font(size: int) -> ImageFont.FreeTypeFont:
    for fp in FONT_CANDIDATES:
        if os.path.exists(fp):
            try:
                return ImageFont.truetype(fp, size)
            except Exception:
                pass
    return ImageFont.load_default()


def render_widget(target_width: int = 720) -> Path:
    scale = max(0.6, float(target_width) / 720.0)
    icon_sz = int(round(38 * scale))
    row_h = int(round(48 * scale))
    pad_x = int(round(12 * scale))
    pad_y = int(round(8 * scale))
    gap_x = int(round(12 * scale))
    font_sz = int(round(22 * scale))
    font = _load_font(font_sz)

    # Medir ancho necesario
    dummy = Image.new("RGBA", (10, 10), (0, 0, 0, 0))
    dd = ImageDraw.Draw(dummy)
    max_txt_w = 0
    for _, label in WIDGET_ROWS:
        bbox = dd.textbbox((0, 0), label, font=font)
        max_txt_w = max(max_txt_w, bbox[2] - bbox[0])

    canvas_w = pad_x * 2 + icon_sz + gap_x + max_txt_w + int(round(10 * scale))
    canvas_h = pad_y * 2 + row_h * len(WIDGET_ROWS)
    # Dimensiones pares para FFmpeg
    canvas_w += canvas_w % 2
    canvas_h += canvas_h % 2

    img = Image.new("RGBA", (canvas_w, canvas_h), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    for idx, (icon_file, label) in enumerate(WIDGET_ROWS):
        y_top = pad_y + idx * row_h
        icon_path = ASSETS_DIR / icon_file
        if not icon_path.exists():
            icon_path = ASSETS_DIR / "gift_rose.png"
        if icon_path.exists():
            try:
                ic = Image.open(icon_path).convert("RGBA")
                ic = ic.resize((icon_sz, icon_sz), Image.Resampling.LANCZOS)
                iy = y_top + (row_h - icon_sz) // 2
                img.paste(ic, (pad_x, iy), ic)
            except Exception:
                pass

        tx = pad_x + icon_sz + gap_x
        bbox = draw.textbbox((0, 0), label, font=font)
        th = bbox[3] - bbox[1]
        ty = y_top + (row_h - th) // 2 - bbox[1]
        # Sombra sutil negra para máxima nitidez tanto sobre negro como sobre fondo difuminado
        stroke_w = max(1, int(round(2 * scale)))
        draw.text(
            (tx, ty),
            label,
            font=font,
            fill=(255, 255, 255, 255),
            stroke_width=stroke_w,
            stroke_fill=(0, 0, 0, 220),
        )

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    out_path = OUT_DIR / f"roblox_gift_widget_{int(target_width)}.png"
    img.save(out_path)
    return out_path


if __name__ == "__main__":
    widths = [int(a) for a in sys.argv[1:]] if len(sys.argv) > 1 else [720, 1080]
    for w in widths:
        p = render_widget(w)
        print(f"OK {p}")
