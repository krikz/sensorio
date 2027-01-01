"""Готовые фразы и их записи: у каждой строки, которую говорит тренер, есть запись, и лишних записей нет.

    python app/tools/voice.py            сверить (это делает CI)
    python app/tools/voice.py --missing  напечатать фразы без записи: их озвучить и положить в assets/voice

Имя записи — начало SHA-1 от слов: так же его считает ``Voice.kt``. Голос — MiniMax «Russian_ReliableMan», темп 1,05, 24 кГц, Opus.
"""
import hashlib
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VOICE = ROOT / "app/src/main/assets/voice"


def phrases() -> list:
    """Все фразы: правила и примерка — в ядре, остальное — в приложении."""
    core = ROOT / "core/motion/src"
    coach = (core / "coach.rs").read_text(encoding="utf-8")
    table = coach[coach.index("pub const BOARD"):coach.index("pub const RULES")]
    found = []
    for rule in table.split("rule(")[1:]:
        found += re.findall(r'"([^"]*)"', rule)[1:]  # первая строка — имя правила
    found += re.findall(r'Event::Say\(\s*"([^"]+)"', (core / "trainer.rs").read_text(encoding="utf-8"))
    app = (ROOT / "app/src/main/java/io/github/krikz/sensorio/Trainer.kt").read_text(encoding="utf-8")
    found += re.findall(r'voice\.say\("([^"]+)"\)', app)
    # «Оттачиваем» и «Показать тренеру»: просьбы и ответы
    for name in ("Drill.kt", "Show.kt"):
        asked = (ROOT / "app/src/main/java/io/github/krikz/sensorio" / name).read_text(encoding="utf-8")
        found += re.findall(r'"([А-ЯЁ][^"]+[.!])"', asked)
    told = (ROOT / "core/phone/src/told.rs").read_text(encoding="utf-8")
    # датчик пропал и нашёлся: «Не слышу датчик {}.» — для каждого места
    places = re.findall(r'Place::\w+ => "([^"]+)"', told)
    for words in re.findall(r'\\"say\\":\\"([^"\\]+\.)\\"', told):
        found += [words.replace("{}", place) for place in places] if "{}" in words else [words]
    # прыжки: «Прыжок! Полсекунды в воздухе.» — до полутора секунд; дольше скажет голос системы
    aloft = re.findall(r'"([^"]+)"', told[told.index("const ALOFT"):told.index("];", told.index("const ALOFT"))])
    found += [f"{head} {long} в воздухе." for head in ("Прыжок!", "Рекорд!") for long in aloft]
    # счёт приседаний: «Раз», «Два» … «Тридцать»; дальше считает голос системы
    words = re.findall(r'"([А-Яа-яё]+)"', told[told.index("const WORDS"):told.index("match count {", told.index("const WORDS"))])
    found += ["Раз", *words[2:], "Двадцать", *(f"Двадцать {word.lower()}" for word in words[1:10]), "Тридцать"]
    return list(dict.fromkeys(found))


def name(words: str) -> str:
    return hashlib.sha1(words.encode("utf-8")).hexdigest()[:16] + ".ogg"


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    wanted = {name(words): words for words in phrases()}
    there = {path.name for path in VOICE.iterdir()}  # и чужого тут быть не должно: всё это едет в телефон
    missing = [words for file, words in wanted.items() if file not in there]
    if "--missing" in sys.argv:
        print("\n".join(missing))
        return 0
    spare = sorted(there - wanted.keys())
    for words in missing:
        print(f"нет записи: {words}")
    for file in spare:
        print(f"лишняя запись: {file}")
    print(f"фраз {len(wanted)}, записей {len(there)}")
    return 1 if missing or spare else 0


if __name__ == "__main__":
    sys.exit(main())
