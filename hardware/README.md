# Датчик: из чего собрать

Две готовые платы садятся друг на друга гребёнкой, под ними плоский аккумулятор. [Своя плата](board/README.md) меньше и тоньше, но раза
в три дороже: ей черёд после этой.

| деталь | на один датчик | цена 31.12.2026 | где |
|---|---|---|---|
| плата ProMicro nRF52840 (TENSTAR, она же SuperMini, nice!nano), **красная** | 1 | 330 ₽, в пакете две | [Маркет](https://market.yandex.ru/card/tenstar-nrf52840-modul-bluetooth-2sht/6291788110) |
| модуль GY-LSM6DS3, 18×13 мм | 1 | 267 ₽ | [поиск](https://market.yandex.ru/search?text=GY-LSM6DS3) |
| аккумулятор 402030 с платой защиты, 180–200 мА·ч | 1 | 360 ₽ | [Маркет](https://market.yandex.ru/card/litiy-polimernyy-akkumulyator-robiton-lp402030-180-mach-37-v-s-platoy-zashchity-razmery-4-x-20-x-30-mm/103423452703) |
| ремешок эластичный 25 мм с липучкой | 1 | 83 ₽, в пакете два | [Маркет](https://market.yandex.ru/card/elastichnyy-remen-fiksator-lenta-na-lipuchke-25kh300-mm-2-shtuki/102049314834) |
| вибромоторчик 0827, 8×2,7 мм, по желанию | 1 | 53 ₽, в пакете пять | [Маркет](https://market.yandex.ru/card/5-sht-mikro-vibromotorov-dc-3-5v-dlya-mobilnykh-telefonov-0827-8x27mm/5882211914) |

- **Плату берите красную.** У чёрных ProMicro стоит лишняя подтяжка: выключенный датчик сажает аккумулятор за пару недель. Её
  можно и выпаять.
- **Аккумулятор только с платой защиты:** он висит на теле.
- Заряжать дома, в тепле: литий на морозе заряжать нельзя.

Почему не ESP32: Wi-Fi и ESP-NOW берут 80–100 мА, для них нужны банка 18650 и повышайка. nRF52840 по Bluetooth обходится единицами
миллиампер, и хватает плоского аккумулятора в 4 г. Такой же рецепт у трекеров [SlimeVR](https://docs.slimevr.dev/smol-slimes/hardware/smol-tracker.html):
40–60 часов от 110 мА·ч.

Корпус: [case](case/README.md).

На сноуборд, набросок: [площадка между креплениями](snowboard/README.md).

Подсказки перед глазами, набросок: [дисплей в маске](mask/README.md).
