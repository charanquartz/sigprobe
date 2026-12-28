"""Convert SigProbe dark and light PNG screenshots to WebP and generate public/og-image.png."""

import os
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

WEB_DIR = Path(__file__).resolve().parent.parent
REPO_DIR = WEB_DIR.parent
SRC_DARK = REPO_DIR / "docs" / "screenshots"
SRC_LIGHT = REPO_DIR / "docs" / "screenshots-light"
DST_DARK = WEB_DIR / "public" / "screenshots"
DST_LIGHT = WEB_DIR / "public" / "screenshots-light"
OG_PATH = WEB_DIR / "public" / "og-image.png"


def load_font(size: int, bold: bool = False) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = (
        [
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ]
        if bold
        else [
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
    )
    for path in candidates:
        if os.path.exists(path):
            return ImageFont.truetype(path, size)
    return ImageFont.load_default()


def convert_dir(src_dir: Path, dst_dir: Path, label: str) -> int:
    if not src_dir.exists():
        print(f"No {src_dir.relative_to(REPO_DIR)} directory found; skipping {label}.")
        return 0

    dst_dir.mkdir(parents=True, exist_ok=True)
    for stale in dst_dir.glob("*.png"):
        stale.unlink()

    png_files = sorted(src_dir.glob("*.png"))
    total_src = 0
    total_dst = 0
    for src in png_files:
        dst = dst_dir / f"{src.stem}.webp"
        total_src += src.stat().st_size
        need = not dst.exists() or src.stat().st_mtime > dst.stat().st_mtime
        if need:
            with Image.open(src) as im:
                im.convert("RGB").save(dst, "WEBP", quality=84, method=4)
        total_dst += dst.stat().st_size

    if png_files:
        saved_pct = (1 - total_dst / max(1, total_src)) * 100
        print(
            f"WebP {label}: {len(png_files)} files, "
            f"{total_src // 1024} KiB PNG -> {total_dst // 1024} KiB WebP (-{saved_pct:.0f}%)"
        )
    return len(png_files)


def generate_og_image() -> None:
    hero_src = SRC_DARK / "01-fleet-overview.png"
    if not hero_src.exists():
        return

    w, h = 1200, 630
    canvas = Image.new("RGB", (w, h), (10, 10, 10))
    draw = ImageDraw.Draw(canvas)
    draw.rectangle([28, 28, w - 28, h - 28], outline=(38, 38, 38), width=1)

    font_label = load_font(22, bold=True)
    font_title = load_font(48, bold=True)
    font_sub = load_font(22, bold=False)
    font_meta = load_font(18, bold=False)

    left_x = 68
    draw.text((left_x, 96), "SigProbe", font=font_label, fill=(160, 160, 160))

    y = 148
    for line in ["Debug JTAG, SPI", "and Renesas boards", "from one Linux app."]:
        draw.text((left_x, y), line, font=font_title, fill=(245, 245, 245))
        y += 58

    y += 20
    for line in [
        "Native Rust desktop workbench and CLI for probes,",
        "firmware flashing, and AI agent (MCP) support.",
    ]:
        draw.text((left_x, y), line, font=font_sub, fill=(195, 195, 195))
        y += 32

    draw.text(
        (left_x, h - 102),
        "v0.3.0  ·  Linux x86_64  ·  MIT License",
        font=font_meta,
        fill=(145, 145, 145),
    )

    with Image.open(hero_src) as shot:
        shot_rgb = shot.convert("RGB")
        target_w = 570
        target_h = int(shot_rgb.height * (target_w / shot_rgb.width))
        resized = shot_rgb.resize((target_w, target_h), Image.Resampling.LANCZOS)

    sx, sy = 588, (h - target_h) // 2 + 24
    draw.rounded_rectangle([sx - 1, sy - 1, sx + target_w, sy + target_h], radius=10, outline=(65, 65, 65), width=2)
    mask = Image.new("L", (target_w, target_h), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, target_w - 1, target_h - 1], radius=9, fill=255)
    canvas.paste(resized, (sx, sy), mask)

    canvas.save(OG_PATH, "PNG", optimize=True)
    print(f"Generated {OG_PATH.relative_to(WEB_DIR)} ({OG_PATH.stat().st_size // 1024} KiB)")


if __name__ == "__main__":
    convert_dir(SRC_DARK, DST_DARK, "dark")
    convert_dir(SRC_LIGHT, DST_LIGHT, "light")
    generate_og_image()
    sys.exit(0)
