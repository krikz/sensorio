"""Сверка ``turn_kinds.py`` там, где правда известна.

    python core/phone/tools/turn_kinds_check.py

1. Два настоящих спуска на доске, где углы тела измерены (``sim/tests/data``): по ним считаем, что почувствовал бы телефон на переднем бедре, и
   сравниваем, насколько согнуто колено на смене канта, с измеренным.
2. Придуманный ездок на склоне: доску он ставит круче пути в известное число раз, ноги на смене канта выпрямляет или сгибает, а таз водит
   восьмёркой или наоборот.
"""
import sys
from pathlib import Path
from typing import List, Optional, Tuple

import numpy as np
from scipy.interpolate import CubicSpline
from scipy.ndimage import gaussian_filter1d

from turn_kinds import RATE, G, Ride, bend, eight, feel, path

DATA = Path(__file__).resolve().parents[2] / "sim" / "tests" / "data"
#: Считаем мельче, чем меряет телефон, а кости у всех одинаковые, м: голень, и бедро до телефона.
FINE, SHIN_M, POCKET_M = 1000, 0.45, 0.25
#: До спуска и после него стоит столько секунд, снег трясёт телефон на столько, м/с².
CALM_S, SNOW = 12.0, 1.0


def phone(course: np.ndarray, shin: np.ndarray, thigh: np.ndarray, velocity: np.ndarray, steep: float = 0.0, tip: Optional[np.ndarray] = None) -> np.ndarray:
    """Отсчёты телефона на бедре: секунда, гироскоп, акселерометр. Углы — рад, от перпендикуляра к снегу, к носкам — плюс; ``course`` — куда
    смотрят носки, ``velocity`` — куда и как быстро едет доска, по осям склона; ``tip`` — насколько нога подаётся к носу доски."""
    step, tip = 1 / FINE, np.zeros_like(course) if tip is None else tip
    toes = np.stack([np.cos(course), np.sin(course), np.zeros_like(course)], axis=1)
    nose = np.stack([-np.sin(course), np.cos(course), np.zeros_like(course)], axis=1)
    above = np.array([0.0, 0.0, 1.0])
    high = SHIN_M * np.cos(shin) + POCKET_M * np.cos(thigh)
    place = (SHIN_M * np.sin(shin) + POCKET_M * np.sin(thigh))[:, None] * toes + (high * np.cos(tip))[:, None] * above + (high * np.sin(tip))[:, None] * nose
    pull = np.gradient(velocity, step, axis=0) + np.gradient(np.gradient(place, step, axis=0), step, axis=0)
    pull = pull + G * np.array([np.sin(steep), 0.0, np.cos(steep)])  # склон уходит вниз по первой оси
    bone = np.sin(thigh)[:, None] * toes + np.cos(thigh)[:, None] * above
    along, left = np.cos(tip)[:, None] * bone + np.sin(tip)[:, None] * nose, np.cos(tip)[:, None] * nose - np.sin(tip)[:, None] * bone
    frame = np.stack([np.cross(left, along), left, along], axis=2)
    felt = np.einsum("nij,ni->nj", frame, pull)
    turn = np.einsum("nji,njk->nik", frame[:-1], frame[1:])
    gyro = np.stack([turn[:, 2, 1] - turn[:, 1, 2], turn[:, 0, 2] - turn[:, 2, 0], turn[:, 1, 0] - turn[:, 0, 1]], axis=1) / 2 / step
    every = FINE // RATE
    gyro, felt = gyro[:-1:every], felt[:-1:every]
    return np.column_stack([np.arange(len(gyro)) / RATE, gyro, felt + np.random.default_rng(1).normal(0, SNOW, felt.shape)])


