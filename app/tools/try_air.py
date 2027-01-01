#!/usr/bin/env python3
"""Приложение и датчики вместе: Андроид в эмуляторе, шесть датчиков из sensors.py - в его виртуальном эфире.

    python3 app/tools/try_air.py sensorio.apk screens [--late 6]

Как человек: найти, надеть, примерить, поехать, кончить. Один датчик подключается позже других - примерка обязана его дождаться;
он же посреди спуска пропадает и возвращается - приложение обязано подхватить.
Итог должен выйти тот же, что у примера: движение то же самое, только дошло по Bluetooth. Потом «на следующий день»: Bluetooth
выключили и включили, и датчики обязаны подключиться сами, без «Найти датчики». Потом проверяют, цел ли один из них, и в конце
телефон зовёт загрузчик другого.

Эмулятор запущен с -packet-streamer-endpoint default. Код 0 - всё сошлось.
"""

from __future__ import annotations

import queue
import re
import subprocess
import sys
import threading
import time
import xml.etree.ElementTree as ElementTree
from pathlib import Path
from typing import List, NamedTuple, Optional

APP = "io.github.krikz.sensorio"
SUMMARY = "Двадцать два поворота"
sys.path.insert(0, str(Path(__file__).parent))


class Seen(NamedTuple):
    words: str
    x: int
    y: int


def adb(*words: str) -> str:
    done = subprocess.run(["adb", *words], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60)
    return done.stdout + done.stderr


