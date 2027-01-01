"""Повороты с одним телефоном — на записях настоящих спусков: сколько нашёл, сколько из них верных, сколько насчитал.

    git clone --depth 1 https://github.com/mszymocha/SkiC-LSTM
    python core/phone/tools/slopes.py SkiC-LSTM

Записи — Szymocha, Kacprzak, Robak, Turek, «Democratizing Ski Safety», IJCAI 2026, лицензия MIT: 105 спусков одиннадцати
лыжников, повороты размечены по видео. Телефон пристёгнут к голени, отсчётов — десять в секунду: и то и другое строже жизни.
Тряски от снега, по которой ядро узнаёт, что человек едет, десять отсчётов в секунду не видят — её добавляем сами.
"""
import csv
import json
import random
import re
import subprocess
import sys
from collections import defaultdict
from datetime import datetime
from pathlib import Path
from typing import Dict, Iterator, List, NamedTuple, Tuple

CORE = Path(__file__).resolve().parents[2]
LISTEN = ["cargo", "run", "--release", "--quiet", "-p", "sensorio-phone", "--bin", "listen"]
#: Настолько опаздывает сглаженный поворот тела.
LATE_S = 0.1
#: Снег трясёт телефон на столько, м/с²: 0,15 g, как в первой живой записи.
SNOW = 1.5
#: Записи начаты на ходу, а чтобы понять, что человек едет, ядру нужно время: перед каждой он столько секунд едет прямо.
BEFORE_S = 15


class Turn(NamedTuple):
    since: float
    to: float
    left: bool


def read(path: Path) -> Tuple[str, List[Tuple[float, List[float]]], List[Turn]]:
    """Как катались, отсчёты — секунда, гироскоп и акселерометр — и размеченные повороты."""
    with path.open(encoding="utf-8") as file:
        rows = list(csv.DictReader(file))
    began = datetime.fromisoformat(rows[0]["time"])
    samples, turns, since = [], [], 0.0
    for row in rows:
        second = (datetime.fromisoformat(row["time"]) - began).total_seconds()
        if row["Gyroscope"] and row["TotalAcceleration"]:
            samples.append((second, json.loads(row["Gyroscope"]) + json.loads(row["TotalAcceleration"])))
        if row["Status"] == "START":
            since = second
        elif row["Status"] == "STOP":
            turns.append(Turn(since, second, row["Behavior"] == "left"))
    return rows[0]["STYLE"], samples, turns


def record(samples: List[Tuple[float, List[float]]]) -> Iterator[str]:
    """Та же запись, но в том виде, в каком её пишет приложение, и сто раз в секунду."""
    snow = random.Random(1)
    yield "# sensorio 1, Ski"
    yield "C,0,go 0"
    began, first = samples[0]
    straight = (began - BEFORE_S, [0.0, 0.0, 0.0] + first[3:])
    for (since, before), (to, after) in zip([straight] + samples, [(began, straight[1])] + samples[1:]):
        for step in range(round((to - since) * 100)):
            share = step / 100 / (to - since)
            values = [a + (b - a) * share for a, b in zip(before, after)]
            shaken = values[:3] + [value + snow.gauss(0, SNOW) for value in values[3:]]
            row = ",".join(f"{value:.5f}" for value in shaken)
            yield f"S,{round((BEFORE_S + since + step / 100) * 1e6)},5,{row}"


def told(samples: List[Tuple[float, List[float]]]) -> List[Turn]:
    """Повороты, о которых сказало ядро."""
    answer = subprocess.run(LISTEN, input="\n".join(record(samples)) + "\n", capture_output=True, encoding="utf-8", cwd=CORE, check=True)
    turns = []
    for line in answer.stdout.splitlines():
        found = re.match(r"\s*[\d.]+\s+(\{.*\})", line)
        event = json.loads(found[1]) if found else {}
        if event.get("is") == "turn":
            to = event["to_us"] / 1e6 - BEFORE_S - LATE_S
            turns.append(Turn(to - event["seconds"], to, event["left"]))
    return turns


def same(one: Turn, other: Turn) -> bool:
    """В одну сторону и почти наполовину в одно время."""
    common = min(one.to, other.to) - max(one.since, other.since)
    return one.left == other.left and common > 0.4 * min(one.to - one.since, other.to - other.since)


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    sums: Dict[str, List[int]] = defaultdict(lambda: [0, 0, 0, 0])
    for path in sorted(Path(sys.argv[1]).glob("data/turns_labeled/**/*.csv")):
        style, samples, real = read(path)
        ours = told(samples)
        found = sum(any(same(turn, one) for one in ours) for turn in real)
        right = sum(any(same(turn, one) for turn in real) for one in ours)
        for name in (style, "всего"):
            for at, value in enumerate((len(real), len(ours), found, right)):
                sums[name][at] += value
    print(f"{'как катались':16}{'поворотов':>10}{'насчитал':>10}{'нашёл':>8}{'верных':>8}")
    for style, (real, ours, found, right) in sorted(sums.items(), key=lambda row: row[1][0]):
        print(f"{style:16}{real:10}{ours:10}{found / real:8.0%}{right / ours:8.0%}")


if __name__ == "__main__":
    main()
