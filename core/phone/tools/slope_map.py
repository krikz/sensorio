"""Склон в объёме по записи приложения: след, скорость и где трясло; высоты - из открытых карт рельефа.

    python core/phone/tools/slope_map.py запись.csv.gz [ещё.csv.gz ...] --out склон.png

Запись должна быть с включённой «Картой спуска»: строки ``L``. Высоты - плитки Terrarium (Mapzen, открытые данные AWS): в горах это SRTM с
шагом 30 м, так что видна гора, а не бугры на трассе; бугры слышны телефону, и тряска показана толщиной следа. Плитки кладёт в кэш.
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
AROUND, GRID = 180.0, 8.0
#: Точки хуже стольких метров не берём; сглаживаем по стольким секундам.
CLOSE_M, EASE_S = 25.0, 5
EARTH_M = 6_371_000.0


class Ride(NamedTuple):
    """Раз в секунду: время, широта, долгота, скорость, м/с, и тряска, g."""

    second: np.ndarray
    lat: np.ndarray
    lon: np.ndarray
    speed: np.ndarray
    shake: np.ndarray


def read(path: Path) -> Ride:
    """Запись приложения - в путь и тряску."""
    data = gzip.decompress(path.read_bytes()) if path.suffix == ".gz" else path.read_bytes()
    spots, pulls = [], []
    for line in data.decode("utf-8", "replace").splitlines():
        parts = line.split(",")
        if parts[0] == "L" and len(parts) >= 7 and float(parts[7]) <= CLOSE_M:
            spots.append([float(parts[1]) / 1e6, float(parts[2]), float(parts[3]), float(parts[5])])
        elif parts[0] == "S" and len(parts) == 9:
            pulls.append([float(parts[1]) / 1e6, math.hypot(*map(float, parts[6:9])) / 9.80665])
    if len(spots) < 30:
        raise SystemExit(f"{path}: пути в записи нет - включи «Карту спуска»")
    spot, pull = np.array(spots), np.array(pulls)
    second = np.arange(spot[0, 0], spot[-1, 0])
    smooth = np.ones(EASE_S) / EASE_S

    def eased(column: int) -> np.ndarray:
        line = np.interp(second, spot[:, 0], spot[:, column])
        padded = np.pad(line, EASE_S // 2, mode="edge")
        return np.convolve(padded, smooth, mode="valid")

    jerk = np.abs(np.diff(pull[:, 1], prepend=pull[0, 1]))
    bins = np.clip((pull[:, 0] - second[0]).astype(int), 0, len(second) - 1)
    shake = np.bincount(bins, jerk, len(second)) / np.maximum(np.bincount(bins, minlength=len(second)), 1)
    return Ride(second, eased(1), eased(2), eased(3), shake)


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


def view(ground: Ground, rides: List[Ride]) -> Tuple[float, float]:
    """Откуда смотреть: снизу вверх по склону, чуть сбоку."""
    fall = np.zeros(2)
    for ride in rides:
        east, north = ground.metres(ride.lat, ride.lon)
        high = ground.height(east, north)
        drop = np.maximum(-np.diff(high), 0)
        fall += [float((np.diff(east) * drop).sum()), float((np.diff(north) * drop).sum())]
    return math.degrees(math.atan2(fall[1], fall[0])) + 25, 32


def draw(rides: List[Ride], cache: Path, out: Path) -> None:
    ground = Ground(rides, cache)
    figure = plt.figure(figsize=(10.8, 13.5), dpi=100, facecolor="#0c1624")
    scene = figure.add_axes((-0.12, 0.24, 1.24, 0.78), projection="3d", facecolor="#0c1624")
    azimuth, tilt = view(ground, rides)
    light = LightSource(azdeg=(90 - azimuth + 70) % 360, altdeg=32)
    stretch = 1.4
    shade = light.hillshade(ground.z, vert_exag=2.0, dx=GRID, dy=GRID)
    snow = np.array([0.90, 0.95, 1.0]) * (0.35 + 0.65 * shade[..., None])
    scene.plot_surface(ground.x, ground.y, ground.z, facecolors=snow, rcount=260, ccount=260, linewidth=0, antialiased=False, shade=False)
    colours = plt.get_cmap("turbo")
    fastest = max(float(np.percentile(ride.speed, 99)) for ride in rides) or 1.0
    lower = figure.add_axes((0.09, 0.07, 0.84, 0.17), facecolor="#0c1624")
    gone, lowest = 0.0, float(ground.z.min())
    for ride in rides:
        east, north = ground.metres(ride.lat, ride.lon)
        high = ground.height(east, north)
        rough = np.clip(ride.shake / (np.percentile(ride.shake, 95) or 1), 0.15, 1)
        for at in range(len(east) - 1):
            scene.plot(
                east[at:at + 2], north[at:at + 2], high[at:at + 2] + 4, color=colours(min(ride.speed[at] / fastest, 1)),
                linewidth=1.5 + 4 * rough[at], solid_capstyle="round", zorder=10,
            )
        way = gone + np.concatenate([[0], np.cumsum(np.hypot(np.diff(east), np.diff(north)))])
        gone = way[-1]
        points = np.column_stack([way, high]).reshape(-1, 1, 2)
        line = LineCollection(np.concatenate([points[:-1], points[1:]], axis=1), cmap=colours, norm=plt.Normalize(0, fastest), linewidths=4)
        line.set_array(ride.speed[:-1])
        lower.add_collection(line)
        lowest = min(lowest, float(high.min()))
    scene.set_box_aspect((np.ptp(ground.x), np.ptp(ground.y), np.ptp(ground.z) * stretch), zoom=1.35)
    scene.view_init(elev=tilt, azim=azimuth)
    scene.set_axis_off()
    every = np.concatenate([ground.height(*ground.metres(ride.lat, ride.lon)) for ride in rides])
    lower.set_xlim(0, max(gone, 1))
    lower.set_ylim(every.min() - 8, every.max() + 8)
    lower.tick_params(colors="#93a8c0", labelsize=13)
    lower.set_xlabel("проехал, м", color="#93a8c0", fontsize=14)
    lower.set_ylabel("высота, м", color="#93a8c0", fontsize=14)
    for spine in lower.spines.values():
        spine.set_color("#24384f")
    figure.text(0.05, 0.965, "Твой склон", color="#f2f6fb", fontsize=30, weight="bold")
    figure.text(
        0.05, 0.935, f"перепад {np.ptp(every):.0f} м, быстрее всего {fastest * 3.6:.0f} км/ч; цвет - скорость, толще - там трясло",
        color="#93a8c0", fontsize=15,
    )
    figure.savefig(out, facecolor=figure.get_facecolor())
    plt.close(figure)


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
