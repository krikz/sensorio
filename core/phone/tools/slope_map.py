"""Склон в объёме по записи приложения: спуски, скорость, крутизна и где трясло; гора - из открытых карт рельефа.

    python core/phone/tools/slope_map.py запись.csv.gz [ещё.csv.gz ...] --out склон.png

Запись должна быть с включённой «Картой спуска»: строки ``L``. Гора - плитки Terrarium (Mapzen, открытые данные AWS): это SRTM с шагом 30 м,
так что видна гора, а не бугры на трассе. Высота и крутизна под доской - со спутников самого телефона: за секунду они дышат на метр, и
перегибы склона видно. Бугры слышны телефону, тряска показана толщиной следа. Плитки кладёт в кэш.
Подъёмники и стоянки в спуски не входят: спуск - это когда высота упала хотя бы на ``DROP_M``.
Нужны numpy, Pillow и matplotlib.
"""
import argparse
import gzip
import io
import math
import urllib.request
from pathlib import Path
from typing import List, NamedTuple, Tuple

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
from matplotlib.collections import LineCollection
from matplotlib.colors import LightSource
from PIL import Image

TILES = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{zoom}/{x}/{y}.png"
ZOOM = 14
#: Земля вокруг следа, м, и шаг сетки, м.
AROUND, GRID = 180.0, 6.0
#: Точки хуже стольких метров не берём; сглаживаем по стольким секундам.
CLOSE_M, EASE_S = 25.0, 5
#: Перепад, с которого это спуск или подъёмник, м, и скорость, с которой едут, м/с.
DROP_M, MOVING = 40.0, 1.5
#: Крутизну меряем на отрезке такой длины, м. Короче нельзя: пока стоишь или сползаешь, телефон держит место, а высоту меняет, и на 60 м
#: выходит стена, которой нет; на 150 м спутники и карта показывают одно и то же место.
STEEP_M = 150.0
EARTH_M = 6_371_000.0
INK, QUIET, NIGHT = "#f2f6fb", "#93a8c0", "#0c1624"


class Ride(NamedTuple):
    """Раз в секунду: широта, долгота, высота со спутников, м (nan - нет), скорость, м/с, и тряска, g."""

    lat: np.ndarray
    lon: np.ndarray
    high: np.ndarray
    speed: np.ndarray
    shake: np.ndarray

    def part(self, begin: int, end: int) -> "Ride":
        return Ride(*(line[begin:end] for line in self))


