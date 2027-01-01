"""Что увидит правый глаз в маске с дисплеем: расчёт картинки для README.

    python view.py                                    # условная маска и условный склон -> view.png
    python view.py --roof 43 --lens-at-eye 52 --photo slope.jpg

Глаз смотрит вдаль, дисплей в четырёх сантиметрах. Для каждого направления берём лучи через весь зрачок и смотрим, что они
встретили: стекло, полоску точек, рамку или край самой маски. Отсюда и размытие, и серая рамка вместо чёрной. Размеры - как
в таблице Params модели sensorio-mask.FCStd, свет - из паспорта дисплея и прикидок ниже. Нужны numpy, scipy и Pillow."""

import argparse

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.signal import fftconvolve

WIDE, HIGH = 900, 652
#: Сколько видно на картинке: вбок, вниз и вверх, градусы.
SIDE, LOW, TOP = 42, -25, 40
PUPIL_MM = 2.5
#: Дисплей: яркость белого, кд/м2, и сколько света пропускают пустая середина и полоски точек.
WHITE, CLEAR, MATRIX = 150.0, 0.65, 0.40
#: Пластинка перед стеклом пропускает столько, линза маски (S2) - столько, а стекло отражает лицо - столько.
SHIELD, LENS, GLARE = 0.9, 0.30, 0.15
#: Снег снаружи, кд/м2.
LIGHTS = (("Солнце", 12000.0), ("Пасмурно", 2200.0))
#: Цвета паспорта, xy: красный, зелёный, синий, белый.
COLORS = (0.665, 0.328), (0.294, 0.643), (0.150, 0.242), (0.300, 0.350)
TO_RGB = np.array([[3.2406, -1.5372, -0.4986], [-0.9689, 1.8758, 0.0415], [0.0557, -0.2040, 1.0570]])


def lights_of_display():
    """Зелёный и оранжевый столбики: линейный sRGB, кд/м2."""
    red, green, blue, white = (np.array([x / y, 1.0, (1 - x - y) / y]) for x, y in COLORS)
    share = np.linalg.solve(np.stack([red, green, blue], axis=1), white * WHITE)
    return TO_RGB @ (green * share[1]), TO_RGB @ (red * share[0] + 0.25 * green * share[1])


class Mask:
    """Маска вокруг правого глаза: x - к виску, y - вперёд, z - вверх, зрачок в нуле. Миллиметры."""

    def __init__(self, roof, lens_at_eye, lens_r, pupils):
        yaw = np.arcsin(pupils / 2 / lens_r)
        self.roof, self.lens_r = roof, lens_r
        self.axis = np.array([-pupils / 2, lens_at_eye - np.sqrt(lens_r**2 - pupils**2 / 4), 0.0])
        self.across = np.array([np.cos(yaw), -np.sin(yaw), 0.0])
        self.out = np.array([np.sin(yaw), np.cos(yaw), 0.0])
        self.up = np.array([0.0, 0.0, 1.0])
        side = np.tan(np.radians(SIDE))
        across = np.linspace(-side, side, WIDE)
        upward = np.linspace(np.tan(np.radians(TOP)), np.tan(np.radians(LOW)), HIGH)
        flat, tall = np.meshgrid(across, upward)
        self.rays = np.stack([flat, np.ones_like(flat), tall], axis=-1)

    def hit(self, origin, point, normal):
        """Где лучи из точки зрачка встречают плоскость."""
        reach = ((point - origin) @ normal) / (self.rays @ normal)
        return origin + self.rays * reach[..., None]

    def chord(self, gap, half=26.15):
        """На каком расстоянии от оси линзы встаёт плоская рамка, чтобы её концы не дошли до линзы на gap."""
        return np.sqrt((self.lens_r - gap) ** 2 - half**2)

    def open_sky(self, origin):
        """Ниже потолка самой маски."""
        return self.hit(origin, self.axis + self.out * self.lens_r, self.out)[..., 2] < self.roof


GREEN, ORANGE = lights_of_display()


