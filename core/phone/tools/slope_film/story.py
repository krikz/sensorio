"""Раскадровка облёта: что показать, с какой скоростью, откуда смотреть."""
import json
import math
from pathlib import Path
from typing import Dict, List, Tuple

import numpy as np
from scipy.interpolate import RegularGridInterpolator
from scipy.ndimage import gaussian_filter, gaussian_filter1d, zoom

FPS = 30
#: Такт, с: 120 ударов в минуту. Все куски ролика - целое число тактов, чтобы склейки падали на удар.
BAR = 2.0
INTRO, LIFT, OUTRO = 4.0, 4.0, 8.0
#: Сколько длится спуск в ролике, и дольше чего всему ролику не быть, с.
SHORT, LONG, WHOLE = 10.0, 26.0, 100.0
#: Во сколько раз быстрее жизни идёт ролик, где он замедляется и как проматывает стоянки.
USUAL, SLOW, STILL = 22.0, 8.0, 260.0
#: Солнце: настолько сбоку от склона и на такой высоте, градусов, - чтобы рельеф было видно.
SUN_ASIDE, SUN_HEIGHT = 58.0, 17.0


def smoothstep(value):
    value = np.clip(value, 0, 1)
    return value * value * (3 - 2 * value)


class Land:
    """Земля: высота в любой точке."""

    def __init__(self, ground) -> None:
        self.x, self.y, self.z = ground.x[0], ground.y[:, 0], ground.z
        self.at = RegularGridInterpolator((self.y, self.x), self.z, bounds_error=False, fill_value=None)
        self.middle = np.array([self.x.mean(), self.y.mean()])
        self.wide = math.hypot(np.ptp(self.x), np.ptp(self.y))

    def height(self, east, north):
        return self.at(np.column_stack([np.ravel(north), np.ravel(east)])).reshape(np.shape(east))


def plan(runs: List[Dict]) -> List[Dict]:
    """Сколько длится каждый спуск и где замедлиться: у самого быстрого - вокруг его быстрейшего места."""
    plans = []
    fastest = max(range(len(runs)), key=lambda number: float(runs[number]["speed"].max()))
    for number, run in enumerate(runs):
        going = float((run["speed"] > 0.9).sum())
        slow = []
        if number == fastest:
            top = float(np.argmax(run["speed"]))
            slow.append((top - 14.0, top + 16.0, SLOW))
            going += 30.0 * (USUAL / SLOW - 1)
        plans.append({"lasts": going / USUAL, "slow": slow})
    extra = INTRO + OUTRO + LIFT * (len(runs) - 1)
    squeeze = min(1.0, (WHOLE - extra) / sum(min(LONG, max(SHORT, item["lasts"])) for item in plans))
    for item in plans:
        item["lasts"] = max(3 * BAR, round(min(LONG, max(SHORT, item["lasts"])) * squeeze / BAR) * BAR)
    return plans


def timeline(run: Dict, item: Dict) -> Tuple[np.ndarray, np.ndarray]:
    """Секунда записи для каждого кадра спуска и во сколько раз быстрее жизни он идёт."""
    length = len(run["speed"]) - 1.0
    grid = np.arange(0, length, 0.25)
    speed = np.interp(grid, np.arange(len(run["speed"])), run["speed"])
    still = gaussian_filter1d((speed < 0.9).astype(float), 6) > 0.6
    low, high = 1.0, 400.0
    for _ in range(50):
        base = math.sqrt(low * high)
        pace = np.where(still, max(STILL, base), base)
        for start, end, slow in item["slow"]:
            pace = np.where((grid >= start) & (grid <= end), min(slow, base), pace)
        pace = np.exp(gaussian_filter1d(np.log(pace), 14))
        lasts = float(np.sum(0.25 / pace))
        low, high = (base, high) if lasts > item["lasts"] else (low, base)
    clock = np.concatenate([[0], np.cumsum(0.25 / pace)])
    frames = np.arange(int(round(item["lasts"] * FPS))) / FPS
    ride = np.interp(frames, clock, np.concatenate([grid, [grid[-1] + 0.25]]))
    return ride, np.interp(ride, grid, pace)


