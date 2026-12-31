#!/usr/bin/env python3
"""Что услышал «телефон» в эмуляторе - против того, как датчик двигали на самом деле.

    python check.py <каталог прогона> [--no-wire]      # phone.log, sensor.log, renode.log, motion.csv

Телефон приходит трижды: пока датчик двигают; сразу после отключения; после глубокого сна, и тогда датчик движения ещё и
зависает. --no-wire - провода INT1 не было: то же самое, только спать датчику нельзя, разбудить его некому.
Вердикт - строка на проверку, код 0 - всё сошлось.
"""

from __future__ import annotations

import csv
import math
import re
import struct
import sys
from pathlib import Path
from typing import Dict, List, NamedTuple, Sequence, Tuple

TICKS = 32768
STEP = 328       # между положениями в пакете, 1/32768 с
SIZE = 42
CHARGING, CLIPPED, SETTLING, NO_WIRE = 0x01, 0x04, 0x08, 0x40
UNKNOWN = 255    # заряд в объявлении, когда его не измерить
GYRO_UNIT = 0.07 * math.pi / 180
ACCEL_UNIT = 0.000488 * 9.80665
REST_S = 20      # emulator.conf: через столько после последнего движения датчик выключается
VISITS = 3
STACK_SPARE = 25  # % стека, которые должны остаться нетронутыми
HUNG = 3         # run.resc: столько раз сломанная прошивка успевает зависнуть
WRONG_WORD, REFUSED = 0x13, 0xFC  # ответы ATT на просьбу позвать загрузчик

verdicts: List[Tuple[bool, str]] = []


def check(ok: bool, words: str) -> bool:
    verdicts.append((ok, words))
    return ok


class Packet(NamedTuple):
    heard: int
    number: int
    state: int
    millivolts: int
    time: int
    jolt: int
    poses: Tuple[Tuple[float, ...], ...]


class Raw(NamedTuple):
    number: int
    rate_hz: int
    time: int
    rows: List[Tuple[int, ...]]


def packet(heard: int, body: bytes) -> Packet:
    words = struct.unpack("<BBHIH16h", body)
    poses = tuple(tuple(value / 32767 for value in words[at:at + 4]) for at in range(5, 21, 4))
    return Packet(heard, *words[:5], poses)


def raw_packet(body: bytes) -> Raw:
    number, _, count, half, time = struct.unpack_from("<BBBBI", body)
    return Raw(number, half * 2, time, [struct.unpack_from("<6h", body, 8 + 12 * row) for row in range(count)])


def as_sensor(row: Sequence[float]) -> Tuple[int, ...]:
    """Строка записи движения - как её отдаёт датчик."""
    units = (GYRO_UNIT,) * 3 + (ACCEL_UNIT,) * 3
    return tuple(max(-32768, min(32767, round(value / unit))) for value, unit in zip(row, units))


def visits(lines: Sequence[str]) -> List[Dict[str, list]]:
    """Подключения телефона: пакеты движения и сырые, по порядку."""
    found: List[Dict[str, list]] = []
    for line in lines:
        parts = line.split()
        if not parts:
            continue
        if parts[0] == "C":
            found.append({"M": [], "R": [], "T": [], "U": [], "B": []})
        elif found and parts[0] in ("M", "R") and len(parts) == 3:
            found[-1][parts[0]].append((int(parts[1]), bytes.fromhex(parts[2])))
        elif found and parts[0] in ("T", "U", "B"):
            found[-1][parts[0]].append(int(parts[1]))
    return found


def up(q: Sequence[float]) -> Tuple[float, float, float]:
    """Верх мира в осях датчика."""
    w, x, y, z = q
    return 2 * (x * z - w * y), 2 * (w * x + y * z), w * w - x * x - y * y + z * z


def angle(a: Sequence[float], b: Sequence[float]) -> float:
    size = math.sqrt(sum(v * v for v in a) * sum(v * v for v in b))
    return math.degrees(math.acos(max(-1.0, min(1.0, sum(x * y for x, y in zip(a, b)) / size))))


def turned(truth: Sequence[float], measured: Sequence[float]) -> float:
    """Поворот вокруг отвеса между истиной и измеренным, градусы: где датчик считает «прямо», он решает сам."""
    tw, tx, ty, tz = truth
    w, x, y, z = measured
    dw, dz = tw * w + tx * x + ty * y + tz * z, -tw * z - tx * y + ty * x + tz * w
    return math.degrees(2 * math.atan2(dz, dw))


def around(degrees: float) -> float:
    return (degrees + 180) % 360 - 180


