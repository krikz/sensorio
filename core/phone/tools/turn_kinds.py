"""Какими вышли повороты: вела доска или скользила, вставал человек на смене канта или приседал, насколько лёг, — по записи приложения.

    python core/phone/tools/turn_kinds.py запись.csv.gz --told дуги.txt [--csv дуги.csv]

Дуги называет ядро: ``listen < запись > дуги.txt``. Нужны numpy и scipy. Телефон — в кармане штанов, как попало.

**Скользит или ведёт.** За дугу тело поворачивается на столько-то, а путь — на столько-то. Поровну — доска едет туда, куда смотрит; тело повернулось
вдвое больше пути — остальное доска проехала боком. Тело меряет гироскоп вокруг отвеса. Путь — толчок вбок за дугу, делённый на скорость со
спутников: компас и курс спутников для этого не нужны. Таз в дуге едет по короткой стороне, внутри, и его путь прямее, чем у доски, на пятую
часть: прибавляем то, как быстро он переваливает через доску. Бедро крутится меньше доски, поэтому у хорошей дуги тело чуть отстаёт от пути. Чистую
нитку от лёгкого подскальзывания так не отличить: «похоже на карвинг» — это когда доска ведёт и дуга при этом не шире, чем вырез доски.

**Вставал или приседал.** Бедро наклоняют двое: завал, который на смене канта на пятки и на носки ходит в разные стороны, и колено, которое сгибается
одинаково. Складываем две соседние смены канта — завал уходит, остаётся колено. Высота таза для этого не годится: он и сам поднимается на смене
канта на десяток сантиметров, потому что человек выпрямляется из завала.

**Таз восьмёркой.** Вбок бедро ходит раз за две дуги, а вдоль доски — раз за одну: после смены канта подаётся к носу, к концу дуги — к хвосту.
Меряем, насколько первое в первой половине дуги и второе во второй. Сам склон — доска смотрит то вниз, то поперёк — добавляет треть градуса.
"""
import argparse
import csv
import gzip
import json
import sys
from pathlib import Path
from typing import Dict, Iterator, List, NamedTuple, Optional, Tuple

import numpy as np
from scipy.ndimage import gaussian_filter1d, uniform_filter1d
from scipy.signal import butter, sosfiltfilt

G = 9.80665
RATE = 100
#: Отвес держит гироскоп, а акселерометр поправляет его за столько секунд: в дуге он показывает не вниз, а вдоль ноги. С двадцатью секундами
#: толчки сходятся со спутниками лучше, чем с тремя, десятью и сорока.
SETTLE_S = 20.0
#: Обычное положение бедра — среднее за столько секунд, а куда оно клонится вместе с поворотом, видно за столько.
USUAL_S, TOGETHER_S = 20.0, 30.0
#: Спутники опаздывают на столько, с: так толчки телефона и скорость со спутников сходятся лучше всего.
LATE_S = 0.4
#: От снега до телефона, м.
HIP_M = 0.7
#: Тело повернулось больше пути на столько градусов: доска скользит, а с этого числа — стоит поперёк и тормозит.
SLIDES, ACROSS = 15.0, 60.0
#: Путь меняет сторону позже тела, но не позже, чем через столько отсчётов.
LATEST = 50
#: Вырез обычной доски — метров восемь-девять. Дуга не намного шире, вбок тянет сильно, а кант сменился вместе с поворотом тела, не позже
#: чем через столько секунд: сперва кант, потом поворот, а не наоборот — похоже на карвинг.
CARVE_M, CARVE_G, CARVE_S = 11.0, 0.45, 0.25
#: Колено на смене канта согнуто больше или меньше, чем в дугах, на столько градусов: присел, встал. Пара смен врёт градусов на пять,
#: поэтому судим по середине нескольких дуг, а не по одной.
BENDS = 12.0


class Ride(NamedTuple):
    """Сто раз в секунду: поворот тела, рад/с, и наклон бедра, °, в эту сторону (влево — плюс) и к носу доски; толчок вдоль земли, м/с², осями
    держит гироскоп; скорость со спутников, м/с."""

    second: np.ndarray
    yaw: np.ndarray
    lean: np.ndarray
    along: np.ndarray
    push: np.ndarray
    speed: Optional[np.ndarray]

    def at(self, second: float) -> int:
        return int(round((second - self.second[0]) * RATE))


