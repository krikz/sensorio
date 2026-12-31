#!/usr/bin/env python3
"""Шесть датчиков, которых нет: в виртуальном эфире эмулятора Андроида они ведут себя, как настоящие.

    pip install 'bumble[android]'
    python app/tools/sensors.py [запись]

Объявление, служба и пакеты - как у прошивки (firmware/src/link.c), движение - из записи (по умолчанию пример приложения).
Подключился телефон ко всем шести - через три секунды датчики играют примерку, а после неё стоят. Подключился снова - едут.
Один с первого раза опаздывает: как только телефон услышал первого, он на --late секунд замолкает. И он же посреди спуска
пропадает на пять секунд - человек закрыл его собой.

Первый воткнут в USB: попросят загрузчик - «станет диском» и уйдёт из эфира, как настоящий.

Подписались на сырые отсчёты - датчик проверяют: он лежит на столе, по просьбе дрожит моторчиком, а через две секунды после
этого его «берут в руку» и поворачивают всеми боками. У второго первое соединение ради проверки сорвётся: у живых телефонов это
обычное дело.

Строка печати - событие: «слышно <имя>», «опоздает», «телефон слушает», «телефон ушёл», «пропал», «играю примерку», «играю спуск»,
«доиграл», «сорвётся», «проверяют», «толкнуть», «станет диском».
"""

from __future__ import annotations

import argparse
import asyncio
import gzip
import math
import random
import struct
from pathlib import Path
from typing import Dict, List, Optional, Tuple

from bumble.att import ATT_Error
from bumble.core import UUID, AdvertisingData
from bumble.device import Connection, Device
from bumble.gatt import Characteristic, CharacteristicValue, Service
from bumble.hci import Address, OwnAddressType
from bumble.transport import open_transport

SERVICE = "5e4501a0-7c1e-4b5a-9a3d-0c6b7f5e2d10"
POSE = "5e4501a1-7c1e-4b5a-9a3d-0c6b7f5e2d10"
RAW = "5e4501a2-7c1e-4b5a-9a3d-0c6b7f5e2d10"
PUSH = "5e4501a3-7c1e-4b5a-9a3d-0c6b7f5e2d10"
DOOR = "5e4501a4-7c1e-4b5a-9a3d-0c6b7f5e2d10"
PLACES = ["таз", "левое бедро", "левая голень", "правое бедро", "правая голень", "грудь", "левая рука", "правая рука"]
TICKS = 32768
PACKET = 4 * 328  # между пакетами, 1/32768 с
BATTERY, MILLIVOLTS = 67, 3900  # столько же скажет и прошивка
Row = Tuple[float, bytes]  # когда дошёл, с от начала куска, и сам пакет
RATE, COUNT = 208, 8  # отсчётов в секунду и в сыром пакете
ZERO = (2.1, -1.4, 0.6)  # ноль гироскопа, °/с
# рука поворачивает датчик: с какой секунды по какую, вокруг какой оси и как быстро, °/с
HAND = ((2.0, 4.0, 0, 90.0), (4.5, 6.5, 1, 90.0), (7.0, 8.0, 2, 90.0))
Quat = Tuple[float, float, float, float]  # w x y z: из осей датчика в земные


def name_of(place: int) -> str:
    return f"Sensorio 44{0x50 + place:02X}"


def turned(turn: Quat, axis: int, degrees: float) -> Quat:
    """Датчик повернули ещё на столько вокруг его собственной оси."""
    w, x, y, z = turn
    cos, sin = math.cos(math.radians(degrees) / 2), math.sin(math.radians(degrees) / 2)
    a, b, c = (sin if place == axis else 0.0 for place in range(3))
    return (w * cos - x * a - y * b - z * c, w * a + x * cos + y * c - z * b,
            w * b - x * c + y * cos + z * a, w * c + x * b - y * a + z * cos)


