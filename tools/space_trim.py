"""Paints the one texture sheet of the rocket and the satellites: assets/textures/models/SpaceTrim_{c,n}.dds.

    <python 3.12 with numpy and Pillow> tools/space_trim.py [preview.png]

The sheet consists of strips that repeat along U; `LAYOUT` says where each one is. `tools/space_models.py` reads it from
here. What the channels mean is written in the C# version's `projects/blender/ASSET_CONTRACT.md`; its `pack_dds.py`
writes the files.
"""
import math
import os
import sys

SIZE = 2048
# Name -> first row and height in pixels. Rows count from the top.
STRIPS = [("hull", 512), ("foil", 256), ("solar", 256), ("bell", 256), ("ribs", 128), ("graphite", 128),
          ("radiator", 128), ("team", 128), ("check", 64), ("steel", 64), ("decal", 128)]
LAYOUT, _row = {}, 0
for _name, _high in STRIPS:
    LAYOUT[_name] = (_row, _high)
    _row += _high
assert _row == SIZE
# Pictures in the last strip: first column and width.
DECALS = {"name": (0, 512), "number": (512, 256), "hazard": (768, 256), "glass": (1024, 128), "black": (1152, 128),
          "lens": (1280, 128), "vents": (1408, 256), "label": (1664, 256), "lamp": (1920, 128)}

HERE = os.path.dirname(os.path.abspath(__file__))
FLOW = os.environ.get("FINAL_FLOW", os.path.join(HERE, "..", "..", "..", "dot_net", "final_flow"))
OUT = os.path.join(HERE, "..", "assets", "textures", "models")