class Change(NamedTuple):
    """Смена канта: тело начало поворачивать в другую сторону."""

    second: float
    heels: bool
    left: bool


class Arc(NamedTuple):
    """Дуга. Насколько повернулись тело и путь, °; радиус, м, и тяга вбок, g, где она туже всего; завал, °. Вход: на сколько секунд позже
    поворота тела доска легла на новый кант и насколько колено согнуто сильнее, чем в дугах, °. Насколько таз ходил восьмёркой, °."""

    second: float
    heels: bool
    lasts: float
    speed: Optional[float]
    body: float
    path: Optional[float]
    radius: Optional[float]
    aside: Optional[float]
    lean: float
    flat: Optional[float]
    bend: Optional[float]
    eight: Optional[float]

    def board(self) -> str:
        """Что делала доска."""
        if self.path is None:
            return "не видно"
        extra = self.body - self.path
        if extra > ACROSS:
            return "поперёк"
        if extra > SLIDES:
            return "скользит"
        if self.radius <= CARVE_M and self.aside >= CARVE_G and self.flat is not None and self.flat <= CARVE_S:
            return "похоже на карвинг"
        return "ведёт"


BOARD = ("поперёк", "скользит", "ведёт", "похоже на карвинг", "не видно")
#: Что он может показать тренеру нарочно.
SHOWN = {"Up": "вверх", "Down": "вниз", "Carve": "карвинг", "Eight": "восьмёрка"}


def text(path: Path) -> str:
    data = path.read_bytes()
    return (gzip.decompress(data) if path.suffix == ".gz" else data).decode("utf-8", "replace")


def low(line: np.ndarray, hertz: float) -> np.ndarray:
    """Сгладить без опоздания."""
    return sosfiltfilt(butter(2, hertz, "low", fs=RATE, output="sos"), line)


def upright(gyro: np.ndarray, pull: np.ndarray) -> np.ndarray:
    """Отвес в осях телефона: проходим запись вперёд и назад и берём середину."""
    unit = pull / np.maximum(np.linalg.norm(pull, axis=1, keepdims=True), 1e-6)

    def once(turns: List, pulls: List) -> np.ndarray:
        x, y, z = np.mean(pulls[:RATE], axis=0)
        found, step, share = [], 1 / RATE, 1 / RATE / SETTLE_S
        for (a, b, c), (px, py, pz) in zip(turns, pulls):
            x, y, z = x + (y * c - z * b) * step, y + (z * a - x * c) * step, z + (x * b - y * a) * step
            x, y, z = x + (px - x) * share, y + (py - y) * share, z + (pz - z) * share
            size = (x * x + y * y + z * z) ** 0.5
            x, y, z = x / size, y / size, z / size
            found.append((x, y, z))
        return np.array(found)

    up = once(gyro.tolist(), unit.tolist()) + once((-gyro[::-1]).tolist(), unit[::-1].tolist())[::-1]
    return up / np.linalg.norm(up, axis=1, keepdims=True)


def level_axis(gyro: np.ndarray, up: np.ndarray) -> np.ndarray:
    """Направление вдоль земли, которое стоит на месте, в осях телефона: его несёт один гироскоп."""
    start = np.eye(3)[int(np.argmin(np.abs(up[0])))]
    x, y, z = start
    found, step = [], 1 / RATE
    for (a, b, c), (ux, uy, uz) in zip(gyro.tolist(), up.tolist()):
        x, y, z = x + (y * c - z * b) * step, y + (z * a - x * c) * step, z + (x * b - y * a) * step
        along = x * ux + y * uy + z * uz
        x, y, z = x - along * ux, y - along * uy, z - along * uz
        size = (x * x + y * y + z * z) ** 0.5
        x, y, z = x / size, y / size, z / size
        found.append((x, y, z))
    return np.array(found)


