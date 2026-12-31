#!/usr/bin/env python3
"""Движение для стенда: что показал бы датчик на голени сноубордиста и как он на самом деле повёрнут.

    python make_motion.py motion.csv [--seconds 60]

Строка - отсчёт, 208 в секунду: gx,gy,gz (рад/с, оси датчика), ax,ay,az (м/с²), qw,qx,qy,qz (истина). Шесть секунд датчик
стоит, дальше - дуги: крен до 45°, поворот до 80° в каждую сторону, кивки и дрожь склона; последнюю секунду снова стоит. У
гироскопа - шум и уход нуля по паспорту LSM6DS3.
"""

from __future__ import annotations

import argparse
import math
import random
from typing import List, Tuple

RATE = 208.0
G = 9.80665
STILL_S = 6.0  # стоит в начале
REST_S = 1.0   # и в конце
Vector = Tuple[float, float, float]
Quaternion = Tuple[float, float, float, float]


def times(p: Quaternion, q: Quaternion) -> Quaternion:
    pw, px, py, pz = p
    qw, qx, qy, qz = q
    return (
        pw * qw - px * qx - py * qy - pz * qz,
        pw * qx + px * qw + py * qz - pz * qy,
        pw * qy - px * qz + py * qw + pz * qx,
        pw * qz + px * qy - py * qx + pz * qw,
    )


def about(axis: int, angle: float) -> Quaternion:
    parts = [math.cos(angle / 2), 0.0, 0.0, 0.0]
    parts[1 + axis] = math.sin(angle / 2)
    return tuple(parts)  # type: ignore[return-value]


def pose(moment: float, end: float) -> Quaternion:
    """Как повёрнута голень: поворот, крен, кивок. Размах растёт четыре секунды и за столько же сходит на нет."""
    t = max(0.0, moment - STILL_S)
    swell = max(0.0, min(1.0, t / 4.0, (end - moment) / 4.0))
    turn = math.radians(80) * swell * math.sin(2 * math.pi * 0.23 * t)
    lean = math.radians(45) * swell * math.sin(2 * math.pi * 0.23 * t + 0.9)
    nod = math.radians(14) * swell * math.sin(2 * math.pi * 0.61 * t)
    return times(times(about(2, turn), about(0, lean + math.radians(8))), about(1, nod))


def into_sensor(q: Quaternion, v: Vector) -> Vector:
    """Вектор мира - в осях датчика."""
    w, x, y, z = q
    _, rx, ry, rz = times(times((w, -x, -y, -z), (0.0, *v)), q)
    return rx, ry, rz


def rate(now: Quaternion, then: Quaternion, dt: float) -> Vector:
    """Угловая скорость в осях датчика между двумя положениями."""
    w, x, y, z = now
    dw, dx, dy, dz = times((w, -x, -y, -z), then)
    if dw < 0:
        dw, dx, dy, dz = -dw, -dx, -dy, -dz
    angle = 2 * math.atan2(math.sqrt(dx * dx + dy * dy + dz * dz), dw)
    size = math.sin(angle / 2)
    scale = angle / dt / size if size > 1e-9 else 2 / dt
    return dx * scale, dy * scale, dz * scale


def samples(seconds: float, seed: int = 7) -> List[List[float]]:
    noise = random.Random(seed)
    zero = [noise.uniform(-0.06, 0.06) for _ in range(3)]  # до 3,5 градуса в секунду
    rows = []
    end = seconds - REST_S
    for index in range(int(seconds * RATE)):
        moment, dt = index / RATE, 1 / RATE
        q = pose(moment, end)
        gyro = rate(q, pose(moment + dt, end), dt)
        moving = STILL_S < moment < end
        shake = [noise.gauss(0.0, 1.2) if moving else 0.0 for _ in range(3)]
        accel = into_sensor(q, (shake[0], shake[1], G + shake[2]))
        rows.append(
            [gyro[axis] + zero[axis] + noise.gauss(0.0, 0.0025) for axis in range(3)]
            + [accel[axis] + noise.gauss(0.0, 0.03) for axis in range(3)]
            + list(q)
        )
    return rows


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("out")
    parser.add_argument("--seconds", type=float, default=60.0)
    args = parser.parse_args()
    with open(args.out, "w", encoding="utf-8", newline="\n") as target:
        target.write("# gx,gy,gz рад/с; ax,ay,az м/с²; qw,qx,qy,qz\n")
        for row in samples(args.seconds):
            target.write(",".join(f"{value:.6f}" for value in row) + "\n")


if __name__ == "__main__":
    main()
