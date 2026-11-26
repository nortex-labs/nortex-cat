"""Нарезка листов Gemini в кадры для котика.

python sprites/slice.py

Листы лежат в sprites/raw/<имя анимации>.(jpg|png). Для каждого листа:
убираем зелёный фон (#00FF00) с мягкими краями, делим картинку на кадры по
зелёным промежуткам, приводим кота к общему размеру и выравниваем кадры
друг относительно друга, чтобы анимация не дёргалась. Грустного кота (sad)
скрипт рисует сам из спокойного. Результат: sprites/atlas.png + atlas.json
(вшиваются в программу) и sprites/preview.png для проверки глазами.
"""
import json
import math

import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from scipy import ndimage as ndi

from pathlib import Path

ROOT = Path(__file__).resolve().parent
RAW = ROOT / "raw"
MASTER_H = 112  # высота сидящего кота в атласе, пикселей
ATLAS_W = 1024

# Во сколько раз самый высокий кадр анимации выше сидящего кота (на глаз).
POSE_HEIGHT = {
    "sleep": 0.66,
    "wake": 1.0,
    "idle": 1.0,
    "think": 1.04,
    "type": 0.98,
    "read": 1.0,
    "search": 1.0,
    "terminal": 0.97,
    "plan": 1.08,
    "wait": 1.0,
    "alert": 1.2,
    "happy": 1.25,
    "meow": 1.2,
    # котик — менеджер ПК
    "idle2": 1.0,
    "newyear": 1.04,
    "hot": 1.08,
    "wheel": 1.3,
    "eat": 1.1,
    "dizzy": 1.04,
    "shock": 1.3,
    "angry": 1.2,
    "purr": 1.0,
    "hungry": 1.0,
    "sniff": 1.0,
    "box": 1.02,
    "yawn": 1.0,
    "scoop": 1.06,
    "scratch": 1.0,
    "headphones": 1.04,
    "confused": 1.04,
    "walk": 0.9,
    "alarm": 1.0,
    "game": 1.04,
    "facepalm": 1.0,
    "call": 1.0,
    "umbrella": 1.3,
    "cold": 1.0,
    "sun": 1.0,
    "dance": 1.08,
    "party": 1.2,
}

# Шире коробки анимация не бывает: иначе котик на панели раздвинул бы подписи.
BOX_MAX = 140

# Листы, где Gemini нарисовал размытые копии над кадрами.
DEGHOST = {"newyear"}
# Листы с линией «пола» под котиками.
FLOOR = {"purr"}
# Листы, где к краям кадров прилипают кусочки соседей (хвосты).
EDGE = {"purr", "hot", "eat"}
# Значки разделов «Кошкина дома»: (файл, сетка, размер в атласе).
ICONS = ("icons", (3, 3), 64)
ICON_NAMES = ["meter", "eye", "flea", "litter", "ears", "alarm", "keys", "house", "paw"]

# Обрезка листа (доли ширины/высоты): в листе think сверху лишний бледный ряд.
CROP = {"think": (0.0, 0.27, 1.0, 1.0)}

# Мордочки для всплывающих уведомлений: (анимация, кадр, доля высоты сверху).
FACES = {
    "face_happy": ("meow", 2, 0.56),
    "face_alert": ("alert", 0, 0.52),
    "face_sad": ("sad", 0, 0.56),
}


def key_green(rgb: np.ndarray) -> np.ndarray:
    """RGB uint8 -> RGBA float32 (0..1) с прозрачным фоном и без зелёной каймы."""
    f = rgb.astype(np.float32)
    r, g, b = f[..., 0], f[..., 1], f[..., 2]
    greenness = g - np.maximum(r, b)
    # >90 — точно фон, <30 — точно кот, между — мягкий край
    alpha = np.clip((90.0 - greenness) / 60.0, 0.0, 1.0)
    g2 = np.minimum(g, np.maximum(r, b) + 10.0)  # убираем зелёный отсвет
    out = np.dstack([r, np.where(alpha < 1.0, g2, g), b, alpha * 255.0])
    return np.clip(out, 0, 255) / 255.0


# Сетка листа: (строк, столбцов).
GRID = {
    "idle": (2, 3),
    "idle2": (2, 3),
    "type": (2, 3),
    "wait": (2, 3),
    "happy": (2, 3),
    "sniff": (2, 3),
    "walk": (2, 3),
}