def chase(land: Land, east, north, up, pace, number: int) -> Tuple[np.ndarray, np.ndarray]:
    """Камера за спиной: 235 м сзади и 125 выше, на замедлении ближе; ниже 30 м над снегом не спускается."""
    count = len(east)
    smooth_e, smooth_n, smooth_u = (gaussian_filter1d(line, 16) for line in (east, north, up))
    far_e, far_n = gaussian_filter1d(east, 34), gaussian_filter1d(north, 34)
    along_n, along_e = np.gradient(far_n), np.gradient(far_e)
    weight = np.hypot(along_n, along_e) + 1e-3
    heading = gaussian_filter1d(np.unwrap(np.arctan2(along_n, along_e)) * weight, 26) / gaussian_filter1d(weight, 26)
    near = gaussian_filter1d(smoothstep((20 - pace) / 11), 14)
    behind, above, ahead = 235 - 95 * near, 125 - 62 * near, 70 - 30 * near
    turn = heading + np.radians(16) * np.sin(np.arange(count) / FPS * 0.42 + number)
    place = np.column_stack([smooth_e - np.cos(turn) * behind, smooth_n - np.sin(turn) * behind, smooth_u + above])
    place[:, 2] = gaussian_filter1d(np.maximum(place[:, 2], land.height(place[:, 0], place[:, 1]) + 45 - 15 * near), 8)
    return place, np.column_stack([smooth_e + np.cos(heading) * ahead, smooth_n + np.sin(heading) * ahead, smooth_u - 4])


def sweep(from_camera, from_target, to_camera, to_target, ease):
    """Перелёт по дуге вокруг того, на что смотрим: напрямик камера проскочила бы над головой и мотнулась на 180 градусов."""
    aim = from_target * (1 - ease) + to_target * ease
    near, far = from_camera - from_target, np.broadcast_to(to_camera, aim.shape) - to_target
    share = ease[:, 0]
    begin, end = np.arctan2(near[1], near[0]), np.unwrap(np.arctan2(far[:, 1], far[:, 0]))
    turn = np.unwrap((end - begin + np.pi) % (2 * np.pi) - np.pi)
    angle = begin + turn * share
    wide = np.exp(np.log(np.hypot(*near[:2])) * (1 - share) + np.log(np.hypot(far[:, 0], far[:, 1])) * share)
    high = near[2] * (1 - share) + far[:, 2] * share
    return aim + np.column_stack([np.cos(angle) * wide, np.sin(angle) * wide, high]), aim


def downhill(runs: List[Dict], land: Land) -> float:
    """Куда падает склон, радианы от востока: оттуда гору и видно целиком."""
    fall = np.zeros(2)
    for run in runs:
        drop = np.maximum(-np.diff(land.height(run["east"], run["north"])), 0)
        fall += [float((np.diff(run["east"]) * drop).sum()), float((np.diff(run["north"]) * drop).sum())]
    return math.atan2(fall[1], fall[0])


def sunlight(land: Land, sun: np.ndarray, azimuth: float):
    """Земля мельче, нормали, тени от самой горы и впадины."""
    fine = zoom(land.z, 2, order=3, grid_mode=False)
    x, y = np.linspace(land.x[0], land.x[-1], fine.shape[1]), np.linspace(land.y[0], land.y[-1], fine.shape[0])
    at = RegularGridInterpolator((y, x), fine, bounds_error=False, fill_value=-1e4)
    rows, columns = np.mgrid[0:fine.shape[0], 0:fine.shape[1]]
    shade = np.full(fine.shape, -np.inf)
    for away in np.concatenate([np.arange(9, 90, 9), np.arange(90, 900, 24)]):
        points = np.stack([y[rows] + math.cos(azimuth) * away, x[columns] + math.sin(azimuth) * away], axis=-1)
        shade = np.maximum(shade, (at(points) - fine) / away)
    light = gaussian_filter(1 - smoothstep((np.degrees(np.arctan(shade)) - SUN_HEIGHT + 2.5) / 5.0), 1.2)
    hollow = np.clip((gaussian_filter(fine, 14) - fine) / 9, -1, 1)
    slope_y, slope_x = np.gradient(fine, y[1] - y[0], x[1] - x[0])
    normal = np.stack([-slope_x, -slope_y, np.ones_like(fine)], axis=-1)
    normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
    return fine, x, y, normal, light, hollow