def check_radio(who: str, packets: Sequence[Packet]) -> None:
    """Пакеты дошли все, по порядку и вовремя."""
    numbers = [item.number for item in packets]
    lost = sum((later - earlier - 1) % 256 for earlier, later in zip(numbers, numbers[1:]))
    check(numbers[0] == 0 and lost == 0, f"{who}: пакетов {len(packets)}, первый номер {numbers[0]}, потеряно {lost}")
    steps = {(later.time - earlier.time) % 2**32 for earlier, later in zip(packets, packets[1:])}
    check(steps == {4 * STEP}, f"{who}: пакет раз в {1000 * 4 * STEP / TICKS:.2f} мс по часам датчика, разных шагов {len(steps)}")
    delay = [item.heard - item.time for item in packets]
    wander = (max(delay) - min(delay)) / TICKS
    check(wander < 0.1, f"{who}: дорога до телефона гуляет на {1000 * wander:.0f} мс")
    check(not any(item.state & CLIPPED for item in packets), f"{who}: в предел датчик не упирался")


def check_motion(who: str, packets: Sequence[Packet], raw: Sequence[Raw], motion: List[List[float]], haste: float,
                 trusted: int) -> None:
    """Сырые отсчёты - те самые, а положение - то самое, начиная с пакета trusted."""
    table = {as_sensor(row): index for index, row in enumerate(motion)}
    places = [table.get(item.rows[-1]) for item in raw]
    whole = [place is not None and [table.get(row) for row in item.rows] == list(range(place - len(item.rows) + 1, place + 1))
             for item, place in zip(raw, places)]
    if not check(len(raw) > 30 and all(whole), f"{who}: сырых пакетов {len(raw)}, отсчёт в отсчёт с движением {sum(whole)}"):
        return
    # по сырым отсчётам видно, какой строке записи отвечает время датчика
    first, last = (raw[0].time, places[0]), (raw[-1].time, places[-1])
    rate = (last[1] - first[1]) / ((last[0] - first[0]) % 2**32) * TICKS
    check(abs(rate / (208 * haste) - 1) < 0.001 and abs(raw[0].rate_hz - 208 * haste) < 3,
          f"{who}: датчик снимает {208 * haste:.2f} раз в секунду, прошивка намерила {rate:.2f}, ядру сказала {raw[0].rate_hz}")
    tilt, heading = [], []
    for at, item in enumerate(packets):
        for order, pose in enumerate(item.poses):
            since = (item.time - (3 - order) * STEP - first[0] + 2**31) % 2**32 - 2**31
            row = round(first[1] + since * rate / TICKS)
            if at >= trusted and 0 <= row < len(motion):
                tilt.append(angle(up(motion[row][6:10]), up(pose)))
                heading.append(turned(motion[row][6:10], pose))
    if check(len(tilt) > 100, f"{who}: сверено положений {len(tilt)}"):
        drift = [abs(around(value - heading[0])) for value in heading]
        check(max(tilt) < 5 and sum(tilt) / len(tilt) < 2,
              f"{who}: наклон мимо истины на {sum(tilt) / len(tilt):.2f}°, хуже всего {max(tilt):.2f}°")
        check(max(drift) < 6, f"{who}: курс уплыл не больше чем на {max(drift):.2f}°")


def crept(packets: Sequence[Packet]) -> float:
    """На сколько градусов за первую секунду уплыло положение неподвижного датчика."""
    first, last = packets[0].poses[0], packets[24].poses[3]
    return math.degrees(2 * math.acos(min(1.0, abs(sum(a * b for a, b in zip(first, last))))))


def split_by_silence(packets: Sequence[Packet]) -> List[List[Packet]]:
    """Куски между паузами длиннее полсекунды."""
    pieces = [[packets[0]]]
    for earlier, later in zip(packets, packets[1:]):
        if (later.time - earlier.time) % 2**32 > TICKS // 2:
            pieces.append([])
        pieces[-1].append(later)
    return pieces


def check_sleep(sensor: str, renode: str, still: float, wired: bool) -> None:
    """Уснул вовремя и проснулся от толчка; без провода - не засыпал."""
    off = [float(at) for at in re.findall(r"чип выключен на ([\d.]+) с", renode)]
    woken = [float(at) for at in re.findall(r"чип разбужен на ([\d.]+) с", renode)]
    starts = sensor.count("я - Sensorio") - 1  # последний раз он перезапустился сам, загрузчиком
    if not wired:
        check(not off and starts == 1, "без провода INT1 не выключался: разбудить его некому")
        return
    check(len(off) == 1 and 0 <= off[0] - still - REST_S < 5, f"уснул на {off} с: движение кончилось на {still:.1f} с, ждать {REST_S} с")
    check(len(woken) == 1 and starts == 2, f"проснулся от толчка на {woken} с и загрузился заново")


def check_stacks(sensor: str) -> None:
    """У каждой нити осталось место: переполненный стек на живом датчике - перезапуск посреди склона."""
    spare: Dict[str, int] = {}
    for name, unused, size in re.findall(r"^\s*(\S.*?)\s*: STACK: unused\s+(\d+) usage\s+\d+ /\s+(\d+)", sensor, re.MULTILINE):
        left = 100 * int(unused) // int(size)
        spare[name] = min(left, spare.get(name, 100))
    tight = {name: left for name, left in spare.items() if left < STACK_SPARE}
    check(len(spare) > 3 and not tight, "стек: свободно " + ", ".join(f"{name} {left} %" for name, left in spare.items()))