def cuts(profile, n):
    """n-1 разрезов: самые пустые места рядом с равномерными линиями."""
    L = len(profile)
    out = [0]
    for k in range(1, n):
        c = L * k // n
        r = L // (2 * n)
        lo, hi = c - r, c + r
        seg = profile[lo:hi]
        best = np.flatnonzero(seg == seg.min())
        out.append(lo + int(best[len(best) // 2]))
    return out + [L]


def tight(cell):
    """Обрезка ячейки по коту (игнорируем одиночные пиксели шума)."""
    a = cell[..., 3] > 0.5
    ys = np.flatnonzero(a.sum(axis=1) >= 2)
    xs = np.flatnonzero(a.sum(axis=0) >= 2)
    return cell[ys[0] : ys[-1] + 1, xs[0] : xs[-1] + 1]


def split_frames(rgba, rows, cols):
    a = rgba[..., 3] > 0.5
    frames = []
    ry = cuts(a.sum(axis=1), rows)
    for y0, y1 in zip(ry, ry[1:]):
        cx = cuts(a[y0:y1].sum(axis=0), cols)
        for x0, x1 in zip(cx, cx[1:]):
            frames.append(tight(rgba[y0:y1, x0:x1]))
    return frames


def to_image(f):
    """float RGBA (не премультиплицированный) -> PIL RGBA."""
    return Image.fromarray((np.clip(f, 0, 1) * 255 + 0.5).astype(np.uint8), "RGBA")


def resize(f, scale):
    """Уменьшение с премультипликацией, чтобы края не темнели."""
    im = to_image(f)
    size = (max(1, round(im.width * scale)), max(1, round(im.height * scale)))
    return np.array(im.convert("RGBa").resize(size, Image.LANCZOS).convert("RGBA")).astype(np.float32) / 255.0


def drop_ghosts(rgba):
    """Размытые копии без обводки: большие заливки, которые граничат с фоном."""
    a = rgba[..., 3] > 0.5
    lum = rgba[..., :3] @ np.array([0.299, 0.587, 0.114], dtype=np.float32)
    dark = a & (lum < 0.38)
    fills = a & ~dark
    lab, n = ndi.label(fills)
    if n == 0:
        return rgba
    idx = np.arange(1, n + 1)
    near_bg = ndi.binary_dilation(~a, iterations=2)
    edge = fills & ndi.binary_dilation(~fills)
    area = ndi.sum(fills, lab, idx)
    per = ndi.sum(edge, lab, idx)
    frac = ndi.sum(edge & near_bg, lab, idx) / np.maximum(per, 1)
    ghost = np.isin(lab, idx[(area > 2500) & (frac > 0.25)])
    kept = fills & ~ghost
    bad_dark = dark & ndi.binary_dilation(ghost, iterations=8) & (ndi.distance_transform_edt(~kept) > 14)
    remove = ndi.binary_dilation(ghost | bad_dark, iterations=3) & ~(kept | (dark & ~bad_dark))
    out = rgba.copy()
    out[..., 3] = np.where(remove, 0.0, rgba[..., 3])
    return out


def drop_floaters(frame):
    """Всё, что целиком висит над котиком (остатки размытых копий)."""
    a = frame[..., 3] > 0.3
    lab, n = ndi.label(ndi.binary_dilation(a, iterations=2))
    if n < 2:
        return frame
    sizes = ndi.sum(a, lab, np.arange(1, n + 1))
    main = int(np.argmax(sizes)) + 1
    top = np.flatnonzero((lab == main).any(axis=1))[0]
    out = frame.copy()
    for k in range(1, n + 1):
        if k == main:
            continue
        rows = np.flatnonzero((lab == k).any(axis=1))
        if rows[-1] < top + 4:
            out[..., 3] = np.where(lab == k, 0.0, out[..., 3])
    return tight(out)


def drop_edge_bits(frame):
    """Кусочки соседнего кадра (хвост), прилипшие к левому или правому краю."""
    a = frame[..., 3] > 0.3
    lab, n = ndi.label(a)
    if n < 2:
        return frame
    sizes = ndi.sum(a, lab, np.arange(1, n + 1))
    main = sizes.max()
    out = frame.copy()
    for k in range(1, n + 1):
        cols = np.flatnonzero((lab == k).any(axis=0))
        at_edge = cols[0] == 0 or cols[-1] == a.shape[1] - 1
        if at_edge and sizes[k - 1] < main * 0.15:
            out[..., 3] = np.where(lab == k, 0.0, out[..., 3])
    return tight(out)


def drop_floor(rgba):
    """Длинная горизонтальная линия под котиками."""
    a = rgba[..., 3] > 0.5
    # линия идёт почти через весь лист и лежит в нижней трети
    cover = a.sum(axis=1) / a.shape[1]
    rows = np.flatnonzero(cover > 0.8)
    rows = rows[rows > a.shape[0] * 2 // 3]
    if len(rows) == 0:
        return rgba
    out = rgba.copy()
    out[max(0, rows[0] - 2) : rows[-1] + 3, :, 3] = 0.0
    return out


def load_sheet(name, grid=None):
    path = next(p for p in RAW.glob(name + ".*"))
    im = Image.open(path).convert("RGB")
    if name in CROP:
        l, t, r, b = CROP[name]
        im = im.crop((round(l * im.width), round(t * im.height), round(r * im.width), round(b * im.height)))
    rgba = key_green(np.array(im))
    if name in DEGHOST:
        rgba = drop_ghosts(rgba)
    if name in FLOOR:
        rgba = drop_floor(rgba)
    frames = split_frames(rgba, *(grid or GRID.get(name, (1, 4))))
    if name in DEGHOST:
        frames = [drop_floaters(f) for f in frames]
    if name in EDGE:
        frames = [drop_edge_bits(f) for f in frames]
    return frames


# ---------------------------------------------------------------- грустный кот

def make_sad(idle_frames):
    """Грустный кот из спокойного: брови домиком, грустный рот, слеза и тучка."""
    base = to_image(idle_frames[0])
    W, H = base.size
    # Координаты лица в долях кадра (подобраны по первому кадру idle).
    eyes = [(0.19, 0.40), (0.52, 0.40)]
    eye_r = 0.08 * W
    mouth = (0.345, 0.497)
    brown = (74, 42, 26, 255)
    frames = []
    for i in range(4):
        im = base.copy()
        d = ImageDraw.Draw(im)
        lw = max(3, round(W * 0.018))
        # брови домиком: внутренние концы выше внешних
        for k, (ex, ey) in enumerate(eyes):
            cx, cy = ex * W, ey * H - eye_r * 1.4
            inner = 1 if k == 0 else -1
            p_out = (cx - inner * eye_r * 0.8, cy + eye_r * 0.3)
            p_in = (cx + inner * eye_r * 0.6, cy - eye_r * 0.3)
            d.line([p_out, p_in], fill=brown, width=lw * 2)
        # рот: закрашиваем «:3» и рисуем дугу вниз
        mx, my = mouth[0] * W, mouth[1] * H
        mw = 0.07 * W
        d.ellipse([mx - mw, my - mw * 0.4, mx + mw, my + mw * 0.55], fill=(253, 251, 249, 255))
        d.arc([mx - mw * 0.55, my - mw * 0.05, mx + mw * 0.55, my + mw * 0.8], 200, 340, fill=brown, width=lw)
        # слеза медленно стекает из правого глаза
        tx = eyes[1][0] * W + eye_r * 0.6
        ty = eyes[1][1] * H + eye_r * (1.35 + 0.45 * i)
        tr = W * 0.032
        tear = [(tx, ty - tr * 1.9)] + [
            (tx + tr * math.cos(a), ty + tr * math.sin(a)) for a in np.linspace(-0.25, math.pi + 0.25, 12)
        ]
        d.polygon(tear, fill=(110, 185, 245, 255), outline=(60, 120, 200, 255))
        frames.append(np.array(im).astype(np.float32) / 255.0)
    # тучка с каплями над головой: отдельный слой сверху
    out = []
    for i, f in enumerate(frames):
        pad = round(H * 0.32)
        canvas = Image.new("RGBA", (W, H + pad), (0, 0, 0, 0))
        canvas.alpha_composite(to_image(f), (0, pad))
        d = ImageDraw.Draw(canvas)
        cx, cy, s = W * 0.38, pad * 0.42, W * 0.11
        cloud = (150, 160, 178, 255)
        edge = (95, 104, 122, 255)
        for (dx, dy, r) in [(-1.1, 0.25, 0.7), (-0.35, -0.2, 0.95), (0.55, 0.05, 0.8), (1.25, 0.3, 0.6)]:
            d.ellipse([cx + dx * s - r * s - 3, cy + dy * s - r * s - 3, cx + dx * s + r * s + 3, cy + dy * s + r * s + 3], fill=edge)
        for (dx, dy, r) in [(-1.1, 0.25, 0.7), (-0.35, -0.2, 0.95), (0.55, 0.05, 0.8), (1.25, 0.3, 0.6)]:
            d.ellipse([cx + dx * s - r * s, cy + dy * s - r * s, cx + dx * s + r * s, cy + dy * s + r * s], fill=cloud)
        for k, dx in enumerate([-0.9, 0.1, 1.0]):
            ph = ((i + k * 2) % 4) / 4.0
            x = cx + dx * s
            y = cy + s * (0.9 + ph * 1.3)
            d.line([(x, y), (x - s * 0.08, y + s * 0.35)], fill=(110, 185, 245, 255), width=max(3, round(W * 0.016)))
        out.append(np.array(canvas).astype(np.float32) / 255.0)
    return out


# ---------------------------------------------------------------- выравнивание

def align(frames):
    """Сдвиг каждого кадра по x относительно первого (низы совпадают)."""
    ref = frames[0][..., 3]
    offs = [0]
    for f in frames[1:]:
        a = f[..., 3]
        h = min(ref.shape[0], a.shape[0])
        r, m = ref[-h:], a[-h:]
        best, best_dx = -1.0, 0
        lim = max(ref.shape[1], m.shape[1]) // 3
        for dx in range(-lim, lim + 1):
            # кадр m стоит левым краем в точке dx системы координат ref
            x0, x1 = max(0, dx), min(r.shape[1], dx + m.shape[1])
            if x1 <= x0:
                continue
            score = np.minimum(r[:, x0:x1], m[:, x0 - dx : x1 - dx]).sum()
            if score > best:
                best, best_dx = score, dx
        offs.append(best_dx)
    return offs


def main():
    names = sorted(p.stem for p in RAW.glob("*.*") if p.stem in POSE_HEIGHT)
    src = {n: load_sheet(n) for n in names}
    src["sad"] = make_sad(src["idle"])
    POSE_HEIGHT["sad"] = POSE_HEIGHT["idle"] * src["sad"][0].shape[0] / src["idle"][0].shape[0]

    anims = {}
    for n, frames in src.items():
        scale = MASTER_H * POSE_HEIGHT[n] / max(f.shape[0] for f in frames)
        for _ in range(3):
            small = [resize(f, scale) for f in frames]
            offs = align(small)
            left = min(offs)
            right = max(o + f.shape[1] for o, f in zip(offs, small))
            if right - left <= BOX_MAX:
                break
            scale *= BOX_MAX / (right - left) * 0.99  # широкую позу уменьшаем
        anims[n] = {"frames": small, "offs": [o - left for o in offs], "width": right - left}
        print(f"{n}: {len(frames)} кадров, ширина {right - left}")

    box_w = max(a["width"] for a in anims.values())

    # Раскладка атласа
    items = []
    for n in sorted(anims):
        a = anims[n]
        shift = (box_w - a["width"]) // 2
        for f, o in zip(a["frames"], a["offs"]):
            items.append((n, f, o + shift, -f.shape[0]))
    for face, (n, idx, frac) in FACES.items():
        f = anims[n]["frames"][idx]
        items.append((face, f[: round(f.shape[0] * frac)], 0, 0))
    # значки: каждый вписан в квадрат ICONS[2]
    name, grid, size = ICONS
    if any(RAW.glob(name + ".*")):
        for k, f in zip(ICON_NAMES, load_sheet(name, grid)):
            icon = resize(f, size / max(f.shape[:2]))
            items.append(("icon_" + k, icon, 0, 0))

    x = y = row_h = 0
    placed = []
    for n, f, ox, oy in items:
        h, w = f.shape[:2]
        if x + w > ATLAS_W:
            x, y, row_h = 0, y + row_h + 1, 0
        placed.append((n, f, x, y, ox, oy))
        x += w + 1
        row_h = max(row_h, h)
    atlas = Image.new("RGBA", (ATLAS_W, y + row_h), (0, 0, 0, 0))
    meta = {}
    for n, f, px, py, ox, oy in placed:
        atlas.paste(to_image(f), (px, py))
        meta.setdefault(n, []).append([px, py, f.shape[1], f.shape[0], ox, oy])
    atlas.save(ROOT / "atlas.png", optimize=True)
    (ROOT / "atlas.json").write_text(
        json.dumps({"master_h": MASTER_H, "box_w": box_w, "anims": meta}, separators=(",", ":")),
        encoding="utf-8",
    )
    print(f"атлас {atlas.width}x{atlas.height}, коробка {box_w}x{MASTER_H}")
    preview(anims, box_w)


def preview(anims, box_w):
    """Все кадры на тёмном и светлом фоне, по коробкам, как в программе."""
    rows = sorted(anims)
    cols = max(len(anims[n]["frames"]) for n in rows)
    top = round(MASTER_H * 1.4)
    cell_w, cell_h = box_w + 12, top + 12
    out = Image.new("RGBA", (cell_w * cols * 2 + 20, cell_h * len(rows)), (32, 32, 32, 255))
    for j, bg in enumerate([(32, 32, 32, 255), (238, 238, 238, 255)]):
        for r, n in enumerate(rows):
            a = anims[n]
            shift = (box_w - a["width"]) // 2
            for c, (f, o) in enumerate(zip(a["frames"], a["offs"])):
                x0 = j * (cell_w * cols + 20) + c * cell_w + 6
                y0 = r * cell_h + 6
                cell = Image.new("RGBA", (box_w, top), bg)
                cell.alpha_composite(to_image(f), (o + shift, top - f.shape[0]))
                out.paste(cell, (x0, y0))
    out.save(ROOT / "preview.png")


if __name__ == "__main__":
    main()
