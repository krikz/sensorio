#!/usr/bin/env python3
"""Шесть датчиков, которых нет: в виртуальном эфире эмулятора Андроида они ведут себя, как настоящие.

    pip install 'bumble[android]'
    python app/tools/sensors.py [запись]

Объявление, служба и пакеты - как у прошивки (firmware/src/link.c), движение - из записи (по умолчанию пример приложения).
Подключился телефон ко всем шести - через три секунды датчики играют примерку, а после неё стоят. Подключился снова - едут.
Один с первого раза опаздывает: как только телефон услышал первого, он на --late секунд замолкает. И он же посреди спуска
пропадает на пять секунд - человек закрыл его собой.

Первый воткнут в USB: попросят загрузчик - «станет диском» и уйдёт из эфира, как настоящий.

Строка печати - событие: «слышно <имя>», «опоздает», «телефон слушает», «телефон ушёл», «пропал», «играю примерку», «играю спуск»,
«доиграл», «станет диском».
"""

from __future__ import annotations

import argparse
import asyncio
import gzip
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


def name_of(place: int) -> str:
    return f"Sensorio 44{0x50 + place:02X}"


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
        self.listened = self.hidden = False
        self.device: Optional[Device] = None
        self.pose = Characteristic(UUID(POSE), Characteristic.Properties.NOTIFY, Characteristic.READABLE)

    async def appear(self) -> None:
        self.hci = await open_transport(f"android-netsim:name=sensor{self.place}")
        address = Address(f"C0:11:22:33:44:{0x50 + self.place:02X}", Address.RANDOM_DEVICE_ADDRESS)
        self.device = Device.with_hci(name_of(self.place), address, self.hci.source, self.hci.sink)
        self.device.add_service(Service(UUID(SERVICE), [
            self.pose,
            Characteristic(UUID(RAW), Characteristic.Properties.NOTIFY, Characteristic.READABLE),
            Characteristic(UUID(PUSH), Characteristic.Properties.WRITE_WITHOUT_RESPONSE, Characteristic.WRITEABLE,
                           CharacteristicValue(write=self.pushed)),
            Characteristic(UUID(DOOR), Characteristic.Properties.WRITE, Characteristic.WRITEABLE, CharacteristicValue(write=self.asked)),
        ]))
        self.pose.on("subscription", self.subscribed)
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
        print("толкнуть", name_of(self.place), struct.unpack("<H", value)[0], "мс", flush=True)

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
        self.connection, self.listened = None, False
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