def feel(samples: np.ndarray, places: np.ndarray) -> Ride:
    """Из отсчётов (секунда, гироскоп, акселерометр) и мест (секунда, скорость) — что делало тело."""
    second = np.arange(samples[0, 0], samples[-1, 0], 1 / RATE)
    even = np.stack([np.interp(second, samples[:, 0], samples[:, column]) for column in range(1, 7)], axis=1)
    gyro, pull = even[:, :3], even[:, 3:]
    up = upright(gyro, pull)
    yaw = np.einsum("ij,ij->i", gyro, up)
    usual = uniform_filter1d(up, int(USUAL_S * RATE), axis=0, mode="nearest")
    usual /= np.linalg.norm(usual, axis=1, keepdims=True)
    tilt = np.degrees(up - usual * np.einsum("ij,ij->i", up, usual)[:, None])
    tilt = gaussian_filter1d(tilt, 0.08 * RATE, axis=0)
    # куда клонится телефон, не узнать заранее, — но это та сторона, чей наклон ходит вместе с поворотом: как в ``sway.rs``
    together = uniform_filter1d(tilt * low(yaw, 0.8)[:, None], int(TOGETHER_S * RATE), axis=0, mode="nearest")
    aside = together / np.maximum(np.linalg.norm(together, axis=1, keepdims=True), 1e-9)
    lean, along = np.einsum("ij,ij->i", tilt, aside), np.einsum("ij,ij->i", tilt, np.cross(aside, usual))
    first = level_axis(gyro, up)
    push = np.einsum("ij,ij->i", pull, first) + 1j * np.einsum("ij,ij->i", pull, np.cross(up, first))
    speed = np.interp(second + LATE_S, places[:, 0], places[:, 1]) if len(places) else None
    return Ride(second, yaw, lean, along, push, speed)


def read(recording: str) -> Ride:
    """Запись приложения: строки ``S`` и ``L``."""
    samples, places = [], []
    for line in recording.splitlines():
        parts = line.split(",")
        if parts[0] == "S" and len(parts) == 9:
            samples.append([float(parts[1]) / 1e6, *map(float, parts[3:])])
        elif parts[0] == "L" and len(parts) >= 6:
            places.append([float(parts[1]) / 1e6, float(parts[5])])
    return feel(np.array(samples), np.array(places))


def changes(ride: Ride, told: str) -> List[List[Change]]:
    """Смены канта по дугам, которые назвало ядро; подряд — пока одна дуга переходит в другую."""
    turns = [json.loads(line[line.find("{") :]) for line in told.splitlines() if '{"is":"turn"' in line]
    slow = low(ride.yaw, 0.8)
    flips = np.flatnonzero(np.diff(np.sign(slow)) != 0)
    chains: List[List[Change]] = [[]]
    for before, after in zip(turns, turns[1:]):
        ended, began = before["to_us"] / 1e6, after["to_us"] / 1e6 - after["seconds"]
        # ядро сглаживает и узнаёт о смене позже: ищем её саму чуть раньше
        middle = (ended + began) / 2 - 0.35
        near = [at for at in flips if abs(ride.second[at] - middle) < 0.8 and (slow[min(at + 15, len(slow) - 1)] > 0) == after["left"]]
        if before["left"] == after["left"] or not -0.5 < began - ended < 0.8 or not near:
            chains.append([])
            continue
        at = min(near, key=lambda place: abs(ride.second[place] - middle))
        change = Change(float(ride.second[at]), after["side"] == "пятки", bool(after["left"]))
        if chains[-1] and (change.left == chains[-1][-1].left or change.second - chains[-1][-1].second < 0.6):
            chains.append([])  # одну смену не разобрали: начинаем заново
        chains[-1].append(change)
    return [chain for chain in chains if len(chain) > 1]


def rolls(ride: Ride, at: int) -> float:
    """Как быстро тело переваливает через доску, рад/с: полсекунды вокруг смены канта."""
    return float(np.radians(np.abs(np.gradient(ride.lean[max(at - 25, 0) : at + 26]) * RATE).mean()))