def up(turn: Quat) -> Tuple[float, float, float]:
    """Куда в осях датчика смотрит верх: столько и покажет акселерометр, g."""
    w, x, y, z = turn
    return 2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y)


def sections(record: Path) -> Dict[str, Dict[int, List[Row]]]:
    """Куски записи: примерка и спуск, по местам."""
    body = record.read_bytes()
    lines = (gzip.decompress(body) if body[:2] == b"\x1f\x8b" else body).decode("utf-8").splitlines()
    # «C,<мкс>,fit <кто надет>», «…,go <кто надет>», «…,stop»
    marks = {line.split(",")[2].split()[0]: int(line.split(",")[1]) / 1e6 for line in lines if line.startswith("C,")}
    pieces = {"примерку": (marks["fit"], marks["go"]), "спуск": (marks["go"], marks["stop"])}
    found: Dict[str, Dict[int, List[Row]]] = {name: {} for name in pieces}
    for line in lines:
        if not line.startswith("P,"):
            continue
        _, at, place, packet = line.split(",")
        for name, (begin, end) in pieces.items():
            if begin <= int(at) / 1e6 < end:
                found[name].setdefault(int(place), []).append((int(at) / 1e6 - begin, bytes.fromhex(packet)))
    return found


class Sensor:
    """Один датчик: пока его слушают, шлёт пакет раз в 40 мс - из записи или стоя на месте."""

    def __init__(self, place: int, stands: bytes, crew: "Crew") -> None:
        self.place, self.body, self.crew = place, stands, crew
        self.plugged = place == 0
        self.number, self.time = 0, (place + 1) * 1_000_003  # часы у датчиков врозь
        self.rows: List[Row] = []
        self.began = 0.0
        self.connection: Optional[Connection] = None
        self.listened = self.hidden = self.flaky = False
        self.device: Optional[Device] = None
        self.pose = Characteristic(UUID(POSE), Characteristic.Properties.NOTIFY, Characteristic.READABLE)
        self.raw = Characteristic(UUID(RAW), Characteristic.Properties.NOTIFY, Characteristic.READABLE)
        self.examined = False
        self.turn: Quat = (1.0, 0.0, 0.0, 0.0)
        self.shaken: Optional[Tuple[float, float]] = None  # когда толкнули моторчиком и на сколько секунд

    async def appear(self) -> None:
        self.hci = await open_transport(f"android-netsim:name=sensor{self.place}")
        address = Address(f"C0:11:22:33:44:{0x50 + self.place:02X}", Address.RANDOM_DEVICE_ADDRESS)
        self.device = Device.with_hci(name_of(self.place), address, self.hci.source, self.hci.sink)
        self.device.add_service(Service(UUID(SERVICE), [
            self.pose,
            self.raw,
            Characteristic(UUID(PUSH), Characteristic.Properties.WRITE_WITHOUT_RESPONSE, Characteristic.WRITEABLE,
                           CharacteristicValue(write=self.pushed)),
            Characteristic(UUID(DOOR), Characteristic.Properties.WRITE, Characteristic.WRITEABLE, CharacteristicValue(write=self.asked)),
        ]))
        self.pose.on("subscription", self.subscribed)
        self.raw.on("subscription", self.heard_raw)
        self.device.on("connection", self.came)
        self.device.advertising_data = bytes(AdvertisingData([
            (AdvertisingData.FLAGS, bytes([0x06])),
            (AdvertisingData.COMPLETE_LIST_OF_128_BIT_SERVICE_CLASS_UUIDS, bytes(UUID(SERVICE))),
            (AdvertisingData.MANUFACTURER_SPECIFIC_DATA, bytes([0xFF, 0xFF, BATTERY, int(self.plugged)])),
        ]))
        self.device.scan_response_data = bytes(AdvertisingData([(AdvertisingData.COMPLETE_LOCAL_NAME, name_of(self.place).encode())]))
        await self.device.power_on()
        await self.advertise()
        print("слышно", name_of(self.place), flush=True)

    async def advertise(self) -> None:
        assert self.device is not None
        await self.device.start_advertising(
            own_address_type=OwnAddressType.RANDOM, advertising_interval_min=100.0, advertising_interval_max=150.0
        )

    def came(self, connection: Connection) -> None:
        self.connection = connection
        connection.on("disconnection", self.left)
        if self.flaky:
            self.flaky = False
            print("сорвётся", name_of(self.place), flush=True)
            asyncio.get_running_loop().create_task(connection.disconnect())

    async def hide(self, words: str, seconds: float) -> None:
        """Замолчать на столько секунд, а движение идёт своим чередом."""
        assert self.device is not None
        print(words, name_of(self.place), flush=True)
        self.hidden = True
        if self.connection is not None:
            await self.connection.disconnect()
        else:
            await self.device.stop_advertising()
        await asyncio.sleep(seconds)
        self.hidden = False
        await self.advertise()

    def pushed(self, _connection: object, value: bytes) -> None:
        lasts = struct.unpack("<H", value)[0]
        self.shaken = (asyncio.get_running_loop().time(), lasts / 1000)
        print("толкнуть", name_of(self.place), lasts, "мс", flush=True)

    def heard_raw(self, _connection: object, notify: bool, _indicate: bool) -> None:
        if notify and not self.examined:
            print("проверяют", name_of(self.place), flush=True)
            self.examined, self.turn, self.shaken = True, (1.0, 0.0, 0.0, 0.0), None
            asyncio.get_running_loop().create_task(self.sound())

    def feel(self, at: float) -> Tuple[int, ...]:
        """Один отсчёт, как его отдаёт LSM6DS3: гироскоп и акселерометр."""
        since, lasts = self.shaken or (math.inf, 0.0)
        spin = [0.0, 0.0, 0.0]
        for begins, ends, axis, speed in HAND:
            if begins <= at - since < ends:
                spin[axis] = speed
                self.turn = turned(self.turn, axis, speed / RATE)
        rustle = 0.4 if 0 <= at - since < lasts else 0.002
        gyro = [value + zero + random.gauss(0, 0.05) for value, zero in zip(spin, ZERO)]
        accel = [value + random.gauss(0, rustle) for value in up(self.turn)]
        return (*(round(value / 0.07) for value in gyro), *(round(value / 0.000488) for value in accel))

    async def sound(self) -> None:
        """Сырые отсчёты, пока их слушают."""
        loop, number = asyncio.get_running_loop(), 0
        began = loop.time()
        while self.examined and self.device is not None:
            number += 1
            due = began + number * COUNT / RATE
            await asyncio.sleep(max(0.0, due - loop.time()))
            rows = [self.feel(due - (COUNT - 1 - place) / RATE) for place in range(COUNT)]
            head = struct.pack("<BBBBI", number & 0xFF, 0, COUNT, RATE // 2, int((due - began) * TICKS) & 0xFFFFFFFF)
            await self.device.notify_subscribers(self.raw, head + b"".join(struct.pack("<6h", *row) for row in rows))

    def asked(self, _connection: object, value: bytes) -> None:
        """Загрузчик: слово целиком и только в USB, иначе отказ - как в прошивке."""
        if value != b"UF2":
            raise ATT_Error(0x13)
        if not self.plugged:
            raise ATT_Error(0xFC)
        asyncio.get_running_loop().create_task(self.become_disk())

    async def become_disk(self) -> None:
        await asyncio.sleep(0.3)  # ответ телефону ещё должен уйти
        await self.hide("станет диском", 3600)

    def subscribed(self, _connection: object, notify: bool, _indicate: bool) -> None:
        if notify and not self.listened:
            print("телефон слушает", name_of(self.place), flush=True)
            self.listened = True
            self.number = 0
            loop = asyncio.get_running_loop()
            self.rows = [row for row in self.rows if self.began + row[0] > loop.time()]
            loop.create_task(self.talk())
            self.crew.look()

    def left(self, _reason: int) -> None:
        if self.listened:
            print("телефон ушёл", name_of(self.place), flush=True)
        self.connection, self.listened, self.examined = None, False, False
        if not self.hidden:
            asyncio.get_running_loop().create_task(self.advertise())
        self.crew.look()

    def play(self, rows: List[Row], began: float) -> None:
        first = struct.unpack_from("<BBHI", rows[0][1])
        self.rows, self.began = list(rows), began
        self.shift = (self.number - first[0], self.time - first[3])

    async def talk(self) -> None:
        loop = asyncio.get_running_loop()
        due = loop.time()
        while self.device is not None:
            row = self.rows[0] if self.rows else None
            due = self.began + row[0] if row else due + PACKET / TICKS
            await asyncio.sleep(max(0.0, due - loop.time()))
            if not self.listened:
                return
            if row is None and self.rows:
                continue  # пока ждали, велели играть
            number, time = self.number, self.time
            if row is not None:
                self.rows.pop(0)
                self.body = row[1]
                number, time = row[1][0] + self.shift[0], struct.unpack_from("<I", row[1], 4)[0] + self.shift[1]
            if self.examined:  # поза - та же, что у сырых отсчётов
                self.body = bytes(10) + struct.pack("<4h", *(round(value * 32767) for value in self.turn)) * 4
            fresh = bytearray(self.body)
            struct.pack_into("<BBHI", fresh, 0, number & 0xFF, 0, MILLIVOLTS, time & 0xFFFFFFFF)
            self.number, self.time = number + 1, time + PACKET
            await self.device.notify_subscribers(self.pose, bytes(fresh))


class Crew:
    """Все шестеро: ждут, пока телефон услышит каждого, и двигаются вместе."""

    def __init__(self, record: Path, late: float) -> None:
        self.pieces, self.late = sections(record), late
        self.program = ["примерку", "спуск"]
        self.waiting: Optional[asyncio.Task] = None
        self.sensors = [Sensor(place, rows[0][1], self) for place, rows in sorted(self.pieces["примерку"].items())]

    def look(self) -> None:
        """Кто-то пришёл или ушёл."""
        everyone = all(sensor.listened for sensor in self.sensors)
        waiting = [sensor for sensor in self.sensors if sensor.connection is None]
        if self.late and waiting:
            asyncio.get_running_loop().create_task(waiting[-1].hide("опоздает", self.late))
            self.late = 0
        if everyone and self.program and self.waiting is None:
            self.waiting = asyncio.get_running_loop().create_task(self.move(self.program.pop(0)))
        elif everyone and self.waiting is None:
            self.sensors[1].flaky = True  # всё сыграно, дальше его будут проверять
        elif not everyone and self.waiting is not None and self.waiting.done():
            self.waiting = None

    async def move(self, piece: str) -> None:
        await asyncio.sleep(3)
        print("играю", piece, flush=True)
        began = asyncio.get_running_loop().time()
        for sensor in self.sensors:
            sensor.play(self.pieces[piece][sensor.place], began)
        lasts = max(rows[-1][0] for rows in self.pieces[piece].values())
        if piece == "спуск":
            await asyncio.sleep(12)
            await self.sensors[-1].hide("пропал", 5)
        await asyncio.sleep(began + lasts - asyncio.get_running_loop().time())
        print("доиграл", flush=True)


async def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("record", type=Path, nargs="?", default=Path(__file__).parents[1] / "src/main/assets/example.rec")
    parser.add_argument("--late", type=float, default=6)
    args = parser.parse_args()
    crew = Crew(args.record, args.late)
    for sensor in crew.sensors:
        await sensor.appear()
    await asyncio.Event().wait()


if __name__ == "__main__":
    asyncio.run(main())
