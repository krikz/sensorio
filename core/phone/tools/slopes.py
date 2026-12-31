"""Повороты с одним телефоном — на записях настоящих спусков: сколько нашёл, сколько из них верных, сколько насчитал.

    git clone --depth 1 https://github.com/mszymocha/SkiC-LSTM
    python core/phone/tools/slopes.py SkiC-LSTM

Записи — Szymocha, Kacprzak, Robak, Turek, «Democratizing Ski Safety», IJCAI 2026, лицензия MIT: 105 спусков одиннадцати
лыжников, повороты размечены по видео. Телефон пристёгнут к голени, отсчётов — десять в секунду: и то и другое строже жизни.
"""
import csv
import json
import re
import subprocess
import sys
from collections import defaultdict
from datetime import datetime
from pathlib import Path
from typing import Dict, Iterator, List, NamedTuple, Tuple

CORE = Path(__file__).resolve().parents[2]
LISTEN = ["cargo", "run", "--release", "--quiet", "-p", "sensorio-phone", "--bin", "listen"]
#: Поза отстаёт на четверть секунды, да ещё шаг печати.
LATE_S = 0.3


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
    yield "# sensorio 1, Ski"
    yield "C,1000000,go 0"
    for (since, before), (to, after) in zip(samples, samples[1:]):
        for step in range(round((to - since) * 100)):
            share = step / 100 / (to - since)
            values = ",".join(f"{a + (b - a) * share:.5f}" for a, b in zip(before, after))
            yield f"S,{1_000_000 + round((since + step / 100) * 1e6)},5,{values}"


def told(samples: List[Tuple[float, List[float]]]) -> List[Turn]:
    """Повороты, о которых сказало ядро."""
    answer = subprocess.run(LISTEN, input="\n".join(record(samples)) + "\n", capture_output=True, encoding="utf-8", cwd=CORE, check=True)
    turns = []
    for line in answer.stdout.splitlines():
        found = re.match(r"\s*([\d.]+)\s+(\{.*\})", line)
        event = json.loads(found[2]) if found else {}
        if event.get("is") == "turn":
            to = float(found[1]) - LATE_S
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