def path(ride: Ride, since: int, till: int) -> Tuple[Optional[float], ...]:
    """Путь доски за дугу: на сколько градусов повернул, где туже всего — радиус, м, и тяга вбок, g."""
    if ride.speed is None or till + LATEST >= len(ride.push):
        return None, None, None
    # путь меняет сторону позже тела, но не позже, чем через полсекунды: толчок за дугу считаем там, где он больше всего
    total = np.concatenate([[0], np.cumsum(ride.push[since : till + LATEST])]) / RATE
    later = np.arange(0, LATEST, 5)
    later = int(later[np.argmax(np.abs(total[till - since + later] - total[later]))])
    since, till = since + later, till + later
    before, after = max(float(ride.speed[since]), 1.0), max(float(ride.speed[till]), 1.0)
    whole = ride.push[since:till].sum() / RATE
    gained = abs(whole) + HIP_M * (rolls(ride, since) + rolls(ride, till))
    sine = (gained**2 - (after - before) ** 2) / (4 * before * after)
    turned = float(np.degrees(2 * np.arcsin(np.sqrt(np.clip(sine, 0, 1)))))
    inside = gaussian_filter1d((ride.push[since:till] * np.conj(whole / max(abs(whole), 1e-6))).real, 0.15 * RATE)
    tight = int(np.argmax(inside))
    lean = np.radians(min(float(np.abs(ride.lean[since:till]).max()), 60.0))
    aside = float(inside[tight]) + HIP_M * (np.pi * RATE / (till - since)) ** 2 * float(np.sin(lean))
    return turned, float(ride.speed[since + tight]) ** 2 / max(aside, 0.3), aside / G


def bend(ride: Ride, one: int, other: int, half: float, sign: int) -> Optional[Tuple[float, float]]:
    """Две соседние смены канта: насколько колено на них согнуто больше, чем в дугах, °, и на сколько секунд позже поворота тела доска легла
    плоско. Она плоская там, где бедро на обеих сменах наклонено одинаково."""
    reach = int((half + 0.9) * RATE)
    steps = np.arange(-reach, reach + 1)
    if min(one, other) < reach or max(one, other) + reach >= len(ride.lean):
        return None
    first, second = ride.lean[one + steps] * sign, ride.lean[other + steps] * sign
    inner = np.flatnonzero((steps > -0.5 * RATE) & (steps < 0.9 * RATE))
    flips = np.flatnonzero(np.diff(np.sign((first - second)[inner])) != 0)
    if not len(flips):
        return None
    flat = int(inner[flips[np.argmin(np.abs(steps[inner[flips]] - 0.25 * RATE))]])
    knee, count = (first + second) / 2, int(half * RATE)
    if not count <= flat < len(knee) - count:
        return None
    return float(knee[flat] - (knee[flat - count] + knee[flat + count]) / 2), float(steps[flat] / RATE)


def eight(ride: Ride, since: int, till: int) -> Optional[float]:
    """Дуга от плоской доски до плоской: насколько бедро подалось к носу в первой половине и к хвосту во второй, °."""
    if since < 0 or till > len(ride.along):
        return None
    part = ride.along[since:till]
    share = (np.arange(len(part)) + 0.5) / len(part)
    return float(2 * np.mean((part - part.mean()) * np.sin(2 * np.pi * share)))


def arcs(ride: Ride, chains: List[List[Change]], left_ahead: bool) -> Iterator[Arc]:
    """Дуги между соседними сменами канта."""
    sign = 1 if left_ahead else -1  # впереди левая — пятки слева
    for chain in chains:
        places = [ride.at(change.second) for change in chain]
        pairs = []
        for one, other in zip(places, places[1:]):
            pairs.append(bend(ride, one, other, float(np.clip((other - one) / RATE, 1.0, 2.6) / 2), sign))
        for number, (change, since, till) in enumerate(zip(chain, places, places[1:])):
            side = 1 if change.left else -1
            turned, radius, aside = path(ride, since, till)
            heard = [pair for pair in pairs[max(number - 1, 0) : number + 1] if pair]
            flat = float(np.mean([pair[1] for pair in heard])) if heard else None
            later = int(round((flat or 0) * RATE))
            yield Arc(
                change.second,
                change.heels,
                (till - since) / RATE,
                None if ride.speed is None else float(ride.speed[since:till].mean()),
                float(np.degrees(ride.yaw[since:till].sum() / RATE) * side),
                turned,
                radius,
                aside,
                float((ride.lean[since:till] * side).max()),
                flat,
                float(np.mean([pair[0] for pair in heard])) if heard else None,
                None if flat is None else eight(ride, since + later, till + later),
            )