def main() -> int:
    folder, wired = Path(sys.argv[1]), "--no-wire" not in sys.argv[2:]
    phone = (folder / "phone.log").read_text(encoding="utf-8", errors="replace").splitlines()
    sensor = (folder / "sensor.log").read_text(encoding="utf-8", errors="replace")
    renode = (folder / "renode.log").read_text(encoding="utf-8", errors="replace")
    with open(folder / "motion.csv", encoding="utf-8") as source:
        motion = [[float(cell) for cell in row] for row in csv.reader(source) if not row[0].startswith("#")]
    haste = float((re.findall(r"спешка ([\d.]+)", renode) or ["1"])[-1])

    seen, seen_volts = visits(phone), 0
    check(len(seen) == VISITS, f"телефон подключился {len(seen)} раза (надо {VISITS})")
    told = [tuple(map(int, line.split()[1:3])) for line in phone if line.startswith("A ")]
    # проснулся уже на зарядке - заряда не знает; а не засыпал - телефон пришёл в третий раз ещё до неё
    expected = [(66, 0), (66, 0), (UNKNOWN, CHARGING)] if wired else [(66, NO_WIRE)] * 3
    check(told == expected, f"в объявлениях заряд и состояние {told}")
    for number, visit in enumerate(seen[:VISITS]):
        who = f"подключение {number + 1}"
        packets = [packet(heard, body) for heard, body in visit["M"] if len(body) == SIZE]
        if not check(bool(packets) and len(packets) == len(visit["M"]), f"{who}: все пакеты по {SIZE} байта"):
            continue
        check(bool(visit["U"]) and visit["U"][0] >= 247, f"{who}: MTU {visit['U']}")
        asked = [WRONG_WORD, REFUSED if number < 2 else 0]
        check(visit["B"] == asked, f"{who}: на «UF3» и «UF2» ответил {visit['B']}, а надо {asked}: загрузчик - только на зарядке")
        if number == 0:
            calm = next((at for at, item in enumerate(packets) if not item.state & SETTLING), len(packets))
            check(calm * 0.04 < 5, f"{who}: ноль гироскопа найден и подтверждён через {calm * 0.04:.1f} с")
            seen_volts = packets[-1].millivolts
            check(3000 < seen_volts < 4500, f"{who}: аккумулятор {seen_volts} мВ")
        if number < 2:
            # во второй раз покоя не было: верно сразу - значит, ноль он помнит
            trusted = calm if number == 0 else 25
            check_radio(who, packets)
            check_motion(who, packets, [raw_packet(body) for _, body in visit["R"]], motion, haste, trusted)
            continue
        check(bool(packets[-1].state & CHARGING) and packets[-1].millivolts == (0 if wired else seen_volts),
              f"{who}: на зарядке заряд не выдумывает, {packets[-1].millivolts} мВ")
        pieces = split_by_silence(packets)
        for piece, when in zip(pieces, ("до зависания", "после зависания")):
            check_radio(f"{who}, {when}", piece)
            check(len(piece) > 25 and crept(piece) < 0.5, f"{who}, {when}: ноль помнит, за первую секунду уплыл на {crept(piece):.2f}°")
        if check(len(pieces) == 2, f"{who}: датчик движения завис, пауз в пакетах {len(pieces) - 1} (надо одну)"):
            pause = (pieces[1][0].time - pieces[0][-1].time) / TICKS
            check(pause < 7, f"{who}: прошивка сняла с него питание и продолжила через {pause:.1f} с")

    moved = [(kind, float(at)) for kind, at in re.findall(r"motor: (поднялся|опустился) на ([\d.]+) с", renode)]
    pushes = [round(down[1] - up_[1], 2) for up_, down in zip(moved, moved[1:]) if (up_[0], down[0]) == ("поднялся", "опустился")]
    check(pushes == [0.3, 1.0] * VISITS, f"моторчик толкал {pushes} с (просили 0,3 и 5 - дольше секунды нельзя)")

    blinks = [float(at) for at in re.findall(r"led: поднялся на ([\d.]+) с", renode)]
    greeting = sum(at < 2 for at in blinks)
    check(greeting == (2 if wired else 3), f"при включении мигнул {greeting} раза")

    check_sleep(sensor, renode, (len(motion) / 208 - 1) / haste, wired)  # последнюю секунду записи датчик уже стоит
    check_stacks(sensor)
    told_loader = re.findall(r"загрузчику сказано (0x\w+)", renode)
    check(told_loader == ["0x57"] * 2, f"загрузчику сказал {told_loader}: по просьбе телефона и когда три старта подряд не прожили и минуты")
    bitten = renode.count("Reseting machine")
    check(bitten == HUNG, f"сторожевой таймер сбросил чип {bitten} раза: пока прошивка цела, он не нужен")

    for ok, words in verdicts:
        print("PASS" if ok else "FAIL", words)
    bad = sum(not ok for ok, _ in verdicts)
    print(f"итог: {len(verdicts) - bad} PASS, {bad} FAIL")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