def main():
    import numpy as np
    from PIL import Image, ImageDraw, ImageFont

    rnd = np.random.default_rng(11)

    def smooth(a, b, x):
        t = np.clip((x - a) / (b - a), 0, 1)
        return t * t * (3 - 2 * t)

    def noise(h, w, cells_y, cells_x):
        """Value noise that repeats in both directions, 0 to 1."""
        grid = rnd.random((cells_y, cells_x))
        y, x = np.arange(h) * cells_y / h, np.arange(w) * cells_x / w
        yi, xi = y.astype(int), x.astype(int)
        fy, fx = y - yi, x - xi
        fy, fx = (fy * fy * (3 - 2 * fy))[:, None], (fx * fx * (3 - 2 * fx))[None]
        at = lambda dy, dx: grid[np.ix_((yi + dy) % cells_y, (xi + dx) % cells_x)]
        return (at(0, 0) * (1 - fx) + at(0, 1) * fx) * (1 - fy) + (at(1, 0) * (1 - fx) + at(1, 1) * fx) * fy

    def fbm(h, w, cy, cx, octaves=4):
        total, weight, part = 0, 0, 1.0
        for o in range(octaves):
            if cy << o > h or cx << o > w:
                break
            total = total + noise(h, w, cy << o, cx << o) * part
            weight, part = weight + part, part * 0.5
        return total / weight

    C = np.zeros((SIZE, SIZE, 4), dtype=np.float32)
    N = np.zeros((SIZE, SIZE, 4), dtype=np.float32)

    def put(name, rgb, rough, metal, height, team=0.0, bump=1.0):
        """`height` in pixels; it becomes the slope."""
        y, h = LAYOUT[name]
        dx = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) * 0.5 * bump
        dy = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) * 0.5 * bump
        long = np.sqrt(dx * dx + dy * dy + 1)
        C[y:y + h, :, :3] = np.clip(rgb, 0, 1)
        C[y:y + h, :, 3] = team
        N[y:y + h, :, 0] = np.clip(rough, 0.05, 1)
        N[y:y + h, :, 1] = dy / long * 0.5 + 0.5
        N[y:y + h, :, 2] = np.clip(metal, 0, 1)
        N[y:y + h, :, 3] = -dx / long * 0.5 + 0.5

    def grid(name):
        _, h = LAYOUT[name]
        return h, *np.meshgrid(np.arange(h) + 0.5, np.arange(SIZE) + 0.5, indexing="ij")

    tone = lambda rgb, by: np.asarray(rgb, dtype=np.float32) * by[..., None]
    lerp = lambda a, b, t: a + (np.asarray(b, dtype=np.float32) - a) * t[..., None]

    # Painted tank wall. U runs along the rocket, 128 pixels to the metre; V goes once around it.
    h, y, x = grid("hull")
    rings = [0, 236, 512, 760, 1024, 1290, 1536, 1800]
    line, rivet, panel = np.zeros((h, SIZE)), np.zeros((h, SIZE)), np.zeros((h, SIZE))
    for i, a in enumerate(rings):
        b = rings[i + 1] if i + 1 < len(rings) else SIZE
        far = np.minimum(np.abs(x - a), np.abs(x - a - SIZE))
        line = np.maximum(line, 1 - smooth(0.6, 2.0, far))
        for side in (-7, 7):
            r = np.hypot((x - a - side + SIZE / 2) % SIZE - SIZE / 2, (y % 8) - 4)
            rivet = np.maximum(rivet, 1 - smooth(0.9, 2.0, r))
        inside = (x >= a) & (x < b)
        for j in range(4):
            seam = (j * h / 4 + (i % 2) * h / 8) % h
            far = np.minimum(np.abs(y - seam), h - np.abs(y - seam))
            line = np.maximum(line, (1 - smooth(0.5, 1.7, far)) * inside * 0.8)
            part = ((y - seam) % h < h / 4) & inside
            panel[part] = rnd.random()
    # Small hatches with a frame.
    for cx, cy, w2, h2 in ((150, 90, 34, 22), (640, 330, 26, 30), (1160, 200, 40, 20), (1660, 420, 30, 26), (1420, 60, 22, 18)):
        far = np.maximum(np.abs(x - cx) - w2, np.abs(y - cy) - h2)
        line = np.maximum(line, 1 - smooth(0.6, 1.8, np.abs(far)))
        panel[far < 0] = rnd.random() * 0.6
    streak = fbm(h, SIZE, 64, 6, 3) * fbm(h, SIZE, 4, 8, 3)
    dirt = smooth(0.24, 0.52, streak)
    cloud = fbm(h, SIZE, 4, 16, 5)
    rgb = tone((0.835, 0.83, 0.80), 0.93 + 0.07 * panel + 0.06 * (cloud - 0.5))
    rgb = lerp(rgb, (0.55, 0.52, 0.46), dirt * 0.34)
    rgb = lerp(rgb, (0.30, 0.30, 0.30), line * 0.62)
    rgb = lerp(rgb, (0.62, 0.62, 0.60), rivet * 0.5)
    put("hull", rgb, 0.40 + 0.16 * dirt + 0.14 * (cloud - 0.5) + 0.2 * line, 0.0, rivet * 1.1 - line * 1.6 + cloud * 0.8)

    # Gold foil, crumpled and sewn into squares.
    h, y, x = grid("foil")
    ridge = lambda a: 1 - np.abs(a * 2 - 1)
    crumple = ridge(noise(h, SIZE, 10, 80)) * 0.5 + ridge(noise(h, SIZE, 22, 176)) * 0.32 + ridge(noise(h, SIZE, 50, 400)) * 0.18
    seam = np.minimum(np.minimum(y % 128, 128 - y % 128), np.minimum(x % 128, 128 - x % 128))
    sewn = 1 - smooth(1.0, 5.0, seam)
    stitch = sewn * (((x + y) % 10) < 5)
    rgb = tone((0.86, 0.62, 0.27), 0.62 + 0.62 * crumple)
    rgb = lerp(rgb, (0.97, 0.82, 0.52), smooth(0.66, 0.9, crumple) * 0.6)
    rgb = lerp(rgb, (0.42, 0.28, 0.11), stitch * 0.55)
    put("foil", rgb, 0.24 + 0.22 * (1 - crumple), 0.92 - 0.2 * stitch, crumple * 9 - sewn * 3.5)

    # Solar cells of 64 pixels with cut corners and fine wires; each strip of four has a frame.
    h, y, x = grid("solar")
    cx, cy = np.abs(x % 64 - 32), np.abs(y % 64 - 32)
    cell = (1 - smooth(28.5, 30.0, np.maximum(cx, cy))) * (1 - smooth(52, 54, cx + cy))
    shade = rnd.random((h // 64, SIZE // 64)).repeat(64, 0).repeat(64, 1)
    wire = np.maximum(1 - smooth(0.6, 1.5, np.abs(cy - 12)), 0.45 * ((x % 8) < 1.2))
    rgb = lerp(np.zeros((h, SIZE, 3), dtype=np.float32) + np.array((0.46, 0.47, 0.46), dtype=np.float32),
               (0.055, 0.150, 0.400), cell)
    rgb = lerp(rgb, (0.120, 0.240, 0.580), cell * shade * 0.75)
    rgb = lerp(rgb, (0.44, 0.50, 0.56), wire * cell * 0.62)
    put("solar", rgb, 0.45 - 0.31 * cell + 0.05 * shade, 0.25 + 0.25 * wire * cell, cell * 1.2)

    # Bell of an engine: U around, V from its rim at the top to the throat. Cooling pipes, colours of hot steel.
    h, y, x = grid("bell")
    up = (y / h)
    pipe = np.abs(np.sin(x * math.pi / 16))
    steel = np.zeros((h, SIZE, 3), dtype=np.float32) + np.array((0.47, 0.46, 0.45), dtype=np.float32)
    rgb = lerp(steel, (0.30, 0.31, 0.44), smooth(0.25, 0.48, up) * (1 - smooth(0.48, 0.66, up)) * 0.75)
    rgb = lerp(rgb, (0.55, 0.40, 0.24), smooth(0.52, 0.72, up) * (1 - smooth(0.76, 0.96, up)) * 0.7)
    rgb = lerp(rgb, (0.13, 0.125, 0.12), (1 - smooth(0.02, 0.24, up)) * 0.72)
    hoop = np.zeros_like(up)
    for a in (0.07, 0.30, 0.52, 0.74, 0.93):
        hoop = np.maximum(hoop, 1 - smooth(3.0, 5.0, np.abs(y - a * h)))
    rgb = rgb * (0.72 + 0.36 * pipe * (1 - hoop) + 0.30 * hoop)[..., None]
    put("bell", rgb, 0.30 + 0.25 * (1 - pipe), 0.95, pipe * 2.4 * (1 - hoop) + hoop * 5)

    # Ribs along U.
    h, y, x = grid("ribs")
    wave = np.sin(y * math.tau / 16) * 0.5 + 0.5
    ring = 1 - smooth(1.5, 3.0, np.minimum(x % 256, 256 - x % 256))
    rgb = tone((0.29, 0.30, 0.315), 0.72 + 0.42 * wave + 0.12 * (fbm(h, SIZE, 4, 64, 3) - 0.5))
    rgb = lerp(rgb, (0.50, 0.51, 0.51), ring * 0.6)
    put("ribs", rgb, 0.42 + 0.15 * (1 - wave), 0.55, wave * 3.2 * (1 - ring) + ring * 3)

    # Dark composite with joints.
    h, y, x = grid("graphite")
    weave = ((np.floor(x / 4) + np.floor(y / 4)) % 2) * 0.5 + 0.25
    joint = np.maximum(1 - smooth(0.6, 1.8, np.minimum(x % 170.6667, 170.6667 - x % 170.6667)), 1 - smooth(0.6, 1.8, np.minimum(y, h - y)))
    cloud = fbm(h, SIZE, 2, 32, 5)
    rgb = tone((0.215, 0.225, 0.24), 0.80 + 0.12 * weave + 0.36 * (cloud - 0.4))
    rgb = lerp(rgb, (0.07, 0.07, 0.075), joint * 0.7)
    put("graphite", rgb, 0.52 + 0.2 * (cloud - 0.5), 0.25, weave * 0.25 - joint * 1.6 + cloud)

    # White fins that give off heat.
    h, y, x = grid("radiator")
    groove = 1 - smooth(1.0, 2.6, np.minimum(y % 16, 16 - y % 16))
    header = 1 - smooth(4.0, 6.0, np.minimum(x % 512, 512 - x % 512))
    rgb = tone((0.83, 0.84, 0.83), 0.92 + 0.10 * fbm(h, SIZE, 4, 40, 3))
    rgb = lerp(rgb, (0.36, 0.38, 0.40), groove * 0.72)
    rgb = lerp(rgb, (0.60, 0.61, 0.60), header * 0.8)
    put("radiator", rgb, 0.34 + 0.2 * groove, 0.1, -groove * 2.5 + header * 3)

    # The owner's colour: the picture only holds light and dark.
    h, y, x = grid("team")
    edge = 1 - smooth(0.8, 2.4, np.minimum(np.minimum(y, h - y), np.minimum(x % 256, 256 - x % 256)))
    worn = smooth(0.62, 0.74, fbm(h, SIZE, 8, 128, 4))
    rgb = tone((0.56, 0.56, 0.56), 0.94 + 0.12 * fbm(h, SIZE, 4, 64, 4) - 0.35 * edge)
    put("team", rgb, 0.42 + 0.25 * worn, 0.0, -edge * 1.4 - worn * 0.4, team=np.clip(1 - 0.45 * worn, 0, 1))

    # Black and white squares, by which one sees a rocket turn.
    h, y, x = grid("check")
    dark = ((np.floor(x / 64) + np.floor(y / 32)) % 2)
    rgb = lerp(np.zeros((h, SIZE, 3), dtype=np.float32) + np.array((0.84, 0.83, 0.80), dtype=np.float32), (0.075, 0.075, 0.08), dark)
    rgb = rgb * (0.93 + 0.12 * fbm(h, SIZE, 4, 64, 4))[..., None]
    put("check", rgb, np.full((h, SIZE), 0.45), 0.0, np.zeros((h, SIZE)))

    h, y, x = grid("steel")
    brushed = noise(h, SIZE, 64, 24) * 0.6 + noise(h, SIZE, 32, 64) * 0.4
    rgb = tone((0.55, 0.57, 0.58), 0.84 + 0.26 * brushed)
    put("steel", rgb, 0.30 + 0.16 * brushed, 0.88, brushed * 0.6)

    # Pictures.
    y0, h = LAYOUT["decal"]
    hull = np.array((0.835, 0.83, 0.80)) * 255
    sheet = Image.new("RGB", (SIZE, h), tuple(int(v) for v in hull))
    draw = ImageDraw.Draw(sheet)
    font = lambda size: ImageFont.truetype("C:/Windows/Fonts/ariblk.ttf", size)
    ink = (38, 40, 44)

    def text(name, words, size):
        a, w = DECALS[name]
        draw.text((a + w / 2, h / 2), words, font=font(size), fill=ink, anchor="mm")

    text("name", "ORBITAL", 92)
    text("number", "L-07", 88)
    a, w = DECALS["hazard"]
    for i in range(0, 16 - h // 32):
        draw.polygon([(a + i * 32, h), (a + i * 32 + 16, h), (a + i * 32 + 16 + h, 0), (a + i * 32 + h, 0)], fill=(48, 46, 42))
    draw.rectangle((0, 0, DECALS["hazard"][0] - 1, 0), fill=tuple(int(v) for v in hull))
    a, w = DECALS["label"]
    draw.rectangle((a + 10, 14, a + w - 10, h - 14), outline=ink, width=4)
    for i, words in enumerate(("DO NOT STEP", "VENT  LOX", "RESCUE >>")):
        draw.text((a + w / 2, 36 + i * 28), words, font=font(22), fill=ink, anchor="mm")
    px = np.asarray(sheet, dtype=np.float32) / 255
    rough, metal, height = np.full((h, SIZE), 0.45), np.zeros((h, SIZE)), np.zeros((h, SIZE))
    y, x = np.meshgrid(np.arange(h) + 0.5, np.arange(SIZE) + 0.5, indexing="ij")
    px = px.copy()
    a, w = DECALS["hazard"]
    k = (x >= a) & (x < a + w)
    px[k & (px[..., 0] > 0.6)] = (0.72, 0.56, 0.16)
    for name, inner, outer in (("glass", (0.12, 0.17, 0.24), (0.015, 0.02, 0.03)), ("lens", (0.55, 0.95, 1.0), (0.03, 0.30, 0.38))):
        a, w = DECALS[name]
        k = (x >= a) & (x < a + w)
        r = np.hypot(x - a - w / 2, y - h / 2) / (h / 2)
        glint = np.clip(1 - np.hypot(x - a - w * 0.36, y - h * 0.34) / 22, 0, 1)
        look = lerp(np.broadcast_to(np.array(inner, dtype=np.float32), (h, SIZE, 3)), outer, smooth(0.0, 0.85, r))
        look = lerp(look, (0.75, 0.85, 0.95), glint * 0.5)
        look = lerp(look, (0.45, 0.46, 0.47), smooth(0.86, 0.90, r))
        px[k], rough[k], metal[k] = look[k], np.where(r < 0.88, 0.06, 0.3)[k], np.where(r < 0.88, 0.0, 0.8)[k]
    a, w = DECALS["black"]
    k = (x >= a) & (x < a + w)
    px[k], rough[k] = (0.045, 0.043, 0.042), 0.85
    a, w = DECALS["vents"]
    k = (x >= a) & (x < a + w)
    slat = (y % 16) / 16
    px[k], rough[k], metal[k] = (np.array((0.42, 0.43, 0.44)) * (0.25 + 0.85 * slat)[..., None])[k], 0.5, 0.5
    height[k] = (slat * 6)[k]
    a, w = DECALS["lamp"]
    k = (x >= a) & (x < a + w)
    px[k], rough[k] = (1.0, 0.93, 0.78), 0.3
    put("decal", px, rough, metal, height)

    if len(sys.argv) > 1:
        Image.fromarray((np.clip(C[..., :3], 0, 1) * 255).astype(np.uint8)).save(sys.argv[1])
    sys.path.insert(0, os.path.join(FLOW, "projects", "blender"))
    import pack_dds
    for data, end, srgb in ((C, "_c", True), (N, "_n", False)):
        print("DDS", *pack_dds.pack(data, os.path.join(OUT, f"SpaceTrim{end}.dds"), srgb))


if __name__ == "__main__":
    main()