def real(name: str) -> Tuple[Ride, np.ndarray, List[int]]:
    """Настоящий спуск: что почувствовал бы телефон, колено, °, и отсчёты, на которых доска меняла кант."""
    lines = (DATA / name).read_text(encoding="utf-8").splitlines()
    ends = [float(line.split(",")[2]) for line in lines if line.startswith(("# пятки", "# носки"))]
    rows = np.array([[float(value) for value in line.split(",")] for line in lines if line[:1].isdigit()])
    clock = np.arange(0, rows[-1, 0], 1 / FINE)
    calm = int(CALM_S * FINE)
    shin, knee, yaw, speed = (np.pad(CubicSpline(rows[:, 0], gaussian_filter1d(rows[:, column], 0.6))(clock), calm, mode="edge") for column in (1, 2, 5, 6))
    going = gaussian_filter1d(np.pad(np.ones(len(clock)), calm), 0.25 * FINE)
    course = np.cumsum(np.radians(yaw) * going) / FINE
    # любитель едет правой вперёд: нос от него справа
    speed = speed * going * (-1 if "правая" in lines[0] else 1)
    velocity = np.stack([-np.sin(course) * speed, np.cos(course) * speed, np.zeros_like(course)], axis=1)
    ride = feel(phone(course, np.radians(shin), np.radians(shin - knee), velocity), np.empty((0, 2)))
    if "правая" in lines[0]:
        ride = ride._replace(lean=-ride.lean)
    return ride, knee[:: FINE // RATE], [int((CALM_S + end) * RATE) for end in ends]


def knees(name: str) -> List[Tuple[float, float]]:
    """По каждой паре соседних смен: насколько колено на смене согнуто больше, чем в дугах, — по телефону и на самом деле, °."""
    ride, knee, ends = real(name)
    found = []
    for one, other in zip(ends[:-2], ends[1:-1]):
        half = float(np.clip((other - one) / RATE, 1.0, 2.6) / 2)
        seen = bend(ride, one, other, half, 1)
        if seen:
            count, flats = int(half * RATE), [at + int(seen[1] * RATE) for at in (one, other)]
            found.append((seen[0], float(np.mean([knee[at] - (knee[at - count] + knee[at + count]) / 2 for at in flats]))))
    return found


def made_up(extra: float, work: float, tip: float, speed: float = 7.5, swing: float = 40.0, lasts: float = 1.8) -> Tuple[float, ...]:
    """Придуманный ездок: путь ходит на ``swing``°, доска — в ``1 + extra`` раз шире, колено на смене канта согнуто на ``work``° больше, чем в дугах,
    таз ходит восьмёркой на ``tip``°. Что скажет телефон: тело, путь, колено и восьмёрка, °."""
    clock = np.arange(0, 60, 1 / FINE)
    phase = np.pi * clock / lasts
    steep = np.radians(14)
    way = np.radians(swing / 2) * np.sin(phase)  # путь; влево — плюс, пятки у него слева
    lean = np.arctan(speed * np.gradient(way, 1 / FINE) / G / np.cos(steep))
    knee = np.radians(45 - work / 2 * np.cos(2 * phase))
    velocity = speed * np.stack([np.cos(way), np.sin(way), np.zeros_like(way)], axis=1)
    # носки — направо от пути, поэтому наклон влево, внутрь дуги, — это к пяткам; бедро отклоняет назад ещё и колено. Смена канта — на половине дуги
    samples = phone(way * (1 + extra) - np.pi / 2, -lean, -lean - knee, velocity, steep, np.radians(tip) * np.sin(2 * np.pi * (clock / lasts - 0.5)))
    ride = feel(samples, np.column_stack([np.arange(0, 60.0), np.full(60, speed)]))
    flats = [int((number + 0.5) * lasts * RATE) for number in range(8, 24)]
    rows = []
    for one, other in zip(flats, flats[1:]):
        seen = bend(ride, one, other, lasts / 2, 1)
        rows.append((abs(np.degrees(ride.yaw[one:other].sum() / RATE)), path(ride, one, other)[0], seen[0] if seen else np.nan, eight(ride, one, other)))
    return tuple(np.nanmean(np.array(rows, float), axis=0).tolist())


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    print("настоящие спуски: колено на смене канта против дуг, по телефону (на самом деле), °")
    errors = []
    for name in ("slalom-pro.csv", "slalom-amateur.csv"):
        pairs = knees(name)
        errors += [seen - true for seen, true in pairs]
        print(f"  {name:22}", "  ".join(f"{seen:+.0f} ({true:+.0f})" for seen, true in pairs))
    print(f"  ошибка {np.sqrt(np.mean(np.square(errors))):.1f}° на паре смен, в среднем {np.mean(errors):+.1f}°")
    print("придуманный ездок: по телефону (на самом деле), °. Восьмёрку согнутое бедро показывает на три пятых")
    for extra, work, tip in ((0.0, 0, 0), (0.5, 0, 0), (1.5, 0, 0), (0.0, -30, 0), (0.0, 30, 0), (0.5, 0, -5), (0.5, 0, 5), (0.5, 30, 5)):
        body, turned, knee, around = made_up(extra, work, tip)
        print(f"  тело {body:4.0f} ({40 * (1 + extra):.0f})   путь {turned:3.0f} (40)   колено {knee:+4.0f} ({work:+d})   восьмёрка {around:+5.1f} ({tip:+d})")


if __name__ == "__main__":
    main()