def numbers(line, digits: int = 2) -> List[float]:
    return [round(float(value), digits) for value in line]


def write(work: Path, runs: List[Dict], lifts: List, ground, title: str, late: float) -> Dict:
    """Всё для съёмки и звука - в ``work/web`` и ``work/notes.json``."""
    land = Land(ground)
    plans = plan(runs)
    between = {number: run for number, run in lifts}
    shown, notes, chased, clock = [], [], [], INTRO
    for number, (run, item) in enumerate(zip(runs, plans)):
        ride, pace = timeline(run, item)
        fine = np.arange(0, len(run["speed"]) - 1 + 0.01, 0.25)
        second = np.arange(len(run["speed"]))
        east, north = (gaussian_filter1d(np.interp(fine, second, gaussian_filter1d(run[key], 1.0)), 3) for key in ("east", "north"))
        up, speed = land.height(east, north), np.interp(fine, second, run["speed"])
        passed = np.concatenate([[0], np.cumsum(np.hypot(np.diff(east), np.diff(north)))])
        turns = []
        for turn in run["arcs"]:
            spot = float(np.clip(turn["middle"] + late, 0, fine[-1]))
            turns.append({"ride": round(turn["middle"], 2), "video": round(float(np.interp(turn["middle"], ride, clock + np.arange(len(ride)) / FPS)), 3),
                          "heels": turn["heels"], "left": turn["left"], "hard": turn["hard"], "lasts": round(turn["lasts"], 2),
                          "speed": round(float(np.interp(turn["middle"], fine, speed)) * 3.6, 1),
                          **{key: round(float(np.interp(spot, fine, line)), 2) for key, line in (("east", east), ("north", north), ("up", up))}})
        notes += turns
        shown.append({"begin": clock, "lasts": item["lasts"], "ride": numbers(ride, 3), "pace": numbers(pace, 1), "time": numbers(fine), "east": numbers(east),
                      "north": numbers(north), "up": numbers(up), "speed": numbers(speed * 3.6, 1), "passed": numbers(passed, 1), "arcs": turns,
                      "top": round(float(speed.max()) * 3.6), "top_ride": round(float(fine[np.argmax(speed)]), 1), "slowed": bool(item["slow"])})
        chased.append(chase(land, *(np.interp(ride, fine, line) for line in (east, north, up)), pace, number + 1))
        clock += item["lasts"] + (LIFT if number + 1 < len(runs) else 0)
    total = clock + OUTRO
    frames = int(round(total * FPS))

    front = downhill(runs, land)
    level = float(np.median(land.z))
    centre = np.array([*land.middle, level])

    def around(progress, start: float, end: float, far: float, high: float):
        angle = front + np.radians(start + (end - start) * progress)
        return np.column_stack([centre[0] + np.cos(angle) * far * land.wide, centre[1] + np.sin(angle) * far * land.wide, np.full(len(progress), level + high * land.wide)])

    camera, target = np.zeros((frames, 3)), np.zeros((frames, 3))
    for run, (place, look) in zip(shown, chased):
        begin = int(round(run["begin"] * FPS))
        camera[begin:begin + len(place)], target[begin:begin + len(place)] = place, look
    begins = [int(round(run["begin"] * FPS)) for run in shown]
    ends = [begin + len(place) for begin, (place, _) in zip(begins, chased)]
    # вступление: вся гора и наезд на начало первого спуска; дальше - склейка на ударе
    progress = np.arange(begins[0]) / begins[0]
    ease = (smoothstep(progress / 1.25) ** 2.2)[:, None]
    first = np.array([shown[0]["east"][0], shown[0]["north"][0], shown[0]["up"][0]])
    close = first + np.array([math.cos(front) * 0.14 * land.wide, math.sin(front) * 0.14 * land.wide, 0.09 * land.wide])
    camera[:begins[0]] = around(progress, -24, -2, 0.89, 0.45) * (1 - 0.62 * ease) + close * 0.62 * ease
    target[:begins[0]] = centre * (1 - ease) + first * ease
    # подъём: отлететь, чтобы стало видно всю гору
    for end, begin in zip(ends, begins[1:]):
        progress = (np.arange(begin - end) + 1) / (begin - end + 1)
        ease = smoothstep(progress / 0.72)[:, None]
        camera[end:begin], target[end:begin] = sweep(camera[end - 1], target[end - 1], around(progress, 10, 2, 0.58, 0.27), centre + [0, 0, 0.01 * land.wide], ease)
    # развязка: гора со всеми следами
    progress = (np.arange(frames - ends[-1]) + 1) / (frames - ends[-1])
    ease = smoothstep(progress / 0.42)[:, None]
    camera[ends[-1]:], target[ends[-1]:] = sweep(camera[ends[-1] - 1], target[ends[-1] - 1], around(progress, -34, -2, 0.84, 0.47), centre - [0, 0, 0.015 * land.wide], ease)
    for low, high in zip([0] + begins, begins + [frames]):        # сглаживаем между склейками, а не через них
        camera[low:high] = gaussian_filter1d(camera[low:high], 5, axis=0, mode="nearest")
        target[low:high] = gaussian_filter1d(target[low:high], 5, axis=0, mode="nearest")
    camera[:, 2] = np.maximum(camera[:, 2], land.height(np.clip(camera[:, 0], land.x[0], land.x[-1]), np.clip(camera[:, 1], land.y[0], land.y[-1])) + 28)

    azimuth = math.pi / 2 - front + math.radians(SUN_ASIDE)
    lift = math.radians(SUN_HEIGHT)
    sun = np.array([math.sin(azimuth) * math.cos(lift), math.cos(azimuth) * math.cos(lift), math.sin(lift)])
    fine, x, y, normal, light, hollow = sunlight(land, sun, azimuth)
    packed = np.concatenate([part.astype("<f4").ravel() for part in (fine, normal, light, hollow)])
    (work / "web" / "ground.bin").write_bytes(packed.tobytes())
    rises = []
    for number, run in enumerate(shown[:-1]):
        way = between.get(number + 1)
        line = {"east": numbers(gaussian_filter1d(way.east, 3)[::4]), "north": numbers(gaussian_filter1d(way.north, 3)[::4])} if way is not None else None
        rises.append({"begin": run["begin"] + run["lasts"], "lasts": LIFT, "line": line})
    way_km = sum(run["passed"][-1] for run in shown) / 1000
    words = {"title": title, "runs": len(runs), "way": f"{way_km:.1f}".replace(".", ","), "down": int(round(sum(run["down"] for run in runs), -1)),
             "arcs": len(notes), "top": max(run["top"] for run in shown)}
    told = {"fps": FPS, "frames": frames, "total": total, "intro": INTRO, "outro": clock, "sun": numbers(sun, 5), "runs": shown, "lifts": rises, "words": words,
            "ground": {"wide": fine.shape[1], "high": fine.shape[0], "west": float(x[0]), "east": float(x[-1]), "south": float(y[0]), "north": float(y[-1])},
            "far": round(0.95 * land.wide), "camera": [numbers(row) for row in camera], "target": [numbers(row) for row in target]}
    (work / "web" / "story.json").write_text(json.dumps(told, ensure_ascii=False), encoding="utf-8")
    heard = {"total": total, "outro": clock, "notes": notes, "runs": [
        {"begin": run["begin"], "lasts": run["lasts"], "ride": run["ride"], "pace": run["pace"], "slowed": run["slowed"],
         "speed": numbers(np.interp(run["ride"], run["time"], run["speed"]), 1)} for run in shown]}
    (work / "notes.json").write_text(json.dumps(heard, ensure_ascii=False), encoding="utf-8")
    return {"frames": frames, "total": total, "arcs": len(notes)}