def middle(values: List[Optional[float]]) -> float:
    known = [value for value in values if value is not None]
    return float(np.median(known)) if known else float("nan")


def legs(found: List[Arc]) -> str:
    """Словами: вставал он на смене канта, приседал или ноги не работали."""
    usual = middle([arc.bend for arc in found])
    return "приседает" if usual >= BENDS else "встаёт" if usual <= -BENDS else "по высоте не работают"


def table(groups: Dict[str, List[Arc]]) -> None:
    """Середины по каждой кучке дуг."""
    columns = (("speed", "км/ч", "{:.0f}"), ("body", "тело", "{:.0f}°"), ("path", "путь", "{:.0f}°"), ("radius", "радиус", "{:.0f} м"),
               ("aside", "вбок", "{:.2f} g"), ("lean", "завал", "{:.0f}°"), ("flat", "кант", "{:.2f} с"), ("bend", "колено", "{:+.0f}°"),
               ("eight", "восьмёрка", "{:+.1f}°"))
    print(f"{'':20}{'дуг':>6}" + "".join(f"{title:>10}" for _, title, _ in columns))
    for name, found in groups.items():
        row = [middle([getattr(arc, key) for arc in found]) * (3.6 if key == "speed" else 1) for key, _, _ in columns]
        cells = ["—" if np.isnan(value) else form.format(value) for value, (_, _, form) in zip(row, columns)]
        print(f"{name:20}{len(found):6}" + "".join(f"{cell:>10}" for cell in cells))


def shown(recording: str, found: List[Arc]) -> Dict[str, List[Arc]]:
    """Дуги, которые он показывал тренеру нарочно: строки ``T`` — что и с какой секунды."""
    parts = [line.split(",") for line in recording.splitlines() if line.startswith("T,")]
    marks = [(float(part[1]) / 1e6, part[2].strip()) for part in parts if len(part) > 2]
    groups: Dict[str, List[Arc]] = {}
    for (since, kind), till in zip(marks, [second for second, _ in marks[1:]] + [float("inf")]):
        if kind in SHOWN:
            groups.setdefault(f"показал {SHOWN[kind]}", []).extend(arc for arc in found if since <= arc.second < till)
    return groups


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description="Какими вышли повороты — по записи приложения")
    parser.add_argument("recording", type=Path)
    parser.add_argument("--told", type=Path, required=True, help="ответ listen на эту запись")
    parser.add_argument("--csv", type=Path, help="сюда — все дуги по одной")
    options = parser.parse_args()
    recording = text(options.recording)
    left_ahead = "правая впереди" not in recording.split("\n", 1)[0]
    ride = read(recording)
    found = list(arcs(ride, changes(ride, text(options.told)), left_ahead))
    if not found:
        raise SystemExit("дуг подряд в записи не нашлось")
    boards = {name: [arc for arc in found if arc.board() == name] for name in BOARD}
    sides = {"на пятки": [arc for arc in found if arc.heels], "на носки": [arc for arc in found if not arc.heels]}
    examples = shown(recording, found)
    table({name: group for name, group in {**boards, **sides, **examples}.items() if group})
    for name, group in {"все дуги": found, **examples}.items():
        if group:
            print(f"{name}: ноги на смене канта {legs(group)}, {middle([arc.bend for arc in group]):+.0f}° к тому, как в дугах")
    if options.csv:
        with options.csv.open("w", encoding="utf-8", newline="") as file:
            writer = csv.writer(file)
            writer.writerow([*Arc._fields, "board"])
            writer.writerows([*(round(value, 3) if isinstance(value, float) else value for value in arc), arc.board()] for arc in found)


if __name__ == "__main__":
    main()