def see_through(mask, origin):
    """«Сквозь»: рамка висит перед линзой, плёнка к носу."""
    place = mask.axis + mask.out * (mask.chord(1.0) - 1.7) + mask.up * (mask.roof - 16.65)
    spot = mask.hit(origin, place, mask.out) - place
    side, height = -(spot @ mask.across), spot[..., 2]
    passes, light = np.ones(side.shape), np.zeros(side.shape + (3,))
    passes[(side >= -20.15) & (side <= 30.65) & (np.abs(height) <= np.where(side > 26.15, 12, 16.65))] = 0
    clear = (side >= -15.7) & (side <= 14.7) & (np.abs(height) <= 12.2)
    passes[clear] = CLEAR * SHIELD
    for near, far, share, color in ((8.57, 14.5, 0.85, GREEN), (-15.5, -9.57, 0.45, ORANGE)):
        strip = (side >= near) & (side <= far) & (np.abs(height) <= 11.89)
        passes[strip] = MATRIX * SHIELD
        light[strip & (height <= -11.89 + 23.78 * share)] = color * SHIELD
    return passes, light, clear


def visor(mask, origin, tilt=np.radians(35)):
    """«Козырёк»: рамка под потолком маски, за дисплеем чёрная спинка."""
    down = mask.out * np.cos(tilt) - mask.up * np.sin(tilt)
    eyeward = -mask.out * np.sin(tilt) - mask.up * np.cos(tilt)
    corner = mask.axis + mask.out * (mask.chord(2.0) - 33.3 * np.cos(tilt)) + mask.up * mask.roof - mask.across * 20.15
    face = mask.hit(origin, corner + eyeward * 5.61, eyeward) - corner
    along, deep = face @ mask.across, face @ down
    ahead = ((corner + eyeward * 5.61 - origin) @ eyeward) / (mask.rays @ eyeward) > 0
    body = ahead & (along >= 0) & (along <= 54.3) & (deep >= 0) & (deep <= 33.3)
    window = body & (along >= 4) & (along <= 38.3) & (deep >= 4) & (deep <= 29.3)
    glass = mask.hit(origin, corner + eyeward * 2.61, eyeward) - corner
    side, deep = glass @ mask.across, glass @ down
    light = np.zeros(side.shape + (3,))
    for near, far, share, color in ((4.65, 10.58, 0.85, GREEN), (28.72, 34.65, 0.45, ORANGE)):
        strip = window & (side >= near) & (side <= far) & (deep <= 28.54) & (deep >= 28.54 - 23.78 * share)
        light[strip] = color * SHIELD
    return np.where(body, 0.0, 1.0), light, window


def seen(mask, look, scene, snow):
    """Склон через линзу и дисплей, плюс свет дисплея и отражение лица в стекле; единица - снег."""
    radii = PUPIL_MM / 2 * np.sqrt((np.arange(48) + 0.5) / 48)
    turns = np.arange(48) * np.pi * (3 - np.sqrt(5))
    white = snow * LENS
    face = GLARE * 0.4 * white * 0.5 / 0.85
    passed, shine = np.zeros((HIGH, WIDE)), np.zeros((HIGH, WIDE, 3))
    for radius, turn in zip(radii, turns):
        origin = np.array([radius * np.cos(turn), 0.0, radius * np.sin(turn)])
        passes, light, glossy = look(mask, origin)
        passed += passes * mask.open_sky(origin) / len(radii)
        shine += (light + np.where(glossy, face, 0.0)[..., None]) / len(radii)
    return scene * passed[..., None] + shine / white