def read(path: Path) -> Ride:
    """Запись приложения - в путь и тряску."""
    data = gzip.decompress(path.read_bytes()) if path.suffix == ".gz" else path.read_bytes()
    spots, pulls = [], []
    for line in data.decode("utf-8", "replace").splitlines():
        parts = line.split(",")
        if parts[0] == "L" and len(parts) >= 8 and float(parts[7]) <= CLOSE_M:
            high = float(parts[4]) if parts[4] else math.nan
            spots.append([float(parts[1]) / 1e6, float(parts[2]), float(parts[3]), high, float(parts[5])])
        elif parts[0] == "S" and len(parts) == 9:
            pulls.append([float(parts[1]) / 1e6, math.hypot(*map(float, parts[6:9])) / 9.80665])
    if len(spots) < 30:
        raise SystemExit(f"{path}: пути в записи нет - включи «Карту спуска»")
    spot, pull = np.array(spots), np.array(pulls)
    second = np.arange(spot[0, 0], spot[-1, 0])
    smooth = np.ones(EASE_S) / EASE_S

    def eased(column: int) -> np.ndarray:
        line = np.interp(second, spot[:, 0], spot[:, column])
        return np.convolve(np.pad(line, EASE_S // 2, mode="edge"), smooth, mode="valid")

    jerk = np.abs(np.diff(pull[:, 1], prepend=pull[0, 1]))
    bins = np.clip((pull[:, 0] - second[0]).astype(int), 0, len(second) - 1)
    shake = np.bincount(bins, jerk, len(second)) / np.maximum(np.bincount(bins, minlength=len(second)), 1)
    return Ride(eased(1), eased(2), eased(3), np.interp(second, spot[:, 0], spot[:, 4]), shake)


def descents(high: np.ndarray, speed: np.ndarray) -> List[Tuple[int, int]]:
    """Спуски: высота упала на ``DROP_M`` и больше и не поднималась на столько же; стоянки по краям срезаны."""
    turns, best, rising = [], 0, None
    for at, now in enumerate(high):
        if rising is None:
            if abs(now - high[0]) >= DROP_M:
                rising, best = now > high[0], at
                turns.append(int(np.argmin(high[: at + 1]) if rising else np.argmax(high[: at + 1])))
        elif (now > high[best]) == rising:
            best = at
        elif abs(now - high[best]) >= DROP_M:
            turns.append(best)
            rising, best = not rising, at
    turns.append(best)
    found = []
    for begin, end in zip(turns, turns[1:]):
        going = np.flatnonzero(speed[begin:end] >= MOVING)
        if high[begin] > high[end] and len(going):
            found.append((begin + int(going[0]), begin + int(going[-1]) + 1))
    return found


def tile(x: int, y: int, cache: Path) -> np.ndarray:
    """Плитка высот, м."""
    file = cache / f"{ZOOM}_{x}_{y}.png"
    if not file.exists():
        cache.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(TILES.format(zoom=ZOOM, x=x, y=y), timeout=60) as page:
            file.write_bytes(page.read())
    red, green, blue = np.moveaxis(np.asarray(Image.open(io.BytesIO(file.read_bytes())).convert("RGB"), float), 2, 0)
    return red * 256 + green + blue / 256 - 32768


def heights(lat: np.ndarray, lon: np.ndarray, cache: Path) -> np.ndarray:
    """Высота земли в этих местах, м."""
    size = 256 * 2**ZOOM
    east = (lon + 180) / 360 * size - 0.5
    south = (1 - np.arcsinh(np.tan(np.radians(lat))) / np.pi) / 2 * size - 0.5
    left, top = int(east.min()) // 256, int(south.min()) // 256
    right, bottom = int(east.max() + 1) // 256, int(south.max() + 1) // 256
    ground = np.block([[tile(x, y, cache) for x in range(left, right + 1)] for y in range(top, bottom + 1)])
    column, row = east - left * 256, south - top * 256
    i, j = np.floor(row).astype(int), np.floor(column).astype(int)
    down, across = row - i, column - j
    return (
        ground[i, j] * (1 - down) * (1 - across) + ground[i, j + 1] * (1 - down) * across
        + ground[i + 1, j] * down * (1 - across) + ground[i + 1, j + 1] * down * across
    )


class Ground:
    """Кусок земли вокруг следа: метры на восток и на север от середины."""

    def __init__(self, rides: List[Ride], cache: Path) -> None:
        lat = np.concatenate([ride.lat for ride in rides])
        lon = np.concatenate([ride.lon for ride in rides])
        self.cache = cache
        self.middle = ((lat.min() + lat.max()) / 2, (lon.min() + lon.max()) / 2)
        self.scale = math.radians(1) * EARTH_M
        east, north = self.metres(lat, lon)
        xs = np.arange(east.min() - AROUND, east.max() + AROUND, GRID)
        ys = np.arange(north.min() - AROUND, north.max() + AROUND, GRID)
        self.x, self.y = np.meshgrid(xs, ys)
        self.z = self.height(self.x, self.y)

    def metres(self, lat: np.ndarray, lon: np.ndarray) -> Tuple[np.ndarray, np.ndarray]:
        return (lon - self.middle[1]) * self.scale * math.cos(math.radians(self.middle[0])), (lat - self.middle[0]) * self.scale

    def height(self, east: np.ndarray, north: np.ndarray) -> np.ndarray:
        lat = self.middle[0] + north / self.scale
        return heights(lat, self.middle[1] + east / self.scale / math.cos(math.radians(self.middle[0])), self.cache)


class Run:
    """Один спуск: след в метрах, высота над морем, путь от начала и крутизна."""

    def __init__(self, ride: Ride, ground: Ground) -> None:
        self.ride = ride
        self.east, self.north = ground.metres(ride.lat, ride.lon)
        self.lies = ground.height(self.east, self.north)
        # Спутники меряют от эллипсоида, карта - от моря: сдвигаем на середину разницы.
        self.high = self.lies if np.isnan(ride.high).any() else ride.high + np.median(self.lies - ride.high)
        self.way = np.concatenate([[0], np.cumsum(np.hypot(np.diff(self.east), np.diff(self.north)))])

    def steepest(self) -> Tuple[float, float]:
        """Самое крутое место: метр пути и градусы на отрезке ``STEEP_M``."""
        if self.way[-1] <= STEEP_M:
            return 0.0, 0.0
        begin = np.arange(0, self.way[-1] - STEEP_M, 5.0)
        fell = np.interp(begin, self.way, self.high) - np.interp(begin + STEEP_M, self.way, self.high)
        at = int(np.argmax(fell))
        return float(begin[at] + STEEP_M / 2), math.degrees(math.atan2(fell[at], STEEP_M))


def view(runs: List[Run]) -> Tuple[float, float]:
    """Откуда смотреть: снизу вверх по склону, чуть сбоку."""
    fall = np.zeros(2)
    for run in runs:
        drop = np.maximum(-np.diff(run.lies), 0)
        fall += [float((np.diff(run.east) * drop).sum()), float((np.diff(run.north) * drop).sum())]
    return math.degrees(math.atan2(fall[1], fall[0])) + 25, 32


def comma(number: float, digits: int = 0) -> str:
    return f"{number:.{digits}f}".replace(".", ",")


def mountain(figure, ground: Ground, runs: List[Run], lifts: List[Run], fastest: float) -> None:
    """Гора, следы спусков и тонко - подъёмники."""
    scene = figure.add_axes((-0.12, 0.25, 1.24, 0.70), projection="3d", facecolor=NIGHT, computed_zorder=False)
    azimuth, tilt = view(runs)
    light = LightSource(azdeg=(90 - azimuth + 70) % 360, altdeg=32)
    shade = light.hillshade(ground.z, vert_exag=2.0, dx=GRID, dy=GRID)
    snow = np.array([0.90, 0.95, 1.0]) * (0.35 + 0.65 * shade[..., None])
    scene.plot_surface(ground.x, ground.y, ground.z, facecolors=snow, rcount=420, ccount=420, linewidth=0, antialiased=False, shade=False, zorder=1)
    for lift in lifts:
        scene.plot(lift.east, lift.north, lift.lies + 12, color="#5b6d83", linewidth=1.4, linestyle=(0, (5, 4)), zorder=5)
    colours = plt.get_cmap("turbo")
    for number, run in enumerate(runs, 1):
        rough = np.clip(run.ride.shake / (np.percentile(run.ride.shake, 95) or 1), 0.15, 1)
        for at in range(len(run.east) - 1):
            scene.plot(
                run.east[at:at + 2], run.north[at:at + 2], run.lies[at:at + 2] + 4, color=colours(min(run.ride.speed[at] / fastest, 1.0)),
                linewidth=1.5 + 4 * rough[at], solid_capstyle="round", zorder=10,
            )
        mark = min(len(run.east) - 1, int(np.searchsorted(run.way, run.way[-1] * 0.5)))
        scene.text(
            run.east[mark], run.north[mark], run.lies[mark] + 45, str(number), color=NIGHT, fontsize=17, weight="bold", zorder=20,
            ha="center", va="center", bbox={"boxstyle": "circle,pad=0.28", "facecolor": INK, "edgecolor": "none"},
        )
    scene.set_box_aspect((np.ptp(ground.x), np.ptp(ground.y), np.ptp(ground.z) * 1.4), zoom=1.35)
    scene.view_init(elev=tilt, azim=azimuth)
    scene.set_axis_off()


def profile(figure, runs: List[Run], fastest: float) -> None:
    """Профили спусков друг за другом: высота со спутников, цвет - скорость, точка - самое крутое место."""
    lower = figure.add_axes((0.09, 0.065, 0.86, 0.19), facecolor=NIGHT)
    gap = 0.04 * sum(run.way[-1] for run in runs)
    gone, ticks, names = 0.0, [], []
    for number, run in enumerate(runs, 1):
        points = np.column_stack([gone + run.way, run.high]).reshape(-1, 1, 2)
        line = LineCollection(
            np.concatenate([points[:-1], points[1:]], axis=1), cmap="turbo", norm=plt.Normalize(0, fastest), linewidths=4, capstyle="round",
        )
        line.set_array(run.ride.speed[:-1])
        lower.add_collection(line)
        at, steep = run.steepest()
        high = float(np.interp(at, run.way, run.high))
        lower.plot(gone + at, high, "o", color=INK, markersize=9, zorder=5)
        lower.annotate(f"≈{steep:.0f}°", (gone + at, high), (10, 8), textcoords="offset points", color=INK, fontsize=16, weight="bold")
        ticks.append(gone + run.way[-1] / 2)
        names.append(
            f"{number}:  {comma(run.way[-1] / 1000, 1)} км,  {len(run.way) / 60:.0f} мин,  до {run.ride.speed.max() * 3.6:.0f} км/ч"
        )
        gone += run.way[-1] + gap
    every = np.concatenate([run.high for run in runs])
    lower.set_xlim(-gap / 2, gone - gap / 2)
    lower.set_ylim(every.min() - 25, every.max() + 45)
    lower.set_xticks(ticks, names)
    lower.tick_params(colors=QUIET, labelsize=14, length=0)
    lower.set_ylabel("высота, м", color=QUIET, fontsize=14)
    for side, spine in lower.spines.items():
        spine.set_visible(side == "left")
        spine.set_color("#24384f")


def draw(rides: List[Ride], cache: Path, out: Path) -> None:
    down, up = [], []
    for ride in rides:
        high = heights(ride.lat, ride.lon, cache) if np.isnan(ride.high).any() else ride.high
        parts = descents(high, ride.speed)
        down += [ride.part(*edges) for edges in parts]
        up += [ride.part(begin, end) for (_, begin), (end, _) in zip(parts, parts[1:])]
    if not down:
        raise SystemExit(f"спусков с перепадом от {DROP_M:.0f} м в записи нет")
    ground = Ground(down + up, cache)
    runs, lifts = [Run(ride, ground) for ride in down], [Run(ride, ground) for ride in up]
    fastest = max(float(np.percentile(run.ride.speed, 99)) for run in runs) or 1.0
    figure = plt.figure(figsize=(10.8, 13.5), dpi=200, facecolor=NIGHT)
    mountain(figure, ground, runs, lifts, fastest)
    profile(figure, runs, fastest)
    figure.text(0.05, 0.958, "Твой склон", color=INK, fontsize=32, weight="bold")
    figure.text(0.05, 0.930, "Цвет — скорость: синий тихо, красный быстро. Толще — там трясло. Точка — круче всего.", color=QUIET, fontsize=14.5)
    figure.canvas.draw()
    whole = Image.fromarray(np.asarray(figure.canvas.buffer_rgba())).convert("RGB")
    plt.close(figure)
    whole.resize((whole.width // 2, whole.height // 2), Image.LANCZOS).save(out)
    for number, run in enumerate(runs, 1):
        at, steep = run.steepest()
        print(
            f"{number}: перепад {np.ptp(run.high):.0f} м, путь {run.way[-1]:.0f} м, {len(run.way)} с, до {run.ride.speed.max() * 3.6:.0f} км/ч, "
            f"круче всего {steep:.0f}° на {at:.0f} м"
        )


def main() -> None:
    ask = argparse.ArgumentParser(description="Склон в объёме по записи")
    ask.add_argument("records", nargs="+", type=Path)
    ask.add_argument("--out", type=Path, default=Path("slope.png"))
    ask.add_argument("--cache", type=Path, default=Path.home() / ".cache/sensorio-heights")
    given = ask.parse_args()
    draw([read(path) for path in given.records], given.cache, given.out)
    print(given.out)


if __name__ == "__main__":
    main()