def look() -> List[Seen]:
    """Надписи на экране и где они."""
    for _ in range(5):
        adb("shell", "uiautomator", "dump", "/sdcard/ui.xml")
        page = adb("exec-out", "cat", "/sdcard/ui.xml")
        if page.startswith("<?xml"):
            break
        time.sleep(1)
    found = []
    for node in ElementTree.fromstring(page).iter("node"):
        left, top, right, bottom = map(int, re.findall(r"\d+", node.get("bounds", "[0,0][0,0]")))
        if node.get("text"):
            found.append(Seen(node.get("text", ""), (left + right) // 2, (top + bottom) // 2))
    return found


def see(words: str, seconds: float = 20) -> Seen:
    """Дождаться надписи, которая начинается с этих слов. Не видно - полистать, как человек: вниз, потом вверх."""
    until = time.monotonic() + seconds
    looks = 0
    while True:
        page = look()
        for one in page:
            if one.words.startswith(words):
                return one
        if time.monotonic() > until:
            raise AssertionError(f"на экране нет «{words}», а есть: " + "; ".join(one.words for one in page))
        looks += 1
        if looks % 3 == 0:
            low, high = ("1600", "700") if looks % 6 == 3 else ("700", "1600")
            adb("shell", "input", "swipe", "540", low, "540", high, "300")
        time.sleep(0.5)


def tap(words: str, hold_ms: int = 0) -> None:
    spot = see(words)
    where = [str(spot.x), str(spot.y)]
    adb("shell", "input", "swipe", *where, *where, str(hold_ms)) if hold_ms else adb("shell", "input", "tap", *where)
    time.sleep(0.6)


class Sensors:
    """Датчики отдельной программой: что она печатает, то с ними и случилось."""

    def __init__(self, late: str) -> None:
        self.told: "queue.Queue[str]" = queue.Queue()
        self.log: List[str] = []
        self.program = subprocess.Popen(
            [sys.executable, "-u", str(Path(__file__).with_name("sensors.py")), "--late", late],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8",
        )
        threading.Thread(target=self.read, daemon=True).start()

    def read(self) -> None:
        assert self.program.stdout is not None
        for line in self.program.stdout:
            print("   ", line.rstrip(), flush=True)
            self.log.append(line)
            self.told.put(line.rstrip())

    def wait(self, words: str, seconds: float, times: int = 1) -> float:
        """Дождаться стольких таких строк; сколько ждали, с."""
        began = time.monotonic()
        while times:
            try:
                times -= self.told.get(timeout=0.5).startswith(words)
            except queue.Empty:
                if self.program.poll() is not None or time.monotonic() - began > seconds:
                    raise AssertionError(f"за {seconds:.0f} с датчики не сказали «{words}» (ещё {times} раз)") from None
        return time.monotonic() - began


def bluetooth(on: bool) -> None:
    adb("shell", "cmd", "bluetooth_manager", "enable" if on else "disable")
    adb("shell", "cmd", "bluetooth_manager", "wait-for-state:STATE_" + ("ON" if on else "OFF"))


def main() -> int:
    from sensors import PLACES, name_of

    apk, shots = sys.argv[1], Path(sys.argv[2])
    late = sys.argv[4] if sys.argv[3:4] == ["--late"] else "6"
    shots.mkdir(exist_ok=True)

    def shot(name: str) -> None:
        picture = subprocess.run(["adb", "exec-out", "screencap", "-p"], capture_output=True, timeout=60).stdout
        (shots / f"air-{name}.png").write_bytes(picture)

    adb("shell", "settings", "put", "global", "hide_error_dialogs", "1")  # «Pixel Launcher не отвечает» закрыл бы нас собой
    adb("install", "-r", apk)
    for right in ("BLUETOOTH_SCAN", "BLUETOOTH_CONNECT", "POST_NOTIFICATIONS"):
        adb("shell", "pm", "grant", APP, f"android.permission.{right}")
    bluetooth(True)
    adb("logcat", "-c")
    sensors = Sensors(late)
    places: List[int] = []
    problem: Optional[Exception] = None
    try:
        sensors.wait("слышно", 60, times=6)
        places = [place for place in range(len(PLACES)) if any(line.startswith(f"слышно {name_of(place)}") for line in sensors.log)]
        adb("shell", "am", "force-stop", APP)
        adb("shell", "am", "start", "-W", "-n", f"{APP}/.MainActivity")
        tap("не в кармане")
        tap("Найти датчики")
        began = time.monotonic()
        for place in places:
            see(name_of(place), 30)
        print(f"нашёл шестерых за {time.monotonic() - began:.0f} с", flush=True)
        for place in places:
            tap(name_of(place))
            tap(PLACES[place])
        tap("Хватит искать")
        shot("1-worn")

        tap("Примерить датчики")
        print(f"подключил шестерых за {sensors.wait('телефон слушает', 120, times=6):.0f} с", flush=True)
        shot("2-fitting")
        sensors.wait("доиграл", 60)
        see("Поехали", 20)
        shot("3-fitted")

        tap("Поехали")
        print(f"снова подключил за {sensors.wait('телефон слушает', 120, times=6):.0f} с", flush=True)
        sensors.wait("играю спуск", 20)
        sensors.wait("пропал", 30)
        shot("4-lost")
        print(f"пропавшего вернул через {sensors.wait('телефон слушает', 30):.0f} с", flush=True)
        shot("5-going")
        sensors.wait("доиграл", 90)
        tap("Стоп", hold_ms=1500)
        print("итог:", see(SUMMARY, 20).words, flush=True)
        shot("6-summary")
        rows = [one.words for one in look() if re.search(r": \d+ из \d+$", one.words)]
        print("правила:", "; ".join(rows), flush=True)
        assert len(rows) >= 5, "в итоге мало строк: не все датчики слышны"

        bluetooth(False)
        bluetooth(True)
        tap("Поехали")
        print(f"назавтра подключил за {sensors.wait('телефон слушает', 60, times=6):.0f} с", flush=True)
        tap("Стоп", hold_ms=1500)

        # цел ли датчик: телефон просит, а он лежит, дрожит и поворачивается
        tap("Найти датчики")
        tap(name_of(places[1]))
        tap("проверить, цел ли")
        sensors.wait("сорвётся", 40)  # и приложение обязано попробовать снова
        see("Положи датчик на стол", 40)
        shot("7-check")
        sensors.wait("толкнуть", 40)
        see("Возьми в руку", 20)
        print("проверка:", see("Датчик в порядке", 40).words, flush=True)
        shot("8-checked")
        found = [one.words for one in look()]
        print("замеры:", "; ".join(one for one in found if ":" in one or "—" in one), flush=True)
        assert found.count("✓") == 7 and "✗" not in found, f"не все семь строк хороши: {found}"
        tap("Закрыть")

        # новая прошивка: датчик в USB, и телефон зовёт его загрузчик
        tap(name_of(places[0]))
        tap("обновить прошивку")
        sensors.wait("станет диском", 30)
        print(see("Стал диском", 20).words, flush=True)
        shot("9-disk")
    except Exception as trouble:  # снимок и журнал нужны и тогда, когда не вышло
        problem = trouble
        shot("trouble")
    finally:
        (shots / "air-log.txt").write_text(adb("logcat", "-d"), encoding="utf-8")
        sensors.program.kill()
    if problem is not None:
        print("НЕ ВЫШЛО:", problem)
        return 1
    print("приложение и датчики нашли друг друга")
    return 0


if __name__ == "__main__":
    sys.exit(main())