def drawn_slope(seed=7):
    """Условный склон: небо, горы, ёлки, снег со следами."""
    rng = np.random.default_rng(seed)
    wide, high = WIDE * 2, HIGH * 2
    canvas = Image.new("RGB", (wide, high), (236, 239, 244))
    pen = ImageDraw.Draw(canvas)
    horizon = int(high * 0.47)
    for y in range(horizon + 90):
        share = min(y / horizon, 1)
        pen.line([(0, y), (wide, y)], fill=(int(96 + 95 * share), int(146 + 72 * share), int(205 + 38 * share)))
    ridge = [(x, horizon * (0.55 + 0.2 * np.sin(x / 260) + 0.05 * rng.normal())) for x in range(0, wide + 60, 60)]
    pen.polygon([(0, high), *ridge, (wide, high)], fill=(122, 138, 168))

    def edge(x):
        return horizon + high * (0.02 + 0.07 * np.sin(x / wide * 2.2 + 0.4))

    pen.polygon([(0, high), *((x, edge(x)) for x in range(0, wide + 10, 10)), (wide, high)], fill=(236, 239, 244))
    for x, size in sorted((rng.uniform(0, wide), rng.uniform(0.55, 1.25)) for _ in range(95)):
        foot, tall = edge(x) + rng.uniform(-6, 26), high * 0.17 * size
        for tier in range(5):
            top, half = foot - tall * (1 - tier * 0.17), tall * (0.07 + 0.055 * tier)
            base, dark = top + tall * 0.33, int(rng.uniform(28, 52))
            pen.polygon([(x, top), (x - half, base), (x + half, base)], fill=(dark, dark + 16, dark + 8))
            pen.polygon([(x, top), (x - half * 0.75, base - tall * 0.09), (x - half * 0.1, base - tall * 0.16)],
                        fill=(205, 214, 224))
    for start, bend in ((0.30, 0.16), (0.36, 0.17), (0.62, -0.22), (0.67, -0.21)):
        pen.line([(wide * (start + bend * np.sin(step * 3.1)), horizon + high * (0.10 + 0.46 * step**1.35))
                  for step in np.linspace(0, 1, 60)], fill=(198, 206, 220), width=7)
    light = (np.asarray(canvas.resize((WIDE, HIGH), Image.LANCZOS), dtype=float) / 255) ** 2.2
    grain = fftconvolve(rng.normal(size=(HIGH, WIDE)), np.ones((3, 9)) / 27, mode="same") * 0.1
    return (light * (1 + (grain * (np.arange(HIGH)[:, None] > HIGH / 2))[..., None])).clip(0, 1)


def photo(path):
    """Снимок склона, обрезанный под картинку."""
    shot = Image.open(path).convert("RGB")
    high = min(shot.height, round(shot.width * HIGH / WIDE))
    top = (shot.height - high) // 3
    shot = shot.crop((0, top, shot.width, top + high)).resize((WIDE, HIGH), Image.LANCZOS)
    return (np.asarray(shot, dtype=float) / 255) ** 2.2


def main():
    ask = argparse.ArgumentParser(description="Вид из маски с дисплеем")
    ask.add_argument("--roof", type=float, default=40, help="от зрачка до потолка маски")
    ask.add_argument("--lens-at-eye", type=float, default=50, help="от глаза до линзы")
    ask.add_argument("--lens-r", type=float, default=95, help="радиус линзы")
    ask.add_argument("--pupils", type=float, default=64, help="между зрачками")
    ask.add_argument("--photo", help="снимок склона вместо условного")
    ask.add_argument("--out", default="view.png")
    given = ask.parse_args()
    mask = Mask(given.roof, given.lens_at_eye, given.lens_r, given.pupils)
    scene = photo(given.photo) if given.photo else drawn_slope()
    scene = scene / np.percentile(scene.mean(axis=-1), 97)
    page = Image.new("RGB", (1300, 1140), (246, 246, 244))
    pen = ImageDraw.Draw(page)
    bold, plain = (ImageFont.truetype(name, size) for name, size in (("arialbd.ttf", 25), ("arial.ttf", 21)))
    rows = ("Сквозь: рамка перед линзой, чуть выше взгляда", see_through), ("Козырёк: рамка под потолком маски", visor)
    for column, (sky, snow) in enumerate(LIGHTS):
        pen.text((30 + column * 635, 20), sky, font=bold, fill=(25, 25, 25))
        for row, (title, look) in enumerate(rows):
            light = seen(mask, look, scene, snow)
            shot = Image.fromarray(((light * 0.86).clip(0, 1) ** (1 / 2.2) * 255).round().astype(np.uint8))
            page.paste(shot.resize((605, 438), Image.LANCZOS), (30 + column * 635, 60 + row * 515))
            pen.text((30, 508 + row * 515), title, font=bold, fill=(25, 25, 25))
    pen.text((30, 1098), "Расчёт для правого глаза: взгляд вдаль, линза пропускает 30 %, дисплей — 150 кд/м².",
             font=plain, fill=(95, 95, 95))
    page.save(given.out)


if __name__ == "__main__":
    main()
