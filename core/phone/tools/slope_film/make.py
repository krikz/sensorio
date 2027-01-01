"""Облёт склона роликом: гора, спуски, скорость и дуги — по записи приложения.

    python core/phone/tools/slope_film/make.py запись.csv.gz [ещё.csv.gz ...] --out склон.mp4

Запись — с включённой «Картой спуска»: строки ``L``. Дуги называет ядро (``listen``), гору — те же открытые карты рельефа, что и у
``slope_map.py``. Каждая дуга в ролике — нота: носки выше, пятки ниже. Вертикальный, 1080×1920, 30 кадров в секунду; минута ролика
снимается минуты три.

Нужны numpy, scipy, Pillow, matplotlib, ffmpeg и Chrome или Edge: кадры рисует браузер без окна. Нет Rust - дуги можно посчитать в другом месте
(``listen < запись > дуги.txt``) и отдать файлами: ``--told дуги.txt``, по одному на запись.
"""
import argparse
import gzip
import hashlib
import json
import math
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path
from typing import Dict, List

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import shoot  # noqa: E402
import slope_map  # noqa: E402
import sound  # noqa: E402
import story  # noqa: E402

THREE = "https://cdn.jsdelivr.net/npm/three@0.160.1/build/three.module.min.js"
THREE_SHA256 = "3e690ac7d180b0aadf0891bea39eec643e29e2d3e75c99b18689518665f69ba6"
#: Землю берём шире, чем для картинки: камера летит в стороне от следа.
AROUND_M = 520.0
#: Спутники отстают от датчиков на секунду: так дуги лучше всего ложатся на повороты пути.
LATE_S = 1.0


def text(path: Path) -> str:
    data = path.read_bytes()
    return (gzip.decompress(data) if path.suffix == ".gz" else data).decode("utf-8", "replace")


def told(recording: str) -> str:
    """Что ядро услышало в записи."""
    command = ["cargo", "run", "--release", "--quiet", "-p", "sensorio-phone", "--bin", "listen"]
    return subprocess.run(command, input=recording, capture_output=True, text=True, encoding="utf-8", check=True, cwd=HERE.parents[2]).stdout


def arcs(lines: str, began: float) -> List[Dict]:
    """Дуги: середина в секундах от первой точки пути, длина, пятки ли, жёсткий ли вход."""
    found = []
    for line in lines.splitlines():
        at = line.find('{"is":"turn"')
        if at < 0:
            continue
        turn = json.loads(line[at:])
        lasts = float(turn["seconds"])
        if 0.4 < lasts < 20:
            rough = (turn.get("marks") or {}).get("rough")
            found.append({"middle": turn["to_us"] / 1e6 - lasts / 2 - began, "lasts": lasts, "heels": turn["side"] == "пятки", "left": bool(turn["left"]),
                          "hard": bool(rough and rough > 150)})
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description="Облёт склона роликом по записи приложения")
    parser.add_argument("recordings", nargs="+", type=Path)
    parser.add_argument("--out", type=Path, default=Path("склон.mp4"))
    parser.add_argument("--told", nargs="*", type=Path, default=[], help="готовые ответы listen, по одному на запись")
    parser.add_argument("--title", default="Твой склон")
    parser.add_argument("--cache", type=Path, default=Path.home() / ".cache" / "sensorio_tiles")
    parser.add_argument("--frames", default="", help="снять только эти кадры, через запятую, и не собирать")
    parser.add_argument("--work", type=Path, help="где держать рабочие файлы; иначе - во временной папке и убрать за собой")
    options = parser.parse_args()
    work = options.work or Path(tempfile.mkdtemp(prefix="slope_film_"))
    (work / "web").mkdir(parents=True, exist_ok=True)

    slope_map.AROUND = AROUND_M
    rides, days = [], []
    for number, path in enumerate(options.recordings):
        recording = text(path)
        rides.append(slope_map.read(path))
        began = next(float(line.split(",")[1]) / 1e6 for line in recording.splitlines()
                     if line.startswith("L,") and float(line.split(",")[7]) <= slope_map.CLOSE_M)
        days.append(arcs(text(options.told[number]) if number < len(options.told) else told(recording), began))
    ground = slope_map.Ground(rides, options.cache)
    runs, lifts = [], []
    for ride, turns in zip(rides, days):
        high = ride.high if not np.isnan(ride.high).any() else ground.height(*ground.metres(ride.lat, ride.lon))
        before = None
        for begin, end in slope_map.descents(high, ride.speed):
            run = slope_map.Run(ride.part(begin, end), ground)
            if run.way[-1] < 150:
                continue
            if before is not None:
                lifts.append((len(runs), slope_map.Run(ride.part(before, begin), ground)))
            mine = [dict(turn, middle=turn["middle"] - begin) for turn in turns if begin <= turn["middle"] <= end]
            runs.append({"east": run.east, "north": run.north, "speed": run.ride.speed, "arcs": mine, "down": float(run.lies[0] - run.lies[-1])})
            before = end
    if not runs:
        raise SystemExit("спусков в записи не нашлось")
    made = story.write(work, runs, lifts, ground, options.title, LATE_S)
    print(f"спусков {len(runs)}, дуг {made['arcs']}, ролик {made['total']:.0f} с")

    three = options.cache / "three.module.min.js"
    if not three.exists():
        options.cache.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(THREE, timeout=60) as page:
            three.write_bytes(page.read())
    if hashlib.sha256(three.read_bytes()).hexdigest() != THREE_SHA256:
        three.unlink()
        raise SystemExit("three.js скачался не тот: попробуй ещё раз")
    shutil.copy2(three, work / "web" / "three.module.min.js")
    shutil.copy2(HERE / "film.html", work / "web" / "film.html")
    if options.frames:
        print("\n".join(shoot.window(work, f"wide=720&scale=1.25&frames={options.frames}", 200)))
        print("кадры:", work / "frames")
        return
    sound.write(work)
    shoot.film(work, made["frames"])
    command = [
        "ffmpeg", "-y", "-loglevel", "error", "-framerate", "30", "-i", str(work / "frames" / "%05d.jpg"), "-i", str(work / "sound.wav"), "-t", str(made["total"]),
        "-vf", "scale=in_range=full:out_range=limited,format=yuv420p", "-c:v", "libx264", "-preset", "slow", "-crf", "21", "-maxrate", "5200k", "-bufsize", "10M",
        "-af", "loudnorm=I=-14:TP=-1.5:LRA=9", "-ar", "44100", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", str(options.out),
    ]
    subprocess.run(command, check=True)
    print(options.out, f"{options.out.stat().st_size / 1e6:.0f} МБ")
    if not options.work:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
